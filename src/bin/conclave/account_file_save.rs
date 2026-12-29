//! Explicit alternative for BotArk-style account file IDs linked to a direct
//! Dot message. Never an automatic fallback from the ordinary room-file route.
use super::*;
use conclave::{
    active_route::{RouteUse, WorkerRoutePin},
    dot::{
        AccountFileDownloadError, AccountFileDownloadPlan, AccountFileDownloadResult, Downloaded,
        RemoteAttachment,
    },
    export::PinnedOutput,
};
use gpui_kit::component::{WindowExt as _, dialog::DialogId};

#[derive(Clone, PartialEq, Eq)]
struct AccountFileScope {
    account: Account,
    generation: Id,
    route_generation: Id,
    settings_generation: Id,
    raw_path: SharedString,
    local_message: Id,
    remote: String,
    file: String,
    attachment: RemoteAttachment,
}
pub(super) struct AccountFileReview {
    handle: DialogId,
    review_id: Id,
    scope: AccountFileScope,
    plan: AccountFileDownloadPlan,
    destination: PinnedOutput,
    invalidated: bool,
}
pub(super) struct AccountFileWorker {
    review_id: Id,
    scope: AccountFileScope,
    cancel: Arc<AtomicBool>,
}
struct AccountFileTransfer {
    review_id: Id,
    scope: AccountFileScope,
    plan: AccountFileDownloadPlan,
    destination: PinnedOutput,
}
#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
pub(super) struct AccountFileTestCompletion {
    pin: WorkerRoutePin,
    transfer: AccountFileTransfer,
    result: AccountFileDownloadResult<Downloaded>,
}
impl View {
    pub(super) fn account_file_route(&self, id: Id) -> bool {
        self.selection == Selection::Account(id)
            && self.dot_pane == DotPane::Media
            && self.workbench_page == WorkbenchPage::Chat
            && self.details_visible()
            && self.workbench_section_closed
                != Some((self.selection, self.dot_pane, self.workbench_page))
            && !self.group_management
            && !self.app_settings_open
            && !self.adding
            && !self.room_creating
            && !self.vault_busy
            && self.workbench_tool.is_none()
            && self.command_palette.is_none()
            && self.saved_document.is_none()
            && self.direct_reader.is_none()
            && self.selected_export_dialog.is_none()
            && self.paused_schedule_run_dialog.is_none()
            && self.library_url_review_dialog.is_none()
            && !self.mixed_attachment_active()
            && self.data.require_direct_owner(id).is_ok()
    }
    fn account_file_scope(
        &self,
        id: Id,
        local_message: Id,
        remote: &str,
        file: &str,
        attachment: &RemoteAttachment,
        cx: &App,
    ) -> Option<AccountFileScope> {
        if !self.account_file_route(id)
            || !conclave::dot::account_file_id(file)
            || attachment.file_id.as_deref() != Some(file)
        {
            return None;
        }
        let account = self
            .data
            .active_account(id, RouteUse::Direct)
            .ok()?
            .account();
        if account.provider != Provider::Dot
            || account.remote_profile.is_none()
            || account.remote_room.is_none()
            || self
                .data
                .accounts
                .iter()
                .any(|other| conclave::room_dispatch_fence::dot_alias(account, other))
        {
            return None;
        }
        let raw_path = self.dot_download_path.read(cx).value();
        if raw_path.trim().is_empty() {
            return None;
        }
        Some(AccountFileScope {
            account: account.clone(),
            generation: self.credentials.generation(id)?,
            route_generation: self.profile_switch_route_generation,
            settings_generation: self.app_settings_scope_generation,
            raw_path,
            local_message,
            remote: remote.into(),
            file: file.into(),
            attachment: attachment.clone(),
        })
    }
    fn account_file_scope_current(&self, scope: &AccountFileScope, cx: &App) -> bool {
        self.account_file_scope(
            scope.account.id,
            scope.local_message,
            &scope.remote,
            &scope.file,
            &scope.attachment,
            cx,
        )
        .as_ref()
            == Some(scope)
            && self.data.messages(scope.account.id).iter().any(|row| {
                row.id == scope.local_message
                    && row.remote_id.as_deref() == Some(scope.remote.as_str())
                    && row
                        .dot_attachments
                        .iter()
                        .any(|attachment| attachment == &scope.attachment)
            })
    }
    fn account_file_idle(&self, id: Id) -> bool {
        self.account_file_worker.is_none()
            && !self.room_file_save_active()
            && !self.history_media_save_active()
            && self.history_part_review.is_none()
            && self.history_part_worker.is_none()
            && !self.outbound_session_busy(id, false)
            && self
                .dot_watch
                .as_ref()
                .is_none_or(|watch| watch.account() != id)
            && self.library_url_worker.is_none()
            && !self.room_caps_busy_ids().contains(&id)
    }
    pub(super) fn account_file_save_button(
        &self,
        id: Id,
        local_message: Id,
        remote: &str,
        file: &str,
        attachment: &RemoteAttachment,
        cx: &mut Context<Self>,
    ) -> Button {
        let painted = self.account_file_scope(id, local_message, remote, file, attachment, cx);
        Button::new(SharedString::from(format!("dot-account-file-{local_message}-{file}")))
            .small().outline().label("Review account-file save")
            .tooltip("Alternative for generic file IDs. Fresh exact message required; no automatic fallback.")
            .accessibility_label(format!("Review account-file save {}",attachment.name.as_deref().unwrap_or(file)))
            .disabled(painted.is_none()||self.account_file_review.is_some()||!self.account_file_idle(id))
            .on_click(cx.listener(move|v,_,w,cx|{
                if let Some(scope)=painted.as_ref(){v.open_account_file_review(scope,w,cx);}
            }))
    }
    fn open_account_file_review(
        &mut self,
        scope: &AccountFileScope,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = scope.account.id;
        if self.account_file_review.is_some()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || !self.account_file_idle(id)
            || !self.account_file_scope_current(scope, cx)
        {
            return;
        }
        let result = (|| -> conclave::Result<_> {
            let plan = AccountFileDownloadPlan::prepare(
                &self.data,
                &self.credentials,
                id,
                &scope.remote,
                &scope.file,
            )?;
            if plan.attachment() != &scope.attachment || plan.account() != &scope.account {
                return Err(Error::Conflict);
            }
            let output = PinnedOutput::prepare(std::path::Path::new(scope.raw_path.trim()))?;
            Ok((plan, output))
        })();
        let (plan, destination) = match result {
            Ok(result) => result,
            Err(e) => {
                self.status = format!("Account-file review unavailable: {e}.");
                cx.notify();
                return;
            }
        };
        let review_id = Id::new_v4();
        let weak = cx.weak_entity();
        let opening = std::rc::Rc::new(std::cell::Cell::new(None));
        let close_id = opening.clone();
        let handle=w.open_dialog(cx,move|dialog,window,app|{
            let Some(handle)=close_id.get() else{return dialog;};
            let Some(entity)=weak.upgrade() else{return dialog;};
            let v=entity.read(app);
            let Some(d)=v.account_file_review.as_ref().filter(|d|d.handle==handle&&d.review_id==review_id) else{return dialog;};
            let current=v.account_file_review_current(d,app);
            let filename=d.scope.attachment.name.as_deref().unwrap_or("Unnamed file").to_owned();
            let file=d.scope.file.clone();let message=d.scope.remote.clone();
            let account=d.scope.account.name.clone();
            let profile=d.scope.account.remote_profile.as_deref().unwrap_or("").to_owned();
            let room=d.scope.account.remote_room.as_deref().unwrap_or("").to_owned();
            let workspace=d.scope.account.dot_account_id.as_deref().unwrap_or("Credential default (not inferred)").to_owned();
            let path=d.destination.path().to_string_lossy().into_owned();
            let cancel=weak.clone();let confirm=weak.clone();let closed=weak.clone();
            dialog.title("Review account-file save").width(window.rem_size()*34.).overlay_closable(false)
                .child(v_flex().id("account-file-save-review").gap_2().test_support()
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(filename))
                    .child(div().text_xs().child(format!("Account: {account} • Workspace: {workspace}")))
                    .child(div().text_xs().child(format!("Profile: {profile} • Room: {room}")))
                    .child(div().text_xs().child(format!("Exact message: {message} • File: {file}")))
                    .child(div().text_sm().child("New output file"))
                    .child(div().id("account-file-save-path-scroll").max_h(rems(6.)).overflow_y_scroll().child(div().text_xs().whitespace_normal().child(path.clone().test_text(path))))
                    .child(div().text_sm().child("Verify the exact DM and one latest page (up to 32 messages), then use the account-file metadata route once. If this message or attachment is not in that fresh page, nothing is downloaded. Loading older local history does not expand this proof. Credential default is allowed only when both responses omit workspace scope; otherwise configure an explicit workspace. Save only; no fallback to the room-file route, automatic preview, or overwrite."))
                    .when(!current,|p|p.child(div().text_sm().child("Review changed or unavailable. Cancel and re-open; nothing saved."))))
                .footer(h_flex().gap_2().flex_wrap()
                    .child(Button::new("account-file-save-cancel").label("Cancel").on_click(move|_,w,app|{let _=cancel.update(app,|v,cx|v.close_account_file_review(handle,review_id,w,cx));}))
                    .child(Button::new("account-file-save-confirm").primary().label("Download and save new file").disabled(!current).on_click(move|_,w,app|{let _=confirm.update(app,|v,cx|v.confirm_account_file_save(handle,review_id,w,cx));})))
                .on_close(move|_,_,app|{let _=closed.update(app,|v,cx|{if v.account_file_review.as_ref().is_some_and(|d|d.handle==handle&&d.review_id==review_id){v.account_file_review=None;cx.notify();}});})
        });
        opening.set(Some(handle));
        self.account_file_review = Some(AccountFileReview {
            handle,
            review_id,
            scope: scope.clone(),
            plan,
            destination,
            invalidated: false,
        });
        cx.notify();
    }
    fn account_file_review_current(&self, d: &AccountFileReview, cx: &App) -> bool {
        !d.invalidated
            && self.account_file_idle(d.scope.account.id)
            && self.account_file_scope_current(&d.scope, cx)
            && d.plan.current(&self.data, &self.credentials)
    }
    fn close_account_file_review(
        &mut self,
        handle: DialogId,
        review_id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .account_file_review
            .as_ref()
            .is_some_and(|d| d.handle == handle && d.review_id == review_id)
        {
            self.account_file_review = None;
            w.close_dialog_by_id(handle, cx);
            cx.notify();
        }
    }
    pub(super) fn cancel_account_file_scope(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.cancel_history_part_scope(w, cx);
        if let Some((handle, review_id)) = self
            .account_file_review
            .as_ref()
            .map(|d| (d.handle, d.review_id))
        {
            self.close_account_file_review(handle, review_id, w, cx);
        }
        if let Some(worker) = self.account_file_worker.as_ref()
            && !worker.cancel.swap(true, Ordering::AcqRel)
        {
            cx.notify();
        }
    }
    pub(super) fn invalidate_account_file_path(&mut self, cx: &App) {
        let raw = self.dot_download_path.read(cx).value();
        if let Some(d) = self.account_file_review.as_mut()
            && d.scope.raw_path != raw
        {
            d.invalidated = true;
        }
        if let Some(worker) = self.account_file_worker.as_ref()
            && worker.scope.raw_path != raw
        {
            worker.cancel.store(true, Ordering::Release);
        }
    }
    pub(super) fn invalidate_account_file_scope(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.invalidate_history_part_scope(w, cx);
        if let Some((handle, review_id)) = self
            .account_file_review
            .as_ref()
            .filter(|d| {
                !self.account_file_scope_current(&d.scope, cx)
                    || !d.plan.current(&self.data, &self.credentials)
            })
            .map(|d| (d.handle, d.review_id))
        {
            self.close_account_file_review(handle, review_id, w, cx);
        }
        if let Some(worker) = self.account_file_worker.as_ref()
            && !self.account_file_scope_current(&worker.scope, cx)
            && !worker.cancel.swap(true, Ordering::AcqRel)
        {
            cx.notify();
        }
    }
    fn confirm_account_file_save(
        &mut self,
        handle: DialogId,
        review_id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(d) = self
            .account_file_review
            .as_ref()
            .filter(|d| d.handle == handle && d.review_id == review_id)
        else {
            return;
        };
        if !self.account_file_review_current(d, cx) {
            return;
        }
        let id = d.scope.account.id;
        let Ok(pin) = WorkerRoutePin::capture(&self.data, &self.credentials, id, RouteUse::Direct)
        else {
            return;
        };
        let Ok(Some(secret)) = pin.credential(&self.data, &self.credentials) else {
            return;
        };
        let d = self.account_file_review.take().unwrap();
        w.close_dialog_by_id(handle, cx);
        let transfer = AccountFileTransfer {
            scope: d.scope,
            plan: d.plan,
            destination: d.destination,
            review_id,
        };
        let flag = pin.cancellation();
        self.busy.insert(id, flag.clone());
        self.account_file_worker = Some(AccountFileWorker {
            review_id,
            scope: transfer.scope.clone(),
            cancel: flag,
        });
        self.status = "Rechecking exact recent DM attachment, then account-file metadata…".into();
        cx.notify();
        #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
        if let Some(bytes) = self.account_file_test_transport.as_ref() {
            let result = conclave::dot::account_file_downloaded_for_desktop_fixture(
                &transfer.plan,
                secret.as_str(),
                bytes.clone(),
            )
            .map_err(AccountFileDownloadError::from);
            self.account_file_test_pending = Some(AccountFileTestCompletion {
                pin,
                transfer,
                result,
            });
            return;
        }
        let task = cx.background_executor().spawn(async move {
            let result = pin
                .adapter()
                .map_err(AccountFileDownloadError::from)
                .and_then(|adapter| {
                    adapter.dot_download_account_file(
                        pin.account(),
                        Some(secret.as_str()),
                        &transfer.plan,
                        &pin.cancellation(),
                    )
                });
            (pin, transfer, result)
        });
        cx.spawn(async move |weak, cx| {
            let (pin, transfer, result) = task.await;
            let _ = weak.update(cx, |v, cx| {
                v.finish_account_file_save(pin, transfer, result, cx);
            });
        })
        .detach();
    }
    fn finish_account_file_save(
        &mut self,
        pin: WorkerRoutePin,
        transfer: AccountFileTransfer,
        result: AccountFileDownloadResult<Downloaded>,
        cx: &mut Context<Self>,
    ) {
        let AccountFileTransfer {
            scope,
            plan,
            review_id,
            destination,
        } = transfer;
        let id = scope.account.id;
        let same_worker = self.account_file_worker.as_ref().is_some_and(|worker| {
            worker.review_id == review_id
                && worker.scope == scope
                && pin.owns_lease(Some(&worker.cancel))
        });
        let owns_lease = pin.owns_lease(self.busy.get(&id));
        if !same_worker || !owns_lease {
            if owns_lease {
                self.busy.remove(&id);
            }
            if same_worker {
                self.account_file_worker = None;
            }
            if owns_lease || same_worker {
                cx.notify();
            }
            return;
        }
        let current = pin
            .require_current_callback(&self.data, &self.credentials, self.busy.get(&id))
            .is_ok()
            && self.account_file_scope_current(&scope, cx)
            && plan.current(&self.data, &self.credentials);
        // No detached worker may write; check all pins and exact receipt in
        // this one serialized UI callback before the exclusive bounded save.
        self.status = if current {
            match result {
                Ok(download)
                    if download.receipt().message_id.as_deref() == Some(scope.remote.as_str())
                        && download.receipt().file_id == scope.file
                        && download.receipt().library_node_id.is_none() =>
                {
                    match download.save_pinned(&destination) {
                        Ok(()) => format!(
                            "Saved new account file: {} bytes • SHA-256 {}",
                            download.receipt().bytes,
                            download.receipt().sha256
                        ),
                        Err(e) => {
                            format!("Account file not saved: {e}. Destination was not overwritten.")
                        }
                    }
                }
                Ok(_) => "Account-file identity changed. Nothing saved.".into(),
                Err(AccountFileDownloadError::LatestPageMiss) => {
                    let mut notice = "Account-file save stopped: the message was not verified in the latest page (up to 32 messages). No file downloaded or written. Loading older local history does not expand this proof.".to_owned();
                    if self
                        .data
                        .dot_download_target(id, &scope.remote, &scope.file)
                        .is_ok()
                    {
                        notice.push_str(" The ordinary room-file Save action remains a separate option; it has not been tried.");
                    }
                    notice
                }
                Err(AccountFileDownloadError::Other(e)) => format!(
                    "Account-file download not confirmed: {e}. Exact recent message required; no fallback."
                ),
            }
        } else {
            "Account-file download cancelled or scope changed. Nothing saved.".into()
        };
        self.busy.remove(&id);
        self.account_file_worker = None;
        cx.notify();
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::{
        component::{Theme, ThemeMode},
        test::TestWindowExt,
    };
    use std::{cell::RefCell, path::Path, rc::Rc};
    const SECRET: &str = "synthetic-account-file-native-only";
    const DATA: &[u8] = b"exact account-file bytes";
    #[::core::prelude::v1::test]
    fn native_account_file_explicit_alternative_review_and_stale_save() {
        std::thread::Builder::new()
            .name("account-file-review".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(exercise)
            .unwrap()
            .join()
            .unwrap();
    }
    fn exercise() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut state = Snapshot::default();
        let mut account = Account::new(
            "Synthetic account file",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.set_dot_account_id("fixture-workspace").unwrap();
        account.remote_profile = Some("fixture-profile".into());
        account.remote_room = Some("fixture-room".into());
        let id = account.id;
        state.add_account(account.clone()).unwrap();
        let mut message = Message::new(
            Role::Assistant,
            "Synthetic attachment".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        message.remote_id = Some("fixture-message".into());
        message.dot_attachments = vec![
            RemoteAttachment {
                attachment_id: Some("part-generic".into()),
                file_id: Some("file_fixture".into()),
                name: Some("report.txt".into()),
                mime_type: Some("text/plain".into()),
            },
            RemoteAttachment {
                attachment_id: Some("part-room".into()),
                file_id: Some("CalpicoFile_room".into()),
                name: Some("room.txt".into()),
                mime_type: Some("text/plain".into()),
            },
        ];
        let local = message.id;
        state.append(id, message).unwrap();
        store.save(&state).unwrap();
        let baseline = std::fs::read(store.path()).unwrap();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
        let mut cx = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(gpui_kit::init);
        cx.update(|cx| Theme::change(ThemeMode::Light, None, cx));
        let opening = cx.update(move |cx| {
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
                cx,
                move |w, cx| {
                    let v = cx.new(move |cx| View::new(store, state, w, cx));
                    *capture.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        cx.run_until_parked();
        let window = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        let button = SharedString::from(format!("dot-account-file-{local}-file_fixture"));
        let path = dir.path().join("report.txt");
        let other = dir.path().join("other.txt");
        let set_path = |cx: &mut gpui_kit::HeadlessAppContext, path: &Path| {
            cx.update_window(window, |_, w, app| {
                view.update(app, |v, cx| {
                    v.dot_download_path.update(cx, |input, cx| {
                        input.set_value(path.to_str().unwrap().to_owned(), w, cx)
                    })
                });
            })
            .unwrap();
            cx.run_until_parked();
        };
        // Navigate before installing the synthetic credential, so no observer
        // could start. Every confirmation has hard-disabled provider transport.
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                v.account_file_test_transport = Some(DATA.to_vec());
                v.navigate(Selection::Account(id), w, cx);
                assert!(v.open_inspector_pane(id, DotPane::Media, w, cx));
                v.inspector = true;
                v.credentials.set(id, SECRET.into()).unwrap();
                cx.notify();
            });
        })
        .unwrap();
        set_path(&mut cx, &path);
        let open_review = |cx: &mut gpui_kit::HeadlessAppContext| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                crate::reveal_inspector_section(w, button.clone(), app);
                assert!(w.find(button.clone()).visible());
                assert_ne!(w.find(button.clone()).disabled(), Some(true));
                assert!(w.try_find("dot-download-0").is_some());
                assert!(w.try_find("dot-download-1").is_some());
                assert!(
                    w.try_find(SharedString::from(format!(
                        "dot-account-file-{local}-CalpicoFile_room"
                    )))
                    .is_none()
                );
                w.click(button.clone(), app);
                let v = view.read(app);
                let d = v.account_file_review.as_ref().unwrap();
                assert_eq!(d.scope.account, account);
                assert_eq!(d.scope.remote, "fixture-message");
                assert_eq!(d.scope.file, "file_fixture");
                assert_eq!(d.destination.path(), &path);
                assert!(v.busy.is_empty());
            })
            .unwrap();
            cx.run_until_parked();
        };
        open_review(&mut cx);
        // Deliberate stale callback after dismissal may never start a worker.
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            let d = view.read(app).account_file_review.as_ref().unwrap();
            let (handle, id) = (d.handle, d.review_id);
            w.click("account-file-save-cancel", app);
            view.update(app, |v, cx| v.confirm_account_file_save(handle, id, w, cx));
            assert!(view.read(app).account_file_test_pending.is_none());
        })
        .unwrap();
        cx.advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        assert!(!path.exists());
        open_review(&mut cx);
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            w.click("account-file-save-confirm", app);
            assert!(view.read(app).account_file_test_pending.is_some());
        })
        .unwrap();
        cx.advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        set_path(&mut cx, &other);
        set_path(&mut cx, &path);
        cx.update_window(window, |_, _, app| {
            view.update(app, |v, cx| {
                let pending = v.account_file_test_pending.take().unwrap();
                assert!(
                    v.account_file_worker
                        .as_ref()
                        .unwrap()
                        .cancel
                        .load(Ordering::Acquire)
                );
                v.finish_account_file_save(pending.pin, pending.transfer, pending.result, cx);
                assert!(v.busy.is_empty() && v.account_file_worker.is_none());
                assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
            });
        })
        .unwrap();
        assert!(!path.exists() && !other.exists());
        // A typed latest-page miss on the current exact review reaches the
        // real UI callback; no automatic alternate route or local write.
        open_review(&mut cx);
        cx.update_window(window, |_,w,app|{
            w.render_frame(app);
            w.click("account-file-save-confirm",app);
            view.update(app,|v,cx|{
                let pending=v.account_file_test_pending.take().unwrap();
                v.finish_account_file_save(pending.pin,pending.transfer,Err(AccountFileDownloadError::LatestPageMiss),cx);
                assert!(v.status.contains("message was not verified in the latest page"));
                assert!(v.status.contains("No file downloaded or written"));
                assert!(v.status.contains("Loading older local history does not expand this proof"));
                assert!(v.status.contains("ordinary room-file Save action remains a separate option; it has not been tried"));
                assert!(v.busy.is_empty()&&v.account_file_worker.is_none());
                assert_eq!(std::fs::read(v.store.path()).unwrap(),baseline);
            });
        }).unwrap();
        cx.advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        assert!(!path.exists() && !other.exists());
        open_review(&mut cx);
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            w.click("account-file-save-confirm", app);
            view.update(app, |v, cx| {
                let pending = v.account_file_test_pending.take().unwrap();
                v.finish_account_file_save(pending.pin, pending.transfer, pending.result, cx);
                assert!(v.busy.is_empty() && v.account_file_worker.is_none());
                assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
            });
        })
        .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), DATA);
    }
}
