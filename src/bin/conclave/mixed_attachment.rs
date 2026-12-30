//! Explicit mixed local preparation and one-shot reviewed Dot send. Old
//! generic-only and single-image flows remain separate; no fallback/retry.
use super::*;
use conclave::{
    attachment::PreparedImage,
    dot_upload::{
        FileReceipt, FileSelection, FileSendReport, MixedAttachment, MixedBatchReview,
        MixedPreparedFiles, PreparedFiles,
    },
    local_drafts::RoutePin,
};
use gpui_kit::component::{WindowExt as _, dialog::DialogId};
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

#[derive(Clone)]
struct Row {
    id: Id,
    path: PathBuf,
    name: String,
    mime: String,
    image: bool,
}
pub(super) struct Choice {
    rows: Vec<Row>,
}
fn image_extension(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "png"
            | "jpg"
            | "jpeg"
            | "gif"
            | "webp"
            | "bmp"
            | "tiff"
            | "svg"
            | "ico"
            | "heic"
            | "heif"
            | "avif"
    )
    .then_some(ext)
}
fn safe_path(path: &Path) -> bool {
    path.is_absolute() && path.to_str().is_some_and(|text|
        text.len() <= 4096 && text.trim() == text && !text.contains('|')
        && !text.chars().any(|c| c.is_control() || matches!(c, '\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')))
        && !path.components().any(|part| matches!(part,std::path::Component::ParentDir|std::path::Component::CurDir))
}
impl Choice {
    /// Exact ordered chooser strings only. Extension is a MIME/type hint,
    /// not decoded image evidence; this function never stats or opens files.
    pub(super) fn from_paths(account: &Account, paths: Vec<PathBuf>) -> conclave::Result<Self> {
        if !(2..=conclave::dot_upload::MAX_FILES).contains(&paths.len())
            || paths.iter().collect::<BTreeSet<_>>().len() != paths.len()
        {
            return Err(Error::Limit);
        }
        let mut names = BTreeSet::new();
        let mut rows = Vec::new();
        for path in paths {
            if !safe_path(&path) {
                return Err(Error::Invalid("absolute unique chooser paths"));
            }
            let (name, mime, image) = if let Some(ext) = image_extension(&path) {
                if !matches!(ext.as_str(), "png" | "jpg" | "jpeg") {
                    return Err(Error::Invalid("only PNG/JPEG images in mixed batch"));
                }
                let stem = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .ok_or(Error::Invalid("image filename"))?;
                let name = format!("{stem}.png");
                // Reuse the existing exact safe filename validation; PNG
                // MIME eligibility itself requires real sanitized bytes.
                conclave::dot_upload::validate_selection_metadata(
                    &name,
                    "application/octet-stream",
                )?;
                (name, "image/png".to_owned(), true)
            } else {
                let (_, encoded) = PickedDotFiles::prepare(account.clone(), vec![path.clone()])?;
                let parsed = DotFilesDraft::parse_rows(&encoded)?;
                let row = parsed.first().ok_or(Error::Conflict)?;
                if row.path != path {
                    return Err(Error::Conflict);
                }
                (row.name.to_owned(), row.mime_type.to_owned(), false)
            };
            if !names.insert(name.clone()) {
                return Err(Error::Conflict);
            }
            rows.push(Row {
                id: Id::new_v4(),
                path,
                name,
                mime,
                image,
            });
        }
        if !rows.iter().any(|row| row.image) {
            return Err(Error::Invalid("mixed batch requires image"));
        }
        Ok(Self { rows })
    }
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Pin {
    account: Account,
    route: RoutePin,
    caption: Zeroizing<String>,
}
struct Pending {
    id: Id,
    cancel: Arc<AtomicBool>,
}
impl Drop for Pending {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
struct PreparedLocal {
    id: Id,
    batch: MixedPreparedFiles,
    previews: BTreeMap<Id, Arc<Image>>,
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct SendPin {
    dialog: Id,
    revision: Id,
    prepared: Id,
    receipts: Vec<FileReceipt>,
}
impl SendPin {
    fn capture(state: &MixedDialog) -> Option<Self> {
        let prepared = state.prepared.as_ref()?;
        Some(Self {
            dialog: state.id,
            revision: state.revision,
            prepared: prepared.id,
            receipts: prepared.batch.receipts().to_vec(),
        })
    }
}
pub(super) struct MixedSendLease {
    route: conclave::active_route::WorkerRoutePin,
    account: Account,
    generation: Id,
    message: Id,
    nonce: Id,
    flag: Arc<AtomicBool>,
    invalidated: bool,
}
impl MixedSendLease {
    fn current(&self, view: &View) -> bool {
        view.credentials.generation(self.account.id) == Some(self.generation)
            && view
                .data
                .active_account_for(&self.account, conclave::active_route::RouteUse::Direct)
                .is_ok()
    }
}
pub(super) struct MixedDialog {
    id: Id,
    handle: DialogId,
    pin: Pin,
    revision: Id,
    rows: Vec<Row>,
    pending: Option<Pending>,
    prepared: Option<PreparedLocal>,
    invalidated: bool,
    status: String,
}
struct WorkerData {
    parts: Vec<MixedAttachment>,
    preview_pngs: BTreeMap<Id, Vec<u8>>,
}
fn prepare_parts(
    account: &Account,
    rows: &[Row],
    cancelled: &AtomicBool,
) -> conclave::Result<WorkerData> {
    let mut parts = Vec::with_capacity(rows.len());
    let mut preview_pngs = BTreeMap::new();
    let mut total = 0u64;
    for row in rows {
        if cancelled.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let (part, bytes) = if row.image {
            let image = PreparedImage::open_picker_selection(&row.path, &row.path, true)?;
            let bytes = image.receipt().bytes as u64;
            preview_pngs.insert(row.id, image.png().to_vec());
            (
                MixedAttachment::SanitizedImage {
                    name: row.name.clone(),
                    image,
                },
                bytes,
            )
        } else {
            let files = PreparedFiles::open_picker_selection(
                account,
                &[FileSelection {
                    path: &row.path,
                    name: &row.name,
                    mime_type: &row.mime,
                }],
                std::slice::from_ref(&row.path),
                true,
            )?;
            let size = files.receipts().first().ok_or(Error::Conflict)?.bytes;
            (MixedAttachment::generic(files), size)
        };
        total = total.checked_add(bytes).ok_or(Error::Limit)?;
        if total > conclave::dot_upload::MAX_BATCH_BYTES {
            return Err(Error::Limit);
        }
        parts.push(part);
    }
    if cancelled.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    Ok(WorkerData {
        parts,
        preview_pngs,
    })
}
impl View {
    /// The picker pin includes exact draft text and credential generation,
    /// captured before the native chooser and rechecked after it returns.
    pub(super) fn mixed_picker_pin(&self, id: Id, cx: &App) -> Option<Pin> {
        if self.selection != Selection::Account(id)
            || self.group_management
            || self.app_settings_open
            || self.adding
            || self.room_creating
            || self.mixed_send_lease.is_some()
            || self.dot_pane != DotPane::Media
            || !self.inspector
            || self.workbench_tool.is_some()
            || self.command_palette.is_some()
            || self.saved_document.is_some()
            || self.selected_export_dialog.is_some()
            || self.memory_migration_dialog.is_some()
            || self.install_account_dialog.is_some()
            || self.clear_account_dialog.is_some()
            || self.remove_unused_dialog.is_some()
            || self.rename_dialog.is_some()
            || self.sections_dialog.is_some()
            || self.metadata_dialog.is_some()
            || self.dot_batch_dialog.is_some()
            || self.group_final_dialog.is_some()
            || self.room_caps_dialog.is_some()
            || self.room_rename_dialog.is_some()
            || self.room_move_dialog.is_some()
            || self.room_notes_dialog.is_some()
            || self.room_note_prompt_dialog.is_some()
            || self.room_remove_empty_dialog.is_some()
            || self.schedule_delete_dialog.is_some()
            || self.mcp_import_dialog.is_some()
            || self.mcp_remove_dialog.is_some()
            || self.group_text_reference_active()
            || self.prompt_fill.is_some()
            || self.reply_intent_pending()
            || self.restored_draft_stale()
            || self.proxy_locked(id)
            || self.native.has_draft(cx)
        {
            return None;
        }
        let account = self
            .data
            .active_account(id, conclave::active_route::RouteUse::Direct)
            .ok()?
            .account()
            .clone();
        if account.provider != Provider::Dot
            || account.remote_profile.is_none()
            || account.remote_room.is_none()
        {
            return None;
        }
        let caption = Zeroizing::new(self.composer.read(cx).value().to_string());
        if caption.len() > conclave::MAX_TEXT {
            return None;
        }
        Some(Pin {
            account,
            route: self.current_draft_pin().ok()?,
            caption,
        })
    }
    pub(super) fn mixed_attachment_active(&self) -> bool {
        self.mixed_attachment_dialog.is_some() || self.mixed_attachment_worker.is_some()
    }
    pub(super) fn invalidate_mixed_picker(&mut self, account: Option<Id>) {
        if let Some(lease) = self.mixed_send_lease.as_mut()
            && account.is_none_or(|id| lease.account.id == id)
        {
            // Irreversible stale route/credential witness, distinct from
            // user Stop. Signal only; lease remains until actual return.
            lease.invalidated = true;
            lease.flag.store(true, Ordering::Release);
        }
        if let Some(state) = self.mixed_attachment_dialog.as_mut()
            && account.is_none_or(|id| state.pin.account.id == id)
        {
            state.invalidated = true;
            if let Some(pending) = state.pending.as_ref() {
                pending.cancel.store(true, Ordering::Release);
            }
        }
    }
    fn mixed_current(&self, id: Id, cx: &App) -> bool {
        self.mixed_attachment_dialog.as_ref().is_some_and(|state| {
            state.id == id
                && !state.invalidated
                && self.mixed_picker_pin(state.pin.account.id, cx).as_ref() == Some(&state.pin)
        })
    }
    pub(super) fn open_mixed_attachment(
        &mut self,
        choice: Choice,
        pin: Option<&Pin>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> String {
        let Some(pin) = pin else {
            return "Mixed batch needs a current exact Dot credential and caption. No file read."
                .into();
        };
        if self.mixed_attachment_active()
            || self.mixed_picker_pin(pin.account.id, cx).as_ref() != Some(pin)
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.picked_dot_files.is_some()
            || self.dot_files.is_some()
            || self.dot_image.is_some()
            || !self.dot_files_input.read(cx).value().trim().is_empty()
        {
            return "Mixed chooser target or draft changed; no file read.".into();
        }
        let id = Id::new_v4();
        let weak = cx.weak_entity();
        let handle = w.open_dialog(cx, move |dialog, window, app| {
            let body = weak.upgrade().map(|entity| {
                entity.update(app, |v, cx| {
                    if !v.mixed_current(id, cx) {
                        return div().into_any_element();
                    }
                    let state = v.mixed_attachment_dialog.as_ref().unwrap();
                    v.mixed_attachment_body(state, window.viewport_size().height, cx)
                        .into_any_element()
                })
            });
            let footer = weak.upgrade().map(|entity| {
                entity.update(app, |v, cx| {
                    if !v.mixed_current(id, cx) {
                        return div().into_any_element();
                    }
                    let state = v.mixed_attachment_dialog.as_ref().unwrap();
                    let revision = state.revision;
                    h_flex()
                        .gap_2()
                        .flex_wrap()
                        .child(
                            Button::new("mixed-close")
                                .label("Discard / Close")
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    v.close_mixed_attachment(id, w, cx)
                                })),
                        )
                        .child(
                            Button::new("mixed-prepare")
                                .when(state.prepared.is_none(), |button| button.primary())
                                .label("Prepare selected files")
                                .disabled(
                                    state.pending.is_some()
                                        || state.prepared.is_some()
                                        || v.mixed_attachment_worker.is_some()
                                        || !state.rows.iter().any(|r| r.image)
                                        || v.direct_dot_send_blocked(state.pin.account.id),
                                )
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    v.prepare_mixed_attachment(id, revision, w, cx)
                                })),
                        )
                        .when_some(SendPin::capture(state), |footer, pin| {
                            footer.child(
                                Button::new("mixed-send-reviewed")
                                    .primary()
                                    .label("Send reviewed batch")
                                    .disabled(!v.mixed_send_ready(&pin, cx))
                                    .on_click(cx.listener(move |v, _, w, cx| {
                                        v.send_mixed_attachment(&pin, w, cx)
                                    })),
                            )
                        })
                        .into_any_element()
                })
            });
            let closing = weak.clone();
            dialog
                .title("Mixed attachments")
                .width((window.viewport_size().width - px(48.)).clamp(px(300.), px(760.)))
                .overlay_closable(false)
                .child(body.unwrap_or_else(|| div().into_any_element()))
                .footer(footer.unwrap_or_else(|| div().into_any_element()))
                .on_close(move |_, _, app| {
                    let _ = closing.update(app, |v, cx| {
                        if v.mixed_attachment_dialog
                            .as_ref()
                            .is_some_and(|s| s.id == id)
                        {
                            v.mixed_attachment_dialog = None;
                            cx.notify();
                        }
                    });
                })
        });
        self.mixed_attachment_dialog=Some(MixedDialog{id,handle,pin:pin.clone(),revision:Id::new_v4(),rows:choice.rows,pending:None,prepared:None,invalidated:false,status:"Review the exact ordered paths and type hints, then Prepare. Nothing read or uploaded.".into()});
        cx.notify();
        "Mixed attachments selected; nothing read or uploaded.".into()
    }
    pub(super) fn close_mixed_attachment(
        &mut self,
        id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .mixed_attachment_dialog
            .as_ref()
            .is_some_and(|s| s.id == id)
            && let Some(state) = self.mixed_attachment_dialog.take()
        {
            let handle = state.handle;
            drop(state);
            w.close_dialog_by_id(handle, cx);
            cx.notify();
        }
    }
    pub(super) fn invalidate_mixed_attachment(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .mixed_send_lease
            .as_ref()
            .is_some_and(|lease| !lease.current(self))
            && let Some(lease) = self.mixed_send_lease.as_mut()
        {
            lease.invalidated = true;
            lease.flag.store(true, Ordering::Release);
        }
        if self
            .mixed_attachment_dialog
            .as_ref()
            .is_some_and(|s| !self.mixed_current(s.id, cx))
            && let Some(state) = self.mixed_attachment_dialog.take()
        {
            let handle = state.handle;
            drop(state);
            w.defer(cx, move |w, cx| w.close_dialog_by_id(handle, cx));
        }
    }
    fn remove_mixed_row(&mut self, id: Id, revision: Id, row: Id, cx: &mut Context<Self>) {
        if !self.mixed_current(id, cx) {
            return;
        }
        if let Some(state) = self
            .mixed_attachment_dialog
            .as_mut()
            .filter(|s| s.revision == revision && s.pending.is_none())
            && let Some(index) = state.rows.iter().position(|r| r.id == row)
        {
            state.rows.remove(index);
            state.prepared = None;
            state.revision = Id::new_v4();
            state.status = if state.rows.iter().any(|r| r.image) {
                "Removed exact selection; prior review discarded. Explicitly Prepare remaining paths again.".into()
            } else {
                "No image remains; discard and use the ordinary file picker.".into()
            };
            cx.notify();
        }
    }
    fn prepare_mixed_attachment(
        &mut self,
        id: Id,
        revision: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || !self.mixed_current(id, cx)
            || self.mixed_attachment_worker.is_some()
        {
            return;
        }
        let Some(target) = self
            .mixed_attachment_dialog
            .as_ref()
            .map(|s| s.pin.account.id)
        else {
            return;
        };
        if self.direct_dot_send_blocked(target) {
            return;
        }
        let Some(state) = self.mixed_attachment_dialog.as_mut().filter(|s| {
            s.revision == revision
                && s.pending.is_none()
                && s.prepared.is_none()
                && s.rows.iter().any(|r| r.image)
        }) else {
            return;
        };
        let account = state.pin.account.clone();
        if self.busy.contains_key(&account.id) {
            return;
        }
        let rows = state.rows.clone();
        let nonce = Id::new_v4();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        self.mixed_attachment_worker = Some((account.id, nonce));
        state.pending = Some(Pending { id: nonce, cancel });
        state.status = "Preparing only reviewed local bytes; no upload…".into();
        cx.notify();
        let account_id = account.id;
        let task = cx
            .background_executor()
            .spawn(async move { prepare_parts(&account, &rows, &worker_cancel) });
        cx.spawn(async move|weak,cx|{
            let result=task.await;
            let _=weak.update(cx,|v,cx|{
                if v.mixed_attachment_worker!=Some((account_id,nonce)){return;}
                v.mixed_attachment_worker=None;cx.notify();
                if !v.mixed_current(id,cx){return;}
                let blocked=v.ownership_busy_ids();
                let route_busy=v.direct_dot_send_blocked(account_id);
                let Some(state)=v.mixed_attachment_dialog.as_mut().filter(|s|s.revision==revision&&s.pending.as_ref().is_some_and(|p|p.id==nonce&&!p.cancel.load(Ordering::Acquire))) else{return;};
                state.pending=None;
                let result=result.and_then(|data|{
                    if route_busy {return Err(Error::Conflict);}
                    let batch=MixedPreparedFiles::prepare(&v.data,&v.credentials,account_id,state.pin.caption.as_str(),data.parts,&blocked)?;
                    let previews=data.preview_pngs.into_iter().map(|(id,bytes)|(id,Arc::new(Image::from_bytes(ImageFormat::Png,bytes)))).collect();
                    Ok(PreparedLocal{id:Id::new_v4(),batch,previews})
                });
                match result{
                    Ok(prepared)=>{state.prepared=Some(prepared);state.status="Exact ordered bytes prepared locally. Images are sanitized PNG; no upload or send.".into();}
                    Err(e)=>{state.status=format!("Preparation refused: {e}. No file sent. Review and prepare again.");}
                }
                cx.notify();
            });
        }).detach();
    }
    fn mixed_send_ready(&self, pin: &SendPin, cx: &App) -> bool {
        if !self.mixed_current(pin.dialog, cx)
            || self.mixed_send_lease.is_some()
            || self.mixed_attachment_worker.is_some()
            || self.dot_watch.is_some()
            || self.dot_live.is_some()
        {
            return false;
        }
        let Some(state) = self
            .mixed_attachment_dialog
            .as_ref()
            .filter(|s| s.pending.is_none() && SendPin::capture(s).as_ref() == Some(pin))
        else {
            return false;
        };
        let Some(prepared) = state.prepared.as_ref() else {
            return false;
        };
        let account = state.pin.account.id;
        if self.direct_dot_send_blocked(account) {
            return false;
        }
        let blocked = self.ownership_busy_ids();
        let review = MixedBatchReview {
            caption: state.pin.caption.as_str(),
            receipts: &pin.receipts,
            explicit_confirm: true,
            blocked: &blocked,
        };
        prepared
            .batch
            .matches_current(&self.data, &self.credentials, &review)
    }
    fn send_mixed_attachment(&mut self, pin: &SendPin, w: &mut Window, cx: &mut Context<Self>) {
        if !w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || !self.mixed_send_ready(pin, cx)
            || !self.restored_draft_send_ok(cx)
        {
            return;
        }
        let blocked = self.ownership_busy_ids();
        let Some(state) = self.mixed_attachment_dialog.as_mut() else {
            return;
        };
        let account = state.pin.account.clone();
        let Some(generation) = self.credentials.generation(account.id) else {
            return;
        };
        let Ok(route) = conclave::active_route::WorkerRoutePin::capture(
            &self.data,
            &self.credentials,
            account.id,
            conclave::active_route::RouteUse::Direct,
        ) else {
            return;
        };
        if route.account() != &account {
            return;
        }
        let Some(prepared) = state.prepared.take() else {
            return;
        };
        let review = MixedBatchReview {
            caption: state.pin.caption.as_str(),
            receipts: &pin.receipts,
            explicit_confirm: true,
            blocked: &blocked,
        };
        // Claim is a durable local transaction, before transport can escape.
        let claim = match prepared.batch.claim(
            &self.store,
            &mut self.data,
            &self.credentials,
            &review,
        ) {
            Ok(claim) => claim,
            Err(e) => {
                // The durable outcome may be uncertain on a local I/O error.
                // Preserve the caption and exact path selection, but never
                // reuse the consumed review or silently re-claim.
                state.revision = Id::new_v4();
                state.status = format!(
                    "Local claim not confirmed: {e}. No transport started. Draft preserved; inspect the workspace before preparing again."
                );
                cx.notify();
                return;
            }
        };
        let id = account.id;
        let expected = claim.message().clone();
        let blocked = self.ownership_busy_ids();
        let worker = claim.authorize(&self.data, &self.credentials, &blocked);
        // The exact local claim succeeded. Clear only its own draft and
        // modal; a subsequent authorization failure is an Unknown journal,
        // not an ordinary composer retry.
        self.close_mixed_attachment(pin.dialog, w, cx);
        self.restored_draft = None;
        self.composer
            .update(cx, |input, cx| input.set_value("", w, cx));
        let worker = match worker {
            Ok(worker) => worker,
            Err(_) => {
                self.settle_mixed_unknown(
                    id,
                    &expected,
                    "Local preflight authorization changed; no transport started.",
                );
                cx.notify();
                return;
            }
        };
        let nonce = Id::new_v4();
        let flag = route.cancellation();
        self.busy.insert(id, flag.clone());
        self.mixed_send_lease = Some(MixedSendLease {
            route,
            account,
            generation,
            message: expected.id,
            nonce,
            flag: flag.clone(),
            invalidated: false,
        });
        self.status = "Sending exactly reviewed mixed attachments; no fallback or retry…".into();
        cx.notify();
        #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
        let fixture_cancel = self.mixed_fixture_cancel_send;
        let task = cx.background_executor().spawn(async move {
            #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
            if fixture_cancel {
                return worker.cancelled_before_transport_fixture();
            }
            worker.send_report(&flag)
        });
        cx.spawn(async move |weak, cx| {
            let report = task.await;
            let _ = weak.update(cx, |v, cx| {
                v.finish_mixed_send(id, nonce, &expected, report, cx)
            });
        })
        .detach();
    }
    fn settle_mixed_unknown(&mut self, id: Id, expected: &Message, reason: &str) {
        let result =
            self.store
                .finish_dot_file_message(&mut self.data, id, expected, Err(Error::Conflict));
        debug_assert!(result.is_err());
        self.status = if self
            .data
            .messages(id)
            .iter()
            .any(|m| m.id == expected.id && m.delivery == Delivery::Unknown)
        {
            format!("{reason} Delivery remains Unknown. Do not retry automatically.")
        } else {
            format!(
                "{reason} Final journal could not be confirmed. Inspect workspace; do not resend."
            )
        };
    }
    fn finish_mixed_send(
        &mut self,
        id: Id,
        nonce: Id,
        expected: &Message,
        report: FileSendReport,
        cx: &mut Context<Self>,
    ) {
        if !self.mixed_send_lease.as_ref().is_some_and(|lease| {
            lease.account.id == id && lease.nonce == nonce && lease.message == expected.id
        }) {
            // Never remove a replacement worker or authorize a new claim.
            return;
        }
        let lease = self.mixed_send_lease.take().unwrap();
        let exact_busy = self
            .busy
            .get(&id)
            .is_some_and(|flag| Arc::ptr_eq(flag, &lease.flag));
        let current = exact_busy
            && !lease.invalidated
            && lease.current(self)
            && lease
                .route
                .require_current_callback(&self.data, &self.credentials, self.busy.get(&id))
                .is_ok();
        let challenge = if current {
            self.finish_file_report_challenge(&lease.route, expected, &report)
        } else {
            dot_file_challenge::FileChallenge::None
        };
        if challenge != dot_file_challenge::FileChallenge::None {
            let status = if challenge.pause_pending() {
                self.mixed_send_lease = Some(lease);
                "Mixed claim was not finalized. Do not resend.".into()
            } else {
                report.diagnostic().map_or_else(
                    || "Mixed delivery Unknown. Do not resend.".into(),
                    |d| d.label(),
                )
            };
            self.status = challenge.status(status);
            cx.notify();
            return;
        }
        if exact_busy {
            self.busy.remove(&id);
        }
        if !current {
            self.settle_mixed_unknown(
                id,
                expected,
                "Mixed send route, credential or worker identity changed.",
            );
        } else {
            let outcome = self
                .store
                .finish_dot_file_report(&mut self.data, id, expected, report);
            let status=match outcome{
                Ok(SendOutcome::Accepted{remote_id:Some(_)})=>"Dot accepted the exact reviewed mixed message. Refresh history for replies.".into(),
                Ok(_)=>"Mixed delivery unconfirmed. Do not retry automatically.".into(),
                Err(e) if self.data.messages(id).iter().any(|m|m.id==expected.id&&m.delivery==Delivery::Unknown)=>
                    self.data.messages(id).iter().find(|m|m.id==expected.id)
                        .and_then(|m|m.dot_file_upload.as_ref()).and_then(|j|j.last_failure.as_ref())
                        .map_or_else(||format!("Mixed delivery unconfirmed: {e}. No retry; uploaded files may remain."),|d|d.label()),
                Err(e)=>format!("Final mixed receipt could not be saved: {e}. Do not resend."),
            };
            self.status = status;
        }
        cx.notify();
    }
    pub(super) fn mixed_attachment_summary(&self, cx: &App) -> impl IntoElement {
        let text = self.mixed_attachment_dialog.as_ref().map_or_else(
            || "Cancelled mixed read is draining".into(),
            |s| format!("{} mixed attachments · local review", s.rows.len()),
        );
        div()
            .text_xs()
            .text_color(cx.theme().muted_foreground)
            .child(text)
    }
    fn mixed_attachment_body(
        &self,
        state: &MixedDialog,
        height: Pixels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let id = state.id;
        let revision = state.revision;
        let target = format!(
            "{} · profile {} · room {}",
            state.pin.account.name,
            state
                .pin
                .account
                .remote_profile
                .as_deref()
                .unwrap_or_default(),
            state.pin.account.remote_room.as_deref().unwrap_or_default()
        );
        let caption = if state.pin.caption.is_empty() {
            "(No caption)".into()
        } else {
            state.pin.caption.to_string()
        };
        v_flex().id("mixed-dialog").gap_2().min_w_0()
            .child(div().text_sm().child(target.clone().test_text(target)))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Existing caption (unchanged):"))
            .child(div().id("mixed-caption").max_h(px(88.)).overflow_y_scroll().child(caption.clone().test_text(caption)).test_support())
            .child(div().id("mixed-status").text_xs().child(state.status.clone().test_text(state.status.clone())).test_support())
            .when_some(state.prepared.as_ref(),|p,prepared|{
                let receipts=prepared.batch.receipts();
                let size=receipts.iter().map(|r|r.bytes).sum::<u64>();
                let summary=format!("Final reviewed batch: {} files · {size} bytes",receipts.len());
                p.child(div().text_sm().child(summary.clone().test_text(summary)))
                    .when_some(conclave::DotFileJournal::new(&state.pin.account,state.pin.caption.as_str(),receipts).ok(),|p,journal|{
                        let digest=format!("Approval SHA-256: {}",journal.approval_sha256);
                        p.child(div().text_xs().child(digest.clone().test_text(digest)))
                    })
                    .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Send reviewed batch uploads these exact bytes to the selected Dot room and sends one message. No automatic retry; partial uploads may remain."))
            })
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Up to 8 files; 16 MiB each, 32 MiB total. PNG/JPEG sources use bounded sanitized PNG (8 MiB input, 4 MiB output). Size and SHA-256 checked only on Prepare."))
            .child(v_flex().id("mixed-rows").gap_2().max_h(height*0.50).overflow_y_scroll().children(state.rows.iter().enumerate().map(|(index,row)|{
                let row_id=row.id;let path=row.path.display().to_string();
                let hint=format!("{} · {} · {}",row.name,row.mime,if row.image{"PNG sanitizer required"}else{"declared MIME hint"});
                let receipt=state.prepared.as_ref().and_then(|p|p.batch.receipts().get(index));
                let preview=state.prepared.as_ref().and_then(|p|p.previews.get(&row_id));
                v_flex().gap_1().child(h_flex().gap_2().items_center()
                    .child(div().flex_1().min_w_0().text_sm().child(hint.clone().test_text(hint)))
                    .child(Button::new(SharedString::from(format!("mixed-remove-{row_id}"))).small().label("Remove")
                        .disabled(state.pending.is_some()).on_click(cx.listener(move|v,_,_,cx|v.remove_mixed_row(id,revision,row_id,cx)))))
                    .child(div().text_xs().child(path.clone().test_text(path)))
                    .when_some(receipt,|p,r|{
                        let detail=format!("{} bytes · SHA-256 {}",r.bytes,r.sha256);
                        p.child(div().text_xs().child(detail.clone().test_text(detail)))
                            .when_some(r.sanitized_image.as_ref(),|p,img|{let dims=format!("Sanitized PNG · {}×{}",img.width,img.height);p.child(div().text_xs().child(dims.clone().test_text(dims)))})
                    })
                    .when_some(preview,|p,preview|p.child(img(preview.clone()).max_h(px(112.)).object_fit(ObjectFit::Contain)))
            })).test_support())
            .test_support()
    }
}
#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
impl View {
    pub(super) fn mixed_fixture_send_pin(&self) -> Option<SendPin> {
        SendPin::capture(self.mixed_attachment_dialog.as_ref()?)
    }
    pub(super) fn mixed_fixture_stale_send(
        &mut self,
        pin: &SendPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.send_mixed_attachment(pin, w, cx);
    }
    pub(super) fn mixed_fixture_rows(&self) -> Vec<Id> {
        self.mixed_attachment_dialog
            .as_ref()
            .map(|s| s.rows.iter().map(|r| r.id).collect())
            .unwrap_or_default()
    }
    pub(super) fn mixed_fixture_receipts(&self) -> Vec<conclave::dot_upload::FileReceipt> {
        self.mixed_attachment_dialog
            .as_ref()
            .and_then(|s| s.prepared.as_ref())
            .map(|p| p.batch.receipts().to_vec())
            .unwrap_or_default()
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
impl View {
    pub(super) fn finish_mixed_challenge_fixture(
        &mut self,
        route: conclave::active_route::WorkerRoutePin,
        expected: &Message,
        report: FileSendReport,
        replacement: Option<Arc<AtomicBool>>,
        cx: &mut Context<Self>,
    ) {
        let account = route.account().clone();
        let id = account.id;
        let nonce = Id::new_v4();
        let flag = route.cancellation();
        assert!(self.mixed_send_lease.is_none());
        assert!(self.busy.insert(id, flag.clone()).is_none());
        self.mixed_send_lease = Some(MixedSendLease {
            route,
            account,
            generation: self.credentials.generation(id).unwrap(),
            message: expected.id,
            nonce,
            flag,
            invalidated: false,
        });
        if let Some(replacement) = replacement {
            self.busy.insert(id, replacement);
        }
        self.finish_mixed_send(id, nonce, expected, report, cx);
    }
}
