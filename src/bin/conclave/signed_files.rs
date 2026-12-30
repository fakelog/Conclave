//! Explicit alternate generic-file transport. Consumes a previously read
//! local batch into its own reviewed approval, never a fallback after send.
use super::*;
use conclave::dot_upload::{
    FileReceipt, SignedFileCompletion, SignedFilePrepared, SignedFileReview,
};
use gpui_kit::component::{WindowExt as _, dialog::DialogId};

#[derive(Clone, PartialEq, Eq)]
struct Pin {
    account: Account,
    generation: Id,
    route_generation: Id,
    settings_generation: Id,
    review_id: Id,
    root: String,
    rows: String,
    caption: String,
    paths: Option<Vec<std::path::PathBuf>>,
    receipts: Vec<FileReceipt>,
}
pub(super) struct SignedDialog {
    id: Id,
    handle: DialogId,
    pin: Pin,
    prepared: SignedFilePrepared,
    invalidated: bool,
}
pub(super) struct SignedLease {
    route: conclave::active_route::WorkerRoutePin,
    account: Account,
    generation: Id,
    message: Id,
    nonce: Id,
    flag: Arc<AtomicBool>,
    invalidated: bool,
}
impl SignedLease {
    fn current(&self, v: &View) -> bool {
        v.credentials.generation(self.account.id) == Some(self.generation)
            && v.data
                .active_account_for(&self.account, conclave::active_route::RouteUse::Direct)
                .is_ok()
    }
}
impl View {
    fn signed_route_idle(&self, id: Id, cx: &App) -> bool {
        self.selection == Selection::Account(id)
            && self.dot_pane == DotPane::Media
            && self.inspector
            && self.workbench_page == WorkbenchPage::Chat
            && self.workbench_section_closed.is_none()
            && !self.adding
            && !self.room_creating
            && !self.group_management
            && !self.app_settings_open
            && !self.vault_busy
            && self.workbench_tool.is_none()
            && self.command_palette.is_none()
            && self.saved_document.is_none()
            && self.direct_reader.is_none()
            && !self.reply_intent_pending()
            && !self.reply_files_local_active()
            && !self.mixed_attachment_active()
            && self.dot_picker_request.is_none()
            && self.picked_image().is_none()
            && self.dot_image.is_none()
            && !self.native.has_draft(cx)
            && !self.restored_draft_stale()
            && self.account_notes_dialog.is_none()
            && self.account_facts_dialog.is_none()
            && self.room_notes_dialog.is_none()
            && self.memory_migration_dialog.is_none()
            && !self.sealed_memory.has_scope(cx)
            && self.dot_goal_change.is_none()
            && self.dot_runtime_change.is_none()
            && self.dot_create_draft.is_none()
            && self.dot_page_draft.is_none()
            && self.group_forward.is_none()
            && self.group_final_dialog.is_none()
            && self.group_text_dialog.is_none()
            && self.room_note_prompt_dialog.is_none()
            && self.metadata_dialog.is_none()
            && self.install_account_dialog.is_none()
            && self.clear_account_dialog.is_none()
            && self.remove_unused_dialog.is_none()
            && self.rename_dialog.is_none()
            && self.sections_dialog.is_none()
            && self.dot_batch_dialog.is_none()
            && self.schedule_create_review.is_none()
            && self.schedule_timing_review.is_none()
            && self.schedule_delete_dialog.is_none()
            && self.paused_schedule_run_dialog.is_none()
            && self.remote_preview_review.is_none()
            && self.verified_memory_pending.is_none()
            && self.verified_memory_review.is_none()
            && self.credentials.contains(id)
            && !self.direct_dot_send_blocked(id)
            && self
                .data
                .active_account(id, conclave::active_route::RouteUse::Direct)
                .is_ok_and(|route| {
                    let a = route.account();
                    a.provider == Provider::Dot
                        && a.remote_room.is_some()
                        && a.remote_profile.is_some()
                })
    }
    fn signed_pin(&self, id: Id, cx: &App) -> Option<Pin> {
        if !self.signed_route_idle(id, cx)
            || self.signed_files_dialog.is_some()
            || self.signed_files_lease.is_some()
        {
            return None;
        }
        let account = self.data.account(id).ok()?.clone();
        let draft = self.dot_files.as_ref()?;
        let root = self.workspace_root.read(cx).value().to_string();
        let rows = self.dot_files_input.read(cx).value().to_string();
        let caption = self.composer.read(cx).value().to_string();
        if !draft.matches(&account, &root, &rows, &caption) {
            return None;
        }
        let paths = self.picked_dot_files.as_ref().map(|p| p.paths.clone());
        if paths.as_ref().is_some_and(Vec::is_empty) {
            return None;
        }
        Some(Pin {
            account,
            generation: self.credentials.generation(id)?,
            route_generation: self.profile_switch_route_generation,
            settings_generation: self.app_settings_scope_generation,
            review_id: draft.review_id,
            root,
            rows,
            caption,
            paths,
            receipts: draft.prepared.receipts().to_vec(),
        })
    }
    fn signed_scope_current(&self, pin: &Pin, cx: &App) -> bool {
        self.signed_route_idle(pin.account.id, cx)
            && self.data.account(pin.account.id).ok() == Some(&pin.account)
            && self.credentials.generation(pin.account.id) == Some(pin.generation)
            && self.profile_switch_route_generation == pin.route_generation
            && self.app_settings_scope_generation == pin.settings_generation
            && self.workspace_root.read(cx).value().as_ref() == pin.root
            && self.dot_files_input.read(cx).value().as_ref() == pin.rows
            && self.composer.read(cx).value().as_ref() == pin.caption
            && self.picked_dot_files.as_ref().map(|p| p.paths.as_slice()) == pin.paths.as_deref()
    }
    pub(super) fn signed_files_scope_blocks(&self, id: Id) -> bool {
        self.signed_files_dialog.as_ref().is_some_and(|d| {
            d.pin.account.id == id
                || self
                    .data
                    .account(id)
                    .is_ok_and(|a| conclave::room_dispatch_fence::dot_alias(&d.pin.account, a))
        })
    }
    pub(super) fn invalidate_signed_fields(&mut self, cx: &App) {
        if let Some(d) = self.signed_files_dialog.as_mut()
            && (self.workspace_root.read(cx).value().as_ref() != d.pin.root
                || self.dot_files_input.read(cx).value().as_ref() != d.pin.rows
                || self.composer.read(cx).value().as_ref() != d.pin.caption)
        {
            d.invalidated = true;
        }
    }
    pub(super) fn signed_files_button(&self, id: Id, cx: &mut Context<Self>) -> Button {
        let painted = self.signed_pin(id, cx);
        Button::new("dot-files-signed-review")
            .outline()
            .label("Review BotArk signed transport…")
            .tooltip("Alternative transport, never an automatic retry or fallback")
            .disabled(painted.is_none())
            .on_click(cx.listener(move |v, _, w, cx| {
                if let Some(pin) = painted.as_ref() {
                    v.open_signed_files(pin, w, cx)
                }
            }))
    }
    fn open_signed_files(&mut self, pin: &Pin, w: &mut Window, cx: &mut Context<Self>) {
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.signed_pin(pin.account.id, cx).as_ref() != Some(pin)
        {
            return;
        }
        let Some(draft) = self.dot_files.take() else {
            return;
        };
        let prepared = match SignedFilePrepared::prepare(
            &self.data,
            &self.credentials,
            draft.prepared,
            &pin.caption,
            &self.room_caps_busy_ids(),
        ) {
            Ok(v) => v,
            Err(e) => {
                self.status = format!(
                    "Signed review unavailable: {e}. Paths and caption preserved; review again."
                );
                cx.notify();
                return;
            }
        };
        let id = Id::new_v4();
        let weak = cx.weak_entity();
        let opening = std::rc::Rc::new(std::cell::Cell::new(None));
        let close_id = opening.clone();
        let handle=w.open_dialog(cx,move|dialog,window,app|{
            let Some(handle)=close_id.get()else{return dialog;};
            let Some(entity)=weak.upgrade()else{return dialog;};
            let v=entity.read(app);
            let Some(d)=v.signed_files_dialog.as_ref().filter(|d|d.handle==handle&&d.id==id)else{return dialog;};
            let ready=v.signed_files_ready(d,app);
            let caption=d.pin.caption.clone();
            let account=d.pin.account.name.clone();
            let workspace=d.pin.account.dot_account_id.as_deref().unwrap_or("Credential default").to_owned();
            let profile=d.pin.account.remote_profile.clone().unwrap_or_default();
            let room=d.pin.account.remote_room.clone().unwrap_or_default();
            let cancel=weak.clone();let confirm=weak.clone();let closed=weak.clone();
            dialog.title("Review BotArk signed file transport").width(window.rem_size()*38.).overlay_closable(false)
                .child(v_flex().id("signed-files-dialog").gap_2().test_support()
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Alternative generic-file transport"))
                    .child(div().text_xs().child(format!("Account: {account} • Workspace: {workspace}")))
                    .child(div().text_xs().child(format!("Profile: {profile} • Room: {room}")))
                    .child(div().text_xs().child("Registers each generic file, uploads its reviewed bytes to a provider-issued signed storage destination, registers completion, then posts one reviewed message. No bearer token sent to storage. No fallback or automatic retry; files may remain registered if the final message is not confirmed."))
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Exact caption"))
                    .child(div().id("signed-files-caption").max_h(rems(4.)).overflow_y_scroll().child(div().text_sm().whitespace_normal().child(if caption.is_empty(){"No caption (files only)".into()}else{caption})).test_support())
                    .child(div().id("signed-files-receipts").max_h(rems(12.)).overflow_y_scroll().child(v_flex().gap_2().children(d.prepared.receipts().iter().map(|f|{
                        let line=format!("{} • {} • {} bytes",f.name,f.mime_type,f.bytes);
                        let sha=format!("SHA-256: {}",f.sha256);
                        v_flex().gap_1().child(div().text_xs().child(line.clone().test_text(line))).child(div().text_xs().child(sha.clone().test_text(sha)))
                    }))).test_support())
                    .child(div().text_xs().child("Cancel preserves selection and caption; prepare a fresh local review before either transport. Nothing uploaded yet."))
                    .when(!ready,|p|p.child(div().text_xs().child("Exact route or review changed; cancel and review again."))))
                .footer(h_flex().gap_2().flex_wrap()
                    .child(Button::new("signed-files-cancel").label("Cancel").on_click(move|_,w,app|{let _=cancel.update(app,|v,cx|v.close_signed_files(handle,id,w,cx));}))
                    .child(Button::new("signed-files-confirm").primary().label("Send using BotArk signed transport").disabled(!ready).on_click(move|_,w,app|{let _=confirm.update(app,|v,cx|v.send_signed_files(handle,id,w,cx));})))
                .on_close(move|_,_,app|{let _=closed.update(app,|v,cx|{
                    if v.signed_files_dialog.as_ref().is_some_and(|d|d.id==id&&d.handle==handle){
                        v.signed_files_dialog=None;v.status="Signed review closed; file selection and caption preserved. Nothing uploaded.".into();cx.notify();
                    }
                });})
        });
        opening.set(Some(handle));
        self.signed_files_dialog = Some(SignedDialog {
            id,
            handle,
            pin: pin.clone(),
            prepared,
            invalidated: false,
        });
        cx.notify();
    }
    fn signed_files_ready(&self, d: &SignedDialog, cx: &App) -> bool {
        !d.invalidated
            && self.signed_scope_current(&d.pin, cx)
            && self.dot_files.is_none()
            && d.prepared.matches_current(
                &self.data,
                &self.credentials,
                &SignedFileReview {
                    caption: &d.pin.caption,
                    receipts: &d.pin.receipts,
                    explicit_signed_transport: true,
                    blocked: &self.room_caps_busy_ids(),
                },
            )
    }
    fn close_signed_files(
        &mut self,
        handle: DialogId,
        id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .signed_files_dialog
            .as_ref()
            .is_some_and(|d| d.handle == handle && d.id == id)
        {
            self.signed_files_dialog = None;
            w.close_dialog_by_id(handle, cx);
            self.status =
                "Signed review closed; selection and caption preserved. Prepare a fresh review."
                    .into();
            cx.notify();
        }
    }
    pub(super) fn invalidate_signed_files(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(lease) = self.signed_files_lease.as_mut() {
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
        if let Some(handle) = self
            .signed_files_dialog
            .as_ref()
            .filter(|d| !self.signed_files_ready(d, cx))
            .map(|d| d.handle)
        {
            self.signed_files_dialog = None;
            w.defer(cx, move |w, cx| w.close_dialog_by_id(handle, cx));
            self.status = "Signed file review invalidated; nothing uploaded. Review again.".into();
            cx.notify();
        }
    }
    fn send_signed_files(
        &mut self,
        handle: DialogId,
        id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || !self
                .signed_files_dialog
                .as_ref()
                .is_some_and(|d| d.handle == handle && d.id == id && self.signed_files_ready(d, cx))
            || !self.restored_draft_send_ok(cx)
        {
            return;
        }
        let target = &self.signed_files_dialog.as_ref().unwrap().pin.account;
        let Ok(route) = conclave::active_route::WorkerRoutePin::capture(
            &self.data,
            &self.credentials,
            target.id,
            conclave::active_route::RouteUse::Direct,
        ) else {
            return;
        };
        if route.account() != target {
            return;
        }
        let d = self.signed_files_dialog.take().unwrap();
        let pin = d.pin;
        let blocked = self.room_caps_busy_ids();
        let claim = match d.prepared.claim(
            &self.store,
            &mut self.data,
            &self.credentials,
            &SignedFileReview {
                caption: &pin.caption,
                receipts: &pin.receipts,
                explicit_signed_transport: true,
                blocked: &blocked,
            },
        ) {
            Ok(claim) => claim,
            Err(e) => {
                w.close_dialog_by_id(handle, cx);
                self.status = format!(
                    "Signed claim not confirmed: {e}. No transport started; paths and caption preserved. Inspect workspace before another review."
                );
                cx.notify();
                return;
            }
        };
        let account = pin.account;
        let aid = account.id;
        let message = claim.message().id;
        let worker = claim.authorize(&self.data, &self.credentials, &self.room_caps_busy_ids());
        w.close_dialog_by_id(handle, cx);
        self.picked_dot_files = None;
        self.dot_picker_request = None;
        self.restored_draft = None;
        self.dot_files_input
            .update(cx, |input, cx| input.set_value("", w, cx));
        self.composer
            .update(cx, |input, cx| input.set_value("", w, cx));
        let worker = match worker {
            Ok(worker) => worker,
            Err(completion) => {
                self.settle_signed_files(aid, message, *completion, cx);
                return;
            }
        };
        let nonce = Id::new_v4();
        let flag = route.cancellation();
        self.busy.insert(aid, flag.clone());
        self.signed_files_lease = Some(SignedLease {
            route,
            account,
            generation: pin.generation,
            message,
            nonce,
            flag: flag.clone(),
            invalidated: false,
        });
        self.status="Verifying exact Dot room; uploading reviewed files using explicitly selected BotArk signed transport…".into();
        cx.notify();
        #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
        let fixture = self.signed_files_fixture_cancel_send;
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
                v.finish_signed_files(aid, nonce, message, completion, cx)
            });
        })
        .detach();
    }
    fn settle_signed_files(
        &mut self,
        aid: Id,
        message: Id,
        completion: SignedFileCompletion,
        cx: &mut Context<Self>,
    ) {
        let result =
            self.store
                .finish_dot_signed_files(&mut self.data, &self.credentials, completion);
        self.status = match result {
            Ok(SendOutcome::Accepted { remote_id: Some(_) }) => {
                "Dot accepted the reviewed BotArk signed file message. Refresh history for replies."
                    .into()
            }
            Ok(_) => "Signed file delivery unconfirmed. Do not resend automatically.".into(),
            Err(e)
                if self
                    .data
                    .messages(aid)
                    .iter()
                    .any(|m| m.id == message && m.delivery == Delivery::Unknown) =>
            {
                self.data
                    .messages(aid)
                    .iter()
                    .find(|m| m.id == message)
                    .and_then(|m| m.dot_file_upload.as_ref())
                    .and_then(|j| j.last_failure.as_ref())
                    .map_or_else(
                        || format!("Signed file delivery Unknown: {e}. No retry or fallback."),
                        |d| d.label(),
                    )
            }
            Err(e) => {
                format!("Signed receipt not finalized: {e}. Inspect workspace; do not resend.")
            }
        };
        cx.notify();
    }
    fn finish_signed_files(
        &mut self,
        aid: Id,
        nonce: Id,
        message: Id,
        completion: SignedFileCompletion,
        cx: &mut Context<Self>,
    ) {
        if !self.signed_files_lease.as_ref().is_some_and(|lease| {
            lease.account.id == aid && lease.nonce == nonce && lease.message == message
        }) {
            return;
        }
        let lease = self.signed_files_lease.take().unwrap();
        let exact_busy = self
            .busy
            .get(&aid)
            .is_some_and(|flag| Arc::ptr_eq(flag, &lease.flag));
        let current = exact_busy
            && !lease.invalidated
            && !lease.flag.load(Ordering::Acquire)
            && lease.current(self)
            && lease
                .route
                .require_current_callback(&self.data, &self.credentials, self.busy.get(&aid))
                .is_ok();
        let challenge = if current {
            self.finish_typed_file_challenge(
                &lease.route,
                message,
                dot_file_challenge::TypedFileChallenge::Signed(&completion),
            )
        } else {
            dot_file_challenge::FileChallenge::None
        };
        if challenge != dot_file_challenge::FileChallenge::None {
            let status = if challenge.pause_pending() {
                self.signed_files_lease = Some(lease);
                "Signed-file claim was not finalized. Do not resend.".into()
            } else {
                completion.diagnostic().map_or_else(
                    || "Signed-file delivery Unknown. Do not resend.".into(),
                    |d| d.label(),
                )
            };
            self.status = challenge.status(status);
            cx.notify();
            return;
        }
        if exact_busy {
            self.busy.remove(&aid);
        }
        let completion = if current {
            completion
        } else {
            completion.invalidate_route()
        };
        self.settle_signed_files(aid, message, completion, cx);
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
    fn native_explicit_botark_signed_review_keeps_beeper_default_and_unknown() {
        std::thread::Builder::new()
            .name("signed-file-review".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(exercise)
            .unwrap()
            .join()
            .unwrap();
    }
    // GPUI's visible() means any intersection with the clip; click()
    // deliberately dispatches to the full element center. Make that actual
    // pointer position reachable instead of accepting a one-pixel edge.
    fn reveal_click_center(w: &mut Window, id: &'static str, app: &mut App) {
        w.render_frame(app);
        for _ in 0..18 {
            let target = w.find(id);
            let pane = w.find("workbench-scroll").bounds();
            let center = target.bounds().center();
            if target.visible()
                && center.y >= pane.origin.y + px(2.)
                && center.y <= pane.origin.y + pane.size.height - px(2.)
                && center.x >= pane.origin.x + px(2.)
                && center.x <= pane.origin.x + pane.size.width - px(2.)
            {
                return;
            }
            w.scroll(
                "workbench-scroll",
                ScrollDelta::Pixels(point(px(0.), pane.center().y - center.y)),
                app,
            );
            w.render_frame(app);
        }
        let target = w.find(id);
        let pane = w.find("workbench-scroll").bounds();
        panic!(
            "signed review pointer center is not reachable: {id}, target {:?}, scroll {:?}",
            target.bounds(),
            pane
        );
    }
    fn exercise() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let fixture = dir.path().join("fixture.txt");
        std::fs::write(&fixture, b"signed local fixture").unwrap();
        let store = Store::new(path.clone()).lock().unwrap();
        let mut snapshot = Snapshot::default();
        let mut account = Account::new(
            "Synthetic signed files",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        // Workspace is selected before attaching any remote route, just
        // as for a real new local Dot account.
        account.set_dot_account_id("fixture-workspace").unwrap();
        account.remote_profile = Some("fixture-profile".into());
        account.remote_room = Some("fixture-room".into());
        let id = account.id;
        snapshot.add_account(account).unwrap();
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
        let rows = format!("{} | reviewed.txt | text/plain", fixture.display());
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                v.signed_files_fixture_cancel_send = true;
                v.navigate(Selection::Account(id), w, cx);
                assert!(v.open_inspector_pane(id, DotPane::Media, w, cx));
                v.inspector = true;
                v.credentials
                    .set(id, "synthetic-no-provider".into())
                    .unwrap();
                v.workspace_root.update(cx, |input, cx| {
                    input.set_value(dir.path().display().to_string(), w, cx)
                });
                v.dot_files_input
                    .update(cx, |input, cx| input.set_value(rows.clone(), w, cx));
                v.composer.update(cx, |input, cx| {
                    input.set_value("exact signed caption", w, cx)
                });
                cx.notify();
            })
        })
        .unwrap();
        let review = |cx: &mut gpui_kit::HeadlessAppContext| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                reveal_click_center(w, "dot-files-review", app);
                assert!(!w.has_active_dialog(app) && !w.has_active_sheet(app));
                w.click("dot-files-review", app);
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, w, app| {
                let v = view.read(app);
                assert!(
                    v.dot_files
                        .as_ref()
                        .unwrap()
                        .journal
                        .botark_signed_request
                        .is_none()
                );
                w.render_frame(app);
                assert!(w.try_find("dot-files-send").is_some());
                reveal_click_center(w, "dot-files-signed-review", app);
                assert_ne!(w.find("dot-files-signed-review").disabled(), Some(true));
                assert!(!w.has_active_dialog(app) && !w.has_active_sheet(app));
                assert!(
                    view.read(app).signed_pin(id, app).is_some(),
                    "exact signed review route must remain eligible before pointer"
                );
                w.click("dot-files-signed-review", app);
                assert!(
                    view.read(app).dot_files.is_none(),
                    "actual signed review click did not consume ordinary preparation: {}",
                    view.read(app).status
                );
                assert!(view.read(app).signed_files_dialog.is_some());
            })
            .unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), baseline);
        };
        review(&mut cx);
        let old = cx.update(|app| {
            let d = view.read(app).signed_files_dialog.as_ref().unwrap();
            assert_eq!(d.prepared.receipts()[0].name, "reviewed.txt");
            (d.handle, d.id)
        });
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            w.click("signed-files-cancel", app);
            let v = view.read(app);
            assert!(v.signed_files_dialog.is_none() && v.dot_files.is_none());
            assert_eq!(v.dot_files_input.read(app).value().as_ref(), rows);
            assert_eq!(
                v.composer.read(app).value().as_ref(),
                "exact signed caption"
            );
        })
        .unwrap();
        // Render the closing frame before advancing the animation clock;
        // then require the actual modal to be absent before reopening.
        cx.update_window(window, |_, w, app| w.render_frame(app))
            .unwrap();
        cx.advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            assert!(!w.has_active_dialog(app) && !w.has_active_sheet(app));
            assert!(
                w.try_find("signed-files-dialog")
                    .is_none_or(|d| !d.visible())
            );
        })
        .unwrap();
        review(&mut cx);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| v.send_signed_files(old.0, old.1, w, cx));
            assert!(view.read(app).signed_files_dialog.is_some());
            assert_eq!(std::fs::read(&path).unwrap(), baseline);
            w.render_frame(app);
            assert_ne!(w.find("signed-files-confirm").disabled(), Some(true));
            w.click("signed-files-confirm", app);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|app| {
            let v = view.read(app);
            let messages = v.data.messages(id);
            assert_eq!(messages.len(), 1);
            let row = &messages[0];
            assert_eq!(row.delivery, Delivery::Unknown);
            assert!(row.remote_id.is_none());
            assert_eq!(row.text, "exact signed caption");
            assert_eq!(
                row.dot_file_upload.as_ref().unwrap().botark_signed_request,
                Some(row.id)
            );
            assert!(v.signed_files_lease.is_none() && !v.busy.contains_key(&id));
            let disk: Snapshot = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            assert_eq!(disk.messages(id), messages);
        });
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
impl View {
    pub(super) fn finish_signed_files_challenge_fixture(
        &mut self,
        route: conclave::active_route::WorkerRoutePin,
        expected: &Message,
        completion: SignedFileCompletion,
        replacement: Option<Arc<AtomicBool>>,
        cx: &mut Context<Self>,
    ) {
        let account = route.account().clone();
        let id = account.id;
        let nonce = Id::new_v4();
        let flag = route.cancellation();
        assert!(self.signed_files_lease.is_none());
        assert!(self.busy.insert(id, flag.clone()).is_none());
        self.signed_files_lease = Some(SignedLease {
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
        self.finish_signed_files(id, nonce, expected.id, completion, cx);
    }
}
