//! Explicit combined reply + generic files. Separate local chooser/review,
//! no mixed/image path, no ordinary send fallback or automatic retry.
use super::*;
use conclave::dot_upload::{
    FileReceipt, PreparedFiles, ReplyFileCompletion, ReplyFilePrepared, ReplyFileReview,
};
use gpui_kit::component::{WindowExt as _, dialog::DialogId};
use std::path::PathBuf;

#[derive(Clone, PartialEq, Eq)]
struct ReplyFilePin {
    account: Account,
    reply_review: Id,
    target: Id,
    generation: Id,
    route_generation: Id,
    settings_generation: Id,
    caption: SharedString,
}
struct Choice {
    paths: Vec<PathBuf>,
    rows: String,
}
struct LocalPrepared {
    id: Id,
    batch: ReplyFilePrepared,
}
#[derive(Clone, PartialEq, Eq)]
struct SendPin {
    dialog: Id,
    prepared: Id,
    receipts: Vec<FileReceipt>,
}
pub(super) struct ReplyFilesDialog {
    id: Id,
    handle: DialogId,
    pin: ReplyFilePin,
    chooser: Option<Id>,
    choice: Option<Choice>,
    pending: Option<Id>,
    prepared: Option<LocalPrepared>,
    status: String,
    invalidated: bool,
}
pub(super) struct ReplyFilesRead {
    dialog: Id,
    token: Id,
    flag: Arc<AtomicBool>,
}
pub(super) struct ReplyFilesLease {
    route: conclave::active_route::WorkerRoutePin,
    account: Account,
    generation: Id,
    message: Id,
    nonce: Id,
    flag: Arc<AtomicBool>,
    invalidated: bool,
}
impl ReplyFilesLease {
    fn current(&self, v: &View) -> bool {
        v.credentials.generation(self.account.id) == Some(self.generation)
            && v.data
                .active_account_for(&self.account, conclave::active_route::RouteUse::Direct)
                .is_ok()
    }
}
fn selected_choice(account: &Account, paths: Vec<PathBuf>) -> conclave::Result<Choice> {
    // The established classifier excludes all image extensions, mixed
    // choices, unsafe paths/names and unsupported metadata. Never read here.
    // Do not create a mixed selection capability: reject any image-like
    // extension through the existing classifier and retain generic only.
    let PickedDotSelection::Generic(picked, rows) =
        PickedDotFiles::classify(account.clone(), paths)?
    else {
        return Err(Error::Invalid(
            "reply with generic files only; images and mixed batches are separate",
        ));
    };
    Ok(Choice {
        paths: picked.paths,
        rows,
    })
}
impl View {
    pub(super) fn reply_files_local_active(&self) -> bool {
        self.reply_files_dialog.is_some() || self.reply_files_read.is_some()
    }
    fn reply_files_pin(&self, id: Id, cx: &App) -> Option<ReplyFilePin> {
        if !self.reply_route_idle(id, cx)
            || self.dot_reply_blocked
            || self.reply_files_lease.is_some()
            || self.workbench_page != WorkbenchPage::Chat
            || self.workbench_section_closed.is_some()
            || self.direct_reader.is_some()
            || self.vault_busy
            || self.account_notes_dialog.is_some()
            || self.account_facts_dialog.is_some()
            || self.room_notes_dialog.is_some()
            || self.memory_migration_dialog.is_some()
            || self.sealed_memory.has_scope(cx)
            || self.dot_goal_change.is_some()
            || self.dot_page_draft.is_some()
            || self.verified_memory_pending.is_some()
            || self.verified_memory_review.is_some()
            || self.schedule_create_review.is_some()
            || self.schedule_timing_review.is_some()
            || self.schedule_delete_dialog.is_some()
            || self.paused_schedule_run_dialog.is_some()
            || self.remote_preview_review.is_some()
            || self.remote_preview_worker.is_some()
            || self.install_account_dialog.is_some()
            || self.clear_account_dialog.is_some()
            || self.remove_unused_dialog.is_some()
            || self.rename_dialog.is_some()
            || self.sections_dialog.is_some()
            || self.dot_batch_dialog.is_some()
            || self.account_file_picker.is_some()
            || self.account_file_review.is_some()
            || self.library_url_review_dialog.is_some()
            || self.selected_export_dialog.is_some()
            || self.mixed_attachment_active()
        {
            return None;
        }
        let draft = self
            .dot_reply_draft
            .as_ref()
            .filter(|d| d.account_id() == id && d.current(&self.data, &self.credentials))?;
        let account = self
            .data
            .active_account(id, conclave::active_route::RouteUse::Direct)
            .ok()?
            .account()
            .clone();
        let caption = self.composer.read(cx).value();
        if caption.len() > conclave::MAX_TEXT {
            return None;
        }
        Some(ReplyFilePin {
            account,
            reply_review: self.dot_reply_review?,
            target: draft.target_id(),
            generation: self.credentials.generation(id)?,
            route_generation: self.profile_switch_route_generation,
            settings_generation: self.app_settings_scope_generation,
            caption,
        })
    }
    fn reply_files_current(&self, d: &ReplyFilesDialog, cx: &App) -> bool {
        !d.invalidated && self.reply_files_pin(d.pin.account.id, cx).as_ref() == Some(&d.pin)
    }
    pub(super) fn reply_files_button(&self, id: Id, cx: &mut Context<Self>) -> Button {
        let painted = self.reply_files_pin(id, cx);
        Button::new("dot-reply-files-open")
            .small()
            .outline()
            .label("Reply with files…")
            .tooltip("Review the exact reply target and generic files before sending")
            .disabled(painted.is_none() || self.reply_files_local_active())
            .on_click(cx.listener(move |v, _, w, cx| {
                if let Some(pin) = painted.as_ref() {
                    v.open_reply_files(pin, w, cx)
                }
            }))
    }
    fn open_reply_files(&mut self, pin: &ReplyFilePin, w: &mut Window, cx: &mut Context<Self>) {
        if self.reply_files_local_active()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.reply_files_pin(pin.account.id, cx).as_ref() != Some(pin)
        {
            return;
        }
        let id = Id::new_v4();
        let weak = cx.weak_entity();
        let opening = std::rc::Rc::new(std::cell::Cell::new(None));
        let close_id = opening.clone();
        let handle=w.open_dialog(cx,move|dialog,window,app|{
            let Some(handle)=close_id.get() else{return dialog;};
            let Some(entity)=weak.upgrade() else{return dialog;};
            let v=entity.read(app);
            let Some(d)=v.reply_files_dialog.as_ref().filter(|d|d.handle==handle&&d.id==id) else{return dialog;};
            let current=v.reply_files_current(d,app);
            let send=d.prepared.as_ref().map(|p|SendPin{dialog:id,prepared:p.id,receipts:p.batch.receipts().to_vec()});
            let ready=send.as_ref().is_some_and(|pin|v.reply_files_send_ready(pin,app));
            let quote=v.dot_reply_draft.as_ref().map(|draft|draft.preview()).unwrap_or_default();
            let caption=d.pin.caption.to_string();
            let choose=weak.clone();let prepare=weak.clone();let cancel=weak.clone();let confirm=weak.clone();let closed=weak.clone();
            let account=d.pin.account.name.clone();
            let workspace=d.pin.account.dot_account_id.as_deref().unwrap_or("Credential default").to_owned();
            let target_profile=d.pin.account.remote_profile.as_deref().unwrap_or("").to_owned();
            let target_room=d.pin.account.remote_room.as_deref().unwrap_or("").to_owned();
            dialog.title("Review reply with generic files").width(window.rem_size()*38.).overlay_closable(false)
                .child(v_flex().id("reply-files-dialog").gap_2().test_support()
                    .child(div().text_xs().child(format!("Account: {account} • Workspace: {workspace}")))
                    .child(div().text_xs().child(format!("Profile: {target_profile} • Room: {target_room}")))
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Reply to"))
                    .child(div().id("reply-files-target-preview").max_h(rems(4.)).overflow_y_scroll().child(div().text_sm().whitespace_normal().child(quote.clone().test_text(quote))).test_support())
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Exact caption"))
                    .child(div().id("reply-files-caption-preview").max_h(rems(4.)).overflow_y_scroll().child(div().text_sm().whitespace_normal().child(if caption.is_empty(){"No caption (files only)".into()}else{caption.clone()})).test_support())
                    .child(div().text_xs().child("1–8 generic files only, 16 MiB per file / 32 MiB total. Prepare reads only the selected paths; send rechecks the exact reply target before upload and before one final message POST. No retry or ordinary-file fallback."))
                    .child(Button::new("reply-files-choose").small().label(if d.chooser.is_some(){"Choosing…"}else{"Choose files…"})
                        .disabled(!current||d.chooser.is_some()||d.pending.is_some()||d.prepared.is_some())
                        .on_click(move|_,w,app|{let _=choose.update(app,|v,cx|v.choose_reply_files(id,w,cx));}))
                    .when_some(d.choice.as_ref(),|p,choice|p.child(
                        div().id("reply-files-selection").max_h(rems(7.)).overflow_y_scroll()
                            .child(v_flex().gap_1().children(choice.rows.lines().map(|line|div().text_xs().whitespace_normal().child(line.to_owned())))).test_support()))
                    .when(d.choice.is_some()&&d.prepared.is_none(),|p|p.child(Button::new("reply-files-prepare").small().label(if d.pending.is_some(){"Preparing…"}else{"Prepare selected files locally"})
                        .disabled(!current||d.pending.is_some()||d.chooser.is_some())
                        .on_click(move|_,w,app|{let _=prepare.update(app,|v,cx|v.prepare_reply_files(id,w,cx));})))
                    .when_some(d.prepared.as_ref(),|p,prepared|p.child(
                        div().id("reply-files-receipts").max_h(rems(12.)).overflow_y_scroll()
                            .child(v_flex().gap_2().children(prepared.batch.receipts().iter().map(|file|{
                                let line=format!("{} • {} • {} bytes",file.name,file.mime_type,file.bytes);
                                let sha=format!("SHA-256: {}",file.sha256);
                                v_flex().gap_1().child(div().text_xs().child(line.clone().test_text(line))).child(div().text_xs().child(sha.clone().test_text(sha)))
                            }))).test_support()))
                    .child(div().id("reply-files-status").text_xs().child(d.status.clone().test_text(d.status.clone())).test_support())
                    .when(!current,|p|p.child(div().text_xs().child("Reply, caption or route changed. Cancel and reopen; nothing sent."))))
                .footer(h_flex().gap_2().flex_wrap()
                    .child(Button::new("reply-files-cancel").label("Cancel").on_click(move|_,w,app|{let _=cancel.update(app,|v,cx|v.close_reply_files(handle,id,w,cx));}))
                    .child(Button::new("reply-files-send-confirm").primary().label("Send reviewed reply with files").disabled(!ready)
                        .on_click(move|_,w,app|{if let Some(pin)=send.as_ref(){let _=confirm.update(app,|v,cx|v.send_reply_files(handle,pin,w,cx));}})))
                .on_close(move|_,_,app|{let _=closed.update(app,|v,cx|{
                    if v.reply_files_dialog.as_ref().is_some_and(|d|d.handle==handle&&d.id==id){
                        v.reply_files_dialog=None;v.cancel_reply_files_read(id);cx.notify();
                    }
                });})
        });
        opening.set(Some(handle));
        self.reply_files_dialog = Some(ReplyFilesDialog {
            id,
            handle,
            pin: pin.clone(),
            chooser: None,
            choice: None,
            pending: None,
            prepared: None,
            status: "Select exact local files; nothing read or sent.".into(),
            invalidated: false,
        });
        cx.notify();
    }
    pub(super) fn invalidate_reply_files_caption(&mut self, cx: &App) {
        if let Some(d) = self.reply_files_dialog.as_mut()
            && d.pin.caption != self.composer.read(cx).value()
        {
            d.invalidated = true;
        }
    }
    fn cancel_reply_files_read(&self, id: Id) {
        if let Some(read) = self.reply_files_read.as_ref().filter(|r| r.dialog == id) {
            read.flag.store(true, Ordering::Release);
        }
    }
    fn close_reply_files(
        &mut self,
        handle: DialogId,
        id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .reply_files_dialog
            .as_ref()
            .is_some_and(|d| d.handle == handle && d.id == id)
        {
            self.reply_files_dialog = None;
            self.cancel_reply_files_read(id);
            w.close_dialog_by_id(handle, cx);
            cx.notify();
        }
    }
    pub(super) fn invalidate_reply_files(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(lease) = self.reply_files_lease.as_mut() {
            let current = self.credentials.generation(lease.account.id) == Some(lease.generation)
                && self
                    .data
                    .active_account_for(&lease.account, conclave::active_route::RouteUse::Direct)
                    .is_ok();
            if !current && !lease.invalidated {
                lease.invalidated = true;
                lease.flag.store(true, Ordering::Release);
                cx.notify();
            }
        }
        if let Some((handle, id)) = self
            .reply_files_dialog
            .as_ref()
            .filter(|d| !self.reply_files_current(d, cx))
            .map(|d| (d.handle, d.id))
        {
            self.reply_files_dialog = None;
            self.cancel_reply_files_read(id);
            w.defer(cx, move |w, cx| w.close_dialog_by_id(handle, cx));
            cx.notify();
        }
    }
    fn choose_reply_files(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        if !self.reply_files_dialog.as_ref().is_some_and(|d| {
            d.id == id
                && self.reply_files_current(d, cx)
                && d.chooser.is_none()
                && d.pending.is_none()
                && d.prepared.is_none()
        }) {
            return;
        }
        let token = Id::new_v4();
        let state = self.reply_files_dialog.as_mut().unwrap();
        state.chooser = Some(token);
        state.choice = None;
        state.status = "Choose generic files. Nothing read yet.".into();
        let response = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Choose up to 8 generic reply files".into()),
        });
        cx.notify();
        cx.spawn_in(w, async move |weak, cx| {
            let result = response.await;
            let _ = weak.update_in(cx, |v, _, cx| {
                let paths = match result {
                    Ok(Ok(Some(paths))) => Ok(Some(paths)),
                    Ok(Ok(None)) => Ok(None),
                    _ => Err(()),
                };
                v.apply_reply_files_choice(id, token, paths, cx);
            });
        })
        .detach();
    }
    fn apply_reply_files_choice(
        &mut self,
        id: Id,
        token: Id,
        paths: std::result::Result<Option<Vec<PathBuf>>, ()>,
        cx: &mut Context<Self>,
    ) {
        if !self.reply_files_dialog.as_ref().is_some_and(|d| {
            d.id == id && d.chooser == Some(token) && self.reply_files_current(d, cx)
        }) {
            return;
        }
        let d = self.reply_files_dialog.as_mut().unwrap();
        d.chooser = None;
        d.status = match paths {
            Ok(Some(paths)) => match selected_choice(&d.pin.account, paths) {
                Ok(choice) => {
                    d.choice = Some(choice);
                    "Selected exact paths. Prepare locally to review bytes and checksums.".into()
                }
                Err(e) => format!("No eligible files selected: {e}. Nothing read."),
            },
            Ok(None) => "Chooser cancelled. Nothing read.".into(),
            Err(()) => system_chooser_failure_status(SystemChooserFailure::Read),
        };
        cx.notify();
    }
    fn prepare_reply_files(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        if self.reply_files_read.is_some()
            || !self.reply_files_dialog.as_ref().is_some_and(|d| {
                d.id == id
                    && self.reply_files_current(d, cx)
                    && d.chooser.is_none()
                    && d.pending.is_none()
                    && d.prepared.is_none()
                    && d.choice.is_some()
            })
        {
            return;
        }
        let token = Id::new_v4();
        let d = self.reply_files_dialog.as_mut().unwrap();
        let choice = d.choice.as_ref().unwrap();
        let account = d.pin.account.clone();
        let paths = choice.paths.clone();
        let rows = choice.rows.clone();
        d.pending = Some(token);
        d.status = "Preparing only the explicitly chosen files locally…".into();
        let flag = Arc::new(AtomicBool::new(false));
        self.reply_files_read = Some(ReplyFilesRead {
            dialog: id,
            token,
            flag: flag.clone(),
        });
        let worker_flag = flag.clone();
        let task = cx.background_executor().spawn(async move {
            if worker_flag.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            let selected = DotFilesDraft::parse_rows(&rows)?;
            let prepared = PreparedFiles::open_picker_selection(&account, &selected, &paths, true)?;
            if worker_flag.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            Ok(prepared)
        });
        cx.notify();
        cx.spawn_in(w, async move |weak, cx| {
            let result = task.await;
            let _ = weak.update_in(cx, |v, _, cx| {
                v.finish_reply_files_read(id, token, &flag, result, cx)
            });
        })
        .detach();
    }
    fn finish_reply_files_read(
        &mut self,
        id: Id,
        token: Id,
        flag: &Arc<AtomicBool>,
        result: conclave::Result<PreparedFiles>,
        cx: &mut Context<Self>,
    ) {
        if !self
            .reply_files_read
            .as_ref()
            .is_some_and(|r| r.dialog == id && r.token == token && Arc::ptr_eq(&r.flag, flag))
        {
            return;
        }
        self.reply_files_read = None;
        if flag.load(Ordering::Acquire)
            || !self.reply_files_dialog.as_ref().is_some_and(|d| {
                d.id == id && d.pending == Some(token) && self.reply_files_current(d, cx)
            })
        {
            cx.notify();
            return;
        }
        let pin = self.reply_files_dialog.as_ref().unwrap().pin.clone();
        let prepared = result.and_then(|files| {
            let draft = conclave::dot_reply_send::ReplyDraft::prepare(
                &self.data,
                &self.credentials,
                pin.account.id,
                pin.target,
            )?;
            ReplyFilePrepared::prepare(
                &self.data,
                &self.credentials,
                draft,
                files,
                pin.caption.as_ref(),
                &self.room_caps_busy_ids(),
            )
        });
        let d = self.reply_files_dialog.as_mut().unwrap();
        d.pending = None;
        d.status = match prepared {
            Ok(batch) => {
                d.prepared = Some(LocalPrepared {
                    id: Id::new_v4(),
                    batch,
                });
                "Review exact caption, target and ordered file receipts. Nothing uploaded.".into()
            }
            Err(e) => {
                format!("Local preparation blocked: {e}. Original reply and caption preserved.")
            }
        };
        cx.notify();
    }
    fn reply_files_send_ready(&self, pin: &SendPin, cx: &App) -> bool {
        let Some(d) = self.reply_files_dialog.as_ref().filter(|d| {
            d.id == pin.dialog
                && self.reply_files_current(d, cx)
                && d.pending.is_none()
                && d.chooser.is_none()
        }) else {
            return false;
        };
        let Some(prepared) = d.prepared.as_ref().filter(|p| p.id == pin.prepared) else {
            return false;
        };
        let blocked = self.room_caps_busy_ids();
        prepared.batch.matches_current(
            &self.data,
            &self.credentials,
            &ReplyFileReview {
                target: d.pin.target,
                caption: d.pin.caption.as_ref(),
                receipts: &pin.receipts,
                explicit_confirm: true,
                blocked: &blocked,
            },
        )
    }
    fn send_reply_files(
        &mut self,
        handle: DialogId,
        pin: &SendPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || !self.reply_files_send_ready(pin, cx)
            || !self.restored_draft_send_ok(cx)
            || !self
                .reply_files_dialog
                .as_ref()
                .is_some_and(|d| d.handle == handle && d.id == pin.dialog)
        {
            return;
        }
        let blocked = self.room_caps_busy_ids();
        let d = self.reply_files_dialog.as_mut().unwrap();
        let source = d.pin.clone();
        let Ok(route) = conclave::active_route::WorkerRoutePin::capture(
            &self.data,
            &self.credentials,
            source.account.id,
            conclave::active_route::RouteUse::Direct,
        ) else {
            return;
        };
        if route.account() != &source.account {
            return;
        }
        let prepared = d.prepared.take().unwrap();
        let review = ReplyFileReview {
            target: source.target,
            caption: source.caption.as_ref(),
            receipts: &pin.receipts,
            explicit_confirm: true,
            blocked: &blocked,
        };
        let claim = match prepared.batch.claim(
            &self.store,
            &mut self.data,
            &self.credentials,
            &review,
        ) {
            Ok(claim) => claim,
            Err(e) => {
                d.status = format!(
                    "Local claim not confirmed: {e}. Nothing sent; original reply/caption preserved. Inspect workspace before another review."
                );
                cx.notify();
                return;
            }
        };
        let id = source.account.id;
        let message = claim.message().id;
        let worker = claim.authorize(&self.data, &self.credentials, &self.room_caps_busy_ids());
        // Durable Sending saved. Clear only this exact original reply and
        // composer, never on chooser/read/review cancellation or failed claim.
        self.close_reply_files(handle, pin.dialog, w, cx);
        self.dot_reply_draft = None;
        self.dot_reply_review = None;
        self.dot_reply_blocked = false;
        self.restored_draft = None;
        self.composer
            .update(cx, |input, cx| input.set_value("", w, cx));
        self.stop_dot_watch();
        let worker = match worker {
            Ok(worker) => worker,
            Err(completion) => {
                self.settle_reply_files(id, message, *completion, cx);
                return;
            }
        };
        let nonce = Id::new_v4();
        let flag = route.cancellation();
        self.busy.insert(id, flag.clone());
        self.reply_files_lease = Some(ReplyFilesLease {
            route,
            account: source.account,
            generation: source.generation,
            message,
            nonce,
            flag: flag.clone(),
            invalidated: false,
        });
        self.status="Verifying reply target, uploading reviewed generic files, then verifying again before one message POST…".into();
        cx.notify();
        #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
        let fixture = self.reply_files_fixture_cancel_send;
        let task = cx.background_executor().spawn(async move {
            #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
            if fixture {
                return worker.cancelled_before_transport_fixture();
            }
            worker.send(&flag)
        });
        cx.spawn(async move |weak, cx| {
            let completion = task.await;
            let _ = weak.update(cx, |v, cx| {
                v.finish_reply_files(id, nonce, message, completion, cx)
            });
        })
        .detach();
    }
    fn settle_reply_files(
        &mut self,
        id: Id,
        message: Id,
        completion: ReplyFileCompletion,
        cx: &mut Context<Self>,
    ) {
        let result =
            self.store
                .finish_dot_reply_files(&mut self.data, &self.credentials, completion);
        self.status=match result{
            Ok(SendOutcome::Accepted{remote_id:Some(_)})=>"Dot accepted the exact reply with reviewed generic files. Refresh history for responses.".into(),
            Ok(_)=>"Reply-file delivery unconfirmed. Do not resend automatically.".into(),
            Err(e) if self.data.messages(id).iter().any(|row|row.id==message&&row.delivery==Delivery::Unknown)=>
                self.data.messages(id).iter().find(|row|row.id==message).and_then(|row|row.dot_file_upload.as_ref())
                    .and_then(|journal|journal.last_failure.as_ref()).map_or_else(||format!("Reply-file delivery Unknown: {e}. No retry or fallback."),|d|d.label()),
            Err(e)=>format!("Reply-file receipt not finalized: {e}. Inspect workspace; do not resend."),
        };
        cx.notify();
    }
    fn finish_reply_files(
        &mut self,
        id: Id,
        nonce: Id,
        message: Id,
        completion: ReplyFileCompletion,
        cx: &mut Context<Self>,
    ) {
        if !self.reply_files_lease.as_ref().is_some_and(|lease| {
            lease.account.id == id && lease.nonce == nonce && lease.message == message
        }) {
            return;
        }
        let lease = self.reply_files_lease.take().unwrap();
        let exact_busy = self
            .busy
            .get(&id)
            .is_some_and(|flag| Arc::ptr_eq(flag, &lease.flag));
        let current = exact_busy
            && !lease.invalidated
            && !lease.flag.load(Ordering::Acquire)
            && lease.current(self)
            && lease
                .route
                .require_current_callback(&self.data, &self.credentials, self.busy.get(&id))
                .is_ok();
        let challenge = if current {
            self.finish_typed_file_challenge(
                &lease.route,
                message,
                dot_file_challenge::TypedFileChallenge::Reply(&completion),
            )
        } else {
            dot_file_challenge::FileChallenge::None
        };
        if challenge != dot_file_challenge::FileChallenge::None {
            let status = if challenge.pause_pending() {
                self.reply_files_lease = Some(lease);
                "Reply-file claim was not finalized. Do not resend.".into()
            } else {
                completion.diagnostic().map_or_else(
                    || "Reply-file delivery Unknown. Do not resend.".into(),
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
        let completion = if current {
            completion
        } else {
            completion.invalidate_route()
        };
        self.settle_reply_files(id, message, completion, cx);
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::{
        component::{Theme, ThemeMode},
        test::TestWindowExt,
    };
    use std::{cell::RefCell, rc::Rc, time::Duration};

    #[::core::prelude::v1::test]
    fn native_reviewed_generic_reply_files_claim_and_cancelled_pretransport() {
        std::thread::Builder::new()
            .name("reply-files-review".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(exercise)
            .unwrap()
            .join()
            .unwrap();
    }

    fn exercise() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let fixture = dir.path().join("review.txt");
        std::fs::write(&fixture, b"generic reviewed bytes").unwrap();
        let store = Store::new(path.clone()).lock().unwrap();
        let mut snapshot = Snapshot::default();
        let mut account = Account::new(
            "Synthetic reply files",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.set_dot_account_id("fixture-workspace").unwrap();
        account.remote_profile = Some("fixture-profile".into());
        account.remote_room = Some("fixture-room".into());
        let id = account.id;
        snapshot.add_account(account).unwrap();
        let mut source = Message::new(
            Role::Assistant,
            "Exact source for file reply".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        source.remote_id = Some("fixture-message".into());
        let target = source.id;
        snapshot.append(id, source).unwrap();
        store.save(&snapshot).unwrap();
        let baseline = std::fs::read(&path).unwrap();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
        let mut cx = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(gpui_kit::init);
        cx.update(|app| Theme::change(ThemeMode::Light, None, app));
        let opening = cx.update(move |app| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: size(px(1440.), px(900.)),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                app,
                move |w, cx| {
                    let v = cx.new(move |cx| View::new(store, snapshot, w, cx));
                    *capture.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        cx.run_until_parked();
        let window = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        let review = Id::new_v4();
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                // Synthetic token is never available to transport; fixtures
                // bypass both text-reply dispatch and combined worker transport.
                v.reply_files_fixture_cancel_send = true;
                v.reply_test_forbid_dispatch = true;
                v.navigate(Selection::Account(id), w, cx);
                v.credentials
                    .set(id, "synthetic-reply-files-no-provider".into())
                    .unwrap();
                v.dot_reply_draft = Some(
                    conclave::dot_reply_send::ReplyDraft::prepare(
                        &v.data,
                        &v.credentials,
                        id,
                        target,
                    )
                    .unwrap(),
                );
                v.dot_reply_review = Some(review);
                v.composer
                    .update(cx, |input, cx| input.set_value("Reviewed caption", w, cx));
                cx.notify();
            })
        })
        .unwrap();
        cx.run_until_parked();
        // A cancelled local file read can still own a lease after the
        // dialog is gone. Escape must not discard the quoted reply here.
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                v.reply_files_read = Some(ReplyFilesRead {
                    dialog: Id::new_v4(),
                    token: Id::new_v4(),
                    flag: Arc::new(AtomicBool::new(true)),
                });
                v.composer.read(cx).focus_handle(cx).focus(w, cx);
                cx.notify();
            });
            w.render_frame(app);
            w.press("escape", app);
            assert!(view.read(app).reply_intent_pending());
            assert_eq!(view.read(app).dot_reply_review, Some(review));
            assert_eq!(
                view.read(app).composer.read(app).value().as_ref(),
                "Reviewed caption"
            );
            view.update(app, |v, cx| {
                v.reply_files_read = None;
                cx.notify();
            });
        })
        .unwrap();
        let open_and_prepare = |cx: &mut gpui_kit::HeadlessAppContext| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                assert_ne!(w.find("dot-reply-files-open").disabled(), Some(true));
                w.click("dot-reply-files-open", app);
                view.update(app, |v, cx| {
                    assert!(!v.keyboard_cancel_dot_reply(id, review, w, cx));
                    assert!(v.reply_intent_pending());
                });
                let failed_status = system_chooser_failure_status(SystemChooserFailure::Read);
                for (result, expected) in [
                    (Err(()), failed_status.as_str()),
                    (Ok(None), "Chooser cancelled. Nothing read."),
                ] {
                    view.update(app, |v, cx| {
                        let token = Id::new_v4();
                        let d = v.reply_files_dialog.as_mut().unwrap();
                        let dialog = d.id;
                        d.chooser = Some(token);
                        v.apply_reply_files_choice(dialog, token, result, cx);
                        let d = v.reply_files_dialog.as_ref().unwrap();
                        assert_eq!(d.status, expected);
                        assert!(
                            d.choice.is_none()
                                && d.chooser.is_none()
                                && d.pending.is_none()
                                && d.prepared.is_none()
                        );
                    });
                    w.render_frame(app);
                    assert!(
                        gpui_kit::base::test_support::texts(w)
                            .iter()
                            .any(|t| t.text() == expected
                                && t.path().contains(&"reply-files-status".into()))
                    );
                    assert_eq!(w.find("reply-files-send-confirm").disabled(), Some(true));
                }
                let token = Id::new_v4();
                view.update(app, |v, cx| {
                    let d = v.reply_files_dialog.as_mut().unwrap();
                    let dialog = d.id;
                    d.chooser = Some(token);
                    v.apply_reply_files_choice(dialog, token, Ok(Some(vec![fixture.clone()])), cx);
                    let d = v.reply_files_dialog.as_ref().unwrap();
                    assert!(d.choice.is_some() && d.prepared.is_none() && d.pending.is_none());
                });
                w.render_frame(app);
                assert_eq!(w.find("reply-files-send-confirm").disabled(), Some(true));
                w.click("reply-files-prepare", app);
            })
            .unwrap();
            cx.run_until_parked();
            cx.update(|app| {
                let v = view.read(app);
                let prepared = v
                    .reply_files_dialog
                    .as_ref()
                    .unwrap()
                    .prepared
                    .as_ref()
                    .unwrap();
                assert_eq!(prepared.batch.receipts().len(), 1);
                assert_eq!(prepared.batch.receipts()[0].name, "review.txt");
                assert_eq!(prepared.batch.receipts()[0].bytes, 22);
            });
            assert_eq!(std::fs::read(&path).unwrap(), baseline);
        };
        open_and_prepare(&mut cx);
        let (old_handle, old) = cx.update(|app| {
            let d = view.read(app).reply_files_dialog.as_ref().unwrap();
            let p = d.prepared.as_ref().unwrap();
            (
                d.handle,
                SendPin {
                    dialog: d.id,
                    prepared: p.id,
                    receipts: p.batch.receipts().to_vec(),
                },
            )
        });
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            w.click("reply-files-cancel", app);
            let v = view.read(app);
            assert_eq!(v.dot_reply_review, Some(review));
            assert_eq!(v.composer.read(app).value().as_ref(), "Reviewed caption");
        })
        .unwrap();
        cx.advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        open_and_prepare(&mut cx);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| v.send_reply_files(old_handle, &old, w, cx));
            assert!(view.read(app).reply_files_dialog.is_some());
            assert_eq!(std::fs::read(&path).unwrap(), baseline);
            w.render_frame(app);
            assert_ne!(w.find("reply-files-send-confirm").disabled(), Some(true));
            w.click("reply-files-send-confirm", app);
        })
        .unwrap();
        cx.run_until_parked();
        let sent = cx.update(|app| {
            let v = view.read(app);
            let rows = v.data.messages(id);
            assert_eq!(rows.len(), 2);
            let result = rows.last().unwrap();
            assert_eq!(result.text, "Reviewed caption");
            assert_eq!(result.delivery, Delivery::Unknown);
            assert!(result.remote_id.is_none() && result.dot_reply_send.is_none());
            let journal = result.dot_file_upload.as_ref().unwrap();
            assert_eq!(journal.reply_intent.as_ref().unwrap().target_id(), target);
            assert_eq!(journal.files.len(), 1);
            assert!(v.reply_files_lease.is_none() && !v.busy.contains_key(&id));
            assert!(v.dot_reply_draft.is_none());
            let persisted: Snapshot =
                serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            assert_eq!(persisted.messages(id).last().unwrap(), result);
            result.id
        });
        cx.advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            assert!(
                w.try_find(SharedString::from(format!("reply-files-record-{sent}")))
                    .is_some()
            );
            w.click("dot-outbox-toggle", app);
            assert!(view.read(app).dot_outbox_open);
            w.render_frame(app);
            assert!(
                w.try_find(SharedString::from(format!("outbox-reply-files-{sent}")))
                    .is_some()
            );
        })
        .unwrap();
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
impl View {
    pub(super) fn finish_reply_files_challenge_fixture(
        &mut self,
        route: conclave::active_route::WorkerRoutePin,
        expected: &Message,
        completion: ReplyFileCompletion,
        replacement: Option<Arc<AtomicBool>>,
        cx: &mut Context<Self>,
    ) {
        let account = route.account().clone();
        let id = account.id;
        let nonce = Id::new_v4();
        let flag = route.cancellation();
        assert!(self.reply_files_lease.is_none());
        assert!(self.busy.insert(id, flag.clone()).is_none());
        self.reply_files_lease = Some(ReplyFilesLease {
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
        self.finish_reply_files(id, nonce, expected.id, completion, cx);
    }
}
