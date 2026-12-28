//! Explicit room-file / canonical Library-file preview. No output path,
//! account-file alternate, URL-only branch, or automatic fetch.
use super::*;
use conclave::{
    active_route::{RouteUse, WorkerRoutePin},
    dot::{DownloadTarget, LibraryNode, RemoteAttachment},
    download_preview::SavedPreview,
};
use gpui_kit::component::{WindowExt as _, dialog::DialogId};

#[derive(Clone, PartialEq, Eq)]
enum Source {
    Room {
        local: Id,
        remote: String,
        file: String,
        attachment: RemoteAttachment,
        revision: [u8; 32],
    },
    Library {
        observation: Id,
        node: LibraryNode,
    },
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct PreviewPin {
    account: Account,
    generation: Id,
    route_generation: Id,
    settings_generation: Id,
    source: Source,
}
impl PreviewPin {
    pub(super) fn title(&self) -> &str {
        match &self.source {
            Source::Room {
                attachment, file, ..
            } => attachment.name.as_deref().unwrap_or(file),
            Source::Library { node, .. } => &node.title,
        }
    }
    fn detail(&self) -> String {
        match &self.source {
            Source::Room { remote, file, .. } => {
                format!("Exact room message: {remote} · File: {file}")
            }
            Source::Library { node, .. } => format!(
                "Exact Library node: {} · File: {}",
                node.id,
                node.file_id.as_deref().unwrap_or("")
            ),
        }
    }
}
pub(super) struct RemotePreviewReview {
    handle: DialogId,
    id: Id,
    pin: PreviewPin,
}
pub(super) struct RemotePreviewWorker {
    id: Id,
    pin: PreviewPin,
    cancel: Arc<AtomicBool>,
}
#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
pub(super) struct RemotePreviewTestCompletion {
    worker: WorkerRoutePin,
    id: Id,
    pin: PreviewPin,
    result: conclave::Result<Option<SavedPreview>>,
}

impl View {
    fn remote_preview_route(&self, id: Id, pane: DotPane) -> bool {
        self.selection == Selection::Account(id)
            && self.dot_pane == pane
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
            && self.direct_reader.is_none()
            && self.account_file_review.is_none()
            && self.library_url_review_dialog.is_none()
            && self.selected_export_dialog.is_none()
            && self.data.require_direct_owner(id).is_ok()
    }
    fn remote_preview_account(&self, id: Id, pane: DotPane) -> Option<(&Account, Id)> {
        if !self.remote_preview_route(id, pane) {
            return None;
        }
        let a = self
            .data
            .active_account(id, RouteUse::Direct)
            .ok()?
            .account();
        if a.provider != Provider::Dot
            || a.remote_profile.is_none()
            || a.remote_room.is_none()
            || self
                .data
                .accounts
                .iter()
                .any(|other| conclave::room_dispatch_fence::dot_alias(a, other))
        {
            return None;
        }
        Some((a, self.credentials.generation(id)?))
    }
    fn remote_room_preview_pin(
        &self,
        id: Id,
        local: Id,
        remote: &str,
        file: &str,
        attachment: &RemoteAttachment,
    ) -> Option<PreviewPin> {
        let (a, generation) = self.remote_preview_account(id, DotPane::Media)?;
        self.data.dot_download_target(id, remote, file).ok()?;
        let mut rows = self
            .data
            .messages(id)
            .iter()
            .filter(|r| r.id == local && r.remote_id.as_deref() == Some(remote));
        let row = rows.next()?;
        if rows.next().is_some()
            || row.delivery != Delivery::Accepted
            || !matches!(row.role, Role::User | Role::Assistant)
            || attachment.file_id.as_deref() != Some(file)
            || !row.dot_attachments.contains(attachment)
            || row
                .dot_attachments
                .iter()
                .filter(|att| att.file_id.as_deref() == Some(file))
                .count()
                != 1
            || attachment.attachment_id.as_ref().is_some_and(|part| {
                row.dot_attachments
                    .iter()
                    .filter(|att| att.attachment_id.as_ref() == Some(part))
                    .count()
                    != 1
            })
        {
            return None;
        }
        Some(PreviewPin {
            account: a.clone(),
            generation,
            route_generation: self.profile_switch_route_generation,
            settings_generation: self.app_settings_scope_generation,
            source: Source::Room {
                local,
                remote: remote.into(),
                file: file.into(),
                attachment: attachment.clone(),
                revision: super::direct_copy::revision(row)?,
            },
        })
    }
    fn remote_library_preview_pin(&self, id: Id, node: &LibraryNode) -> Option<PreviewPin> {
        let (a, generation) = self.remote_preview_account(id, DotPane::Library)?;
        let roster = self.dot_library_observed.as_ref()?;
        let secret = self.credentials.get(id)?;
        if !roster.matches_credential(a, &secret)
            || roster.items.iter().filter(|n| n.id == node.id).count() != 1
            || !roster.items.contains(node)
        {
            return None;
        }
        roster
            .download_target(a, &node.id, node.file_id.as_deref()?)
            .ok()?;
        Some(PreviewPin {
            account: a.clone(),
            generation,
            route_generation: self.profile_switch_route_generation,
            settings_generation: self.app_settings_scope_generation,
            source: Source::Library {
                observation: roster.observation_id(),
                node: node.clone(),
            },
        })
    }
    pub(super) fn remote_preview_current(&self, pin: &PreviewPin) -> bool {
        let fresh = match &pin.source {
            Source::Room {
                local,
                remote,
                file,
                attachment,
                ..
            } => self.remote_room_preview_pin(pin.account.id, *local, remote, file, attachment),
            Source::Library { node, .. } => self.remote_library_preview_pin(pin.account.id, node),
        };
        fresh.as_ref() == Some(pin)
    }
    fn remote_preview_target(&self, pin: &PreviewPin) -> conclave::Result<DownloadTarget> {
        if !self.remote_preview_current(pin) {
            return Err(Error::Conflict);
        }
        match &pin.source {
            Source::Room { remote, file, .. } => {
                self.data.dot_download_target(pin.account.id, remote, file)
            }
            Source::Library { node, .. } => self
                .dot_library_observed
                .as_ref()
                .ok_or(Error::Conflict)?
                .download_target(
                    &pin.account,
                    &node.id,
                    node.file_id.as_deref().ok_or(Error::Conflict)?,
                ),
        }
    }
    fn remote_preview_idle(&self, id: Id) -> bool {
        self.remote_preview_worker.is_none()
            && self.saved_document.is_none()
            && !self.outbound_session_busy(id, false)
            && self.account_file_worker.is_none()
            && self.library_url_worker.is_none()
            && conclave::room_dispatch_fence::require_direct_write_idle(&self.data, id).is_ok()
    }
    pub(super) fn room_file_preview_button(
        &self,
        id: Id,
        local: Id,
        remote: &str,
        file: &str,
        attachment: &RemoteAttachment,
        cx: &mut Context<Self>,
    ) -> Button {
        self.remote_preview_button(
            self.remote_room_preview_pin(id, local, remote, file, attachment),
            format!("room-file-preview-{local}-{file}"),
            id,
            attachment.name.as_deref().unwrap_or(file),
            cx,
        )
    }
    pub(super) fn library_file_preview_button(
        &self,
        id: Id,
        node: &LibraryNode,
        cx: &mut Context<Self>,
    ) -> Button {
        self.remote_preview_button(
            self.remote_library_preview_pin(id, node),
            format!("library-file-preview-{}", node.id),
            id,
            &node.title,
            cx,
        )
    }
    fn remote_preview_button(
        &self,
        pin: Option<PreviewPin>,
        button: String,
        id: Id,
        title: &str,
        cx: &mut Context<Self>,
    ) -> Button {
        Button::new(SharedString::from(button))
            .small()
            .outline()
            .label("Review preview")
            .accessibility_label(format!("Review preview {title}"))
            .tooltip("Fetch exact selected file for in-memory preview only; no file written")
            .disabled(
                pin.is_none()
                    || self.remote_preview_review.is_some()
                    || !self.remote_preview_idle(id),
            )
            .on_click(cx.listener(move |v, _, w, cx| {
                if let Some(pin) = pin.as_ref() {
                    v.open_remote_preview_review(pin, w, cx)
                }
            }))
    }
    fn remote_preview_review_current(&self, d: &RemotePreviewReview) -> bool {
        self.remote_preview_current(&d.pin) && self.remote_preview_idle(d.pin.account.id)
    }
    fn open_remote_preview_review(
        &mut self,
        pin: &PreviewPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.remote_preview_review.is_some()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || !self.remote_preview_current(pin)
            || !self.remote_preview_idle(pin.account.id)
        {
            return;
        }
        let id = Id::new_v4();
        let weak = cx.weak_entity();
        let opening = std::rc::Rc::new(std::cell::Cell::new(None));
        let opened = opening.clone();
        let handle=w.open_dialog(cx,move|dialog,window,app|{
            let Some(handle)=opened.get() else{return dialog;};let Some(entity)=weak.upgrade() else{return dialog;};let v=entity.read(app);
            let Some(d)=v.remote_preview_review.as_ref().filter(|d|d.handle==handle&&d.id==id) else{return dialog;};
            let ready=v.remote_preview_review_current(d);let title=d.pin.title().to_owned();let detail=d.pin.detail();let name=d.pin.account.name.clone();let workspace=d.pin.account.dot_account_id.as_deref().unwrap_or("Credential default").to_owned();let cancel=weak.clone();let confirm=weak.clone();let closed=weak.clone();
            dialog.title("Review in-memory file preview").width(window.rem_size()*34.).overlay_closable(false)
                .child(v_flex().id("remote-preview-review").gap_2().test_support()
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(div().text_xs().child(format!("Account: {name} · Workspace: {workspace}")))
                    .child(div().text_xs().child(detail))
                    .child(div().text_sm().child("Fetch the exact selected file once using its existing verified route. No output file, alternate lookup, automatic retry, HTML execution or external resources. Only supported bounded text, image and PDF can be displayed."))
                    .when(!ready,|p|p.child(div().text_sm().child("Source changed; cancel and review the current row."))))
                .footer(h_flex().gap_2().flex_wrap()
                    .child(Button::new("remote-preview-cancel").label("Cancel").on_click(move|_,w,app|{let _=cancel.update(app,|v,cx|v.close_remote_preview_review(handle,id,w,cx));}))
                    .child(Button::new("remote-preview-confirm").primary().label("Fetch preview only").disabled(!ready).on_click(move|_,w,app|{let _=confirm.update(app,|v,cx|v.confirm_remote_preview(handle,id,w,cx));})))
                .on_close(move|_,_,app|{let _=closed.update(app,|v,cx|{if v.remote_preview_review.as_ref().is_some_and(|d|d.handle==handle&&d.id==id){v.remote_preview_review=None;cx.notify();}});})
        });
        opening.set(Some(handle));
        self.remote_preview_review = Some(RemotePreviewReview {
            handle,
            id,
            pin: pin.clone(),
        });
        cx.notify();
    }
    fn close_remote_preview_review(
        &mut self,
        handle: DialogId,
        id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .remote_preview_review
            .as_ref()
            .is_some_and(|d| d.handle == handle && d.id == id)
        {
            self.remote_preview_review = None;
            w.close_dialog_by_id(handle, cx);
            cx.notify();
        }
    }
    pub(super) fn drop_transient_preview(&mut self, snapshot_id: Id) {
        if self
            .dot_saved_preview
            .as_ref()
            .is_some_and(|saved| saved.snapshot_id == snapshot_id && saved.transient.is_some())
        {
            self.dot_saved_preview = None;
        }
    }
    pub(super) fn cancel_remote_preview_scope(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some((h, id)) = self
            .remote_preview_review
            .as_ref()
            .map(|d| (d.handle, d.id))
        {
            self.close_remote_preview_review(h, id, w, cx);
        }
        if let Some(worker) = self.remote_preview_worker.as_ref() {
            worker.cancel.store(true, Ordering::Release);
        }
        if self
            .dot_saved_preview
            .as_ref()
            .is_some_and(|saved| saved.transient.is_some())
        {
            self.dot_saved_preview = None;
        }
    }
    pub(super) fn invalidate_remote_preview_scope(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((h, id)) = self
            .remote_preview_review
            .as_ref()
            .filter(|d| !self.remote_preview_current(&d.pin))
            .map(|d| (d.handle, d.id))
        {
            self.close_remote_preview_review(h, id, w, cx);
        }
        if let Some(worker) = self.remote_preview_worker.as_ref()
            && !self.remote_preview_current(&worker.pin)
        {
            worker.cancel.store(true, Ordering::Release);
        }
        if self
            .dot_saved_preview
            .as_ref()
            .and_then(|saved| saved.transient.as_ref())
            .is_some_and(|pin| !self.remote_preview_current(pin))
        {
            self.dot_saved_preview = None;
        }
    }
    fn confirm_remote_preview(
        &mut self,
        handle: DialogId,
        id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(d) = self
            .remote_preview_review
            .as_ref()
            .filter(|d| d.handle == handle && d.id == id)
        else {
            return;
        };
        if !self.remote_preview_review_current(d) {
            return;
        }
        let pin = d.pin.clone();
        let aid = pin.account.id;
        let Ok(target) = self.remote_preview_target(&pin) else {
            return;
        };
        let Ok(scope) = target.capture_media_scope(&self.data, &self.credentials) else {
            return;
        };
        let Ok(worker) =
            WorkerRoutePin::capture(&self.data, &self.credentials, aid, RouteUse::Direct)
        else {
            return;
        };
        let Ok(Some(secret)) = worker.credential(&self.data, &self.credentials) else {
            return;
        };
        self.remote_preview_review = None;
        w.close_dialog_by_id(handle, cx);
        let cancel = worker.cancellation();
        self.busy.insert(aid, cancel.clone());
        self.remote_preview_worker = Some(RemotePreviewWorker {
            id,
            pin: pin.clone(),
            cancel,
        });
        self.dot_saved_preview = None;
        self.status = "Fetching exact file for in-memory preview only…".into();
        cx.notify();
        #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
        if let Some((mime, bytes)) = self.remote_preview_test_transport.as_ref() {
            let result = conclave::dot::transient_preview_for_desktop_fixture(
                &target,
                &secret,
                scope,
                mime,
                bytes.clone(),
            );
            self.remote_preview_test_pending = Some(RemotePreviewTestCompletion {
                worker,
                id,
                pin,
                result,
            });
            return;
        }
        let task = cx.background_executor().spawn(async move {
            let result = worker.adapter().and_then(|adapter| {
                adapter.dot_preview(
                    worker.account(),
                    Some(secret.as_str()),
                    &target,
                    scope,
                    &worker.cancellation(),
                )
            });
            (worker, id, pin, result)
        });
        cx.spawn(async move |weak, cx| {
            let (worker, id, pin, result) = task.await;
            let _ = weak.update(cx, |v, cx| {
                v.finish_remote_preview(worker, id, pin, result, cx)
            });
        })
        .detach();
    }
    fn finish_remote_preview(
        &mut self,
        worker: WorkerRoutePin,
        id: Id,
        pin: PreviewPin,
        result: conclave::Result<Option<SavedPreview>>,
        cx: &mut Context<Self>,
    ) {
        let aid = pin.account.id;
        let same = self.remote_preview_worker.as_ref().is_some_and(|pending| {
            pending.id == id && pending.pin == pin && worker.owns_lease(Some(&pending.cancel))
        });
        let owns = worker.owns_lease(self.busy.get(&aid));
        if !same || !owns {
            if owns {
                self.busy.remove(&aid);
            }
            if same {
                self.remote_preview_worker = None;
            }
            cx.notify();
            return;
        }
        let current = worker
            .require_current_callback(&self.data, &self.credentials, self.busy.get(&aid))
            .is_ok()
            && self.remote_preview_current(&pin);
        self.busy.remove(&aid);
        self.remote_preview_worker = None;
        if !current {
            self.status = "Preview cancelled or source changed. No file saved or displayed.".into();
            cx.notify();
            return;
        }
        self.status = match result {
            Ok(Some(snapshot)) if snapshot.path().is_none() => {
                let mut saved = DotSavedPreview::new(pin.account.clone(), snapshot);
                saved.transient = Some(pin);
                self.dot_saved_preview = Some(saved);
                "Exact in-memory preview ready. No output file written.".into()
            }
            Ok(_) => "No supported safe preview for this file. Nothing saved.".into(),
            Err(e) => format!("Preview unavailable: {e}. No fallback or file saved."),
        };
        cx.notify();
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    use std::{cell::RefCell, rc::Rc};
    const TOKEN: &str = "synthetic-preview-native-only";
    #[::core::prelude::v1::test]
    fn native_remote_preview_exact_room_library_no_file() {
        std::thread::Builder::new()
            .name("remote-preview-fixture".into())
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
        let mut data = Snapshot::default();
        let mut account = Account::new(
            "Synthetic preview",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.remote_profile = Some("fixture-profile".into());
        account.remote_room = Some("fixture-room".into());
        let id = account.id;
        data.add_account(account.clone()).unwrap();
        let b = Account::new(
            "Other local",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let bid = b.id;
        data.add_account(b).unwrap();
        let mut row = Message::new(
            Role::Assistant,
            "Synthetic attachment".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        row.remote_id = Some("fixture-message".into());
        let attachment = RemoteAttachment {
            attachment_id: Some("fixture-part".into()),
            file_id: Some("CalpicoFile_fixture".into()),
            name: Some("report.md".into()),
            mime_type: Some("text/markdown".into()),
        };
        row.dot_attachments.push(attachment.clone());
        let local = row.id;
        data.append(id, row).unwrap();
        store.save(&data).unwrap();
        let baseline = std::fs::read(store.path()).unwrap();
        let slots = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slots.clone();
        let mut app = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        app.update(gpui_kit::init);
        let opening = app.update(move |cx| {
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
                    let v = cx.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        app.run_until_parked();
        let window = app.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = slots.borrow_mut().take().unwrap();
        let room_button =
            SharedString::from(format!("room-file-preview-{local}-CalpicoFile_fixture"));
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                // Hard fake transport before installing any synthetic credential.
                v.remote_preview_test_transport = Some((
                    "text/markdown".into(),
                    b"# Exact in-memory report\nNever execute [link](https://invalid.invalid)"
                        .to_vec(),
                ));
                v.navigate(Selection::Account(id), w, cx);
                assert!(v.open_inspector_pane(id, DotPane::Media, w, cx));
                v.inspector = true;
                v.credentials.set(id, TOKEN.into()).unwrap();
                cx.notify();
            });
        })
        .unwrap();
        app.run_until_parked();
        let open_room = |app: &mut gpui_kit::HeadlessAppContext| {
            app.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                crate::reveal_inspector_section(w, room_button.clone(), cx);
                assert_ne!(w.find(room_button.clone()).disabled(), Some(true));
                w.click(room_button.clone(), cx);
                assert!(view.read(cx).remote_preview_review.is_some());
                assert!(view.read(cx).remote_preview_test_pending.is_none());
                assert!(view.read(cx).dot_download_path.read(cx).value().is_empty());
            })
            .unwrap();
            app.run_until_parked();
        };
        open_room(&mut app);
        let old = app
            .update_window(window, |_, w, cx| {
                w.render_frame(cx);
                let d = view.read(cx).remote_preview_review.as_ref().unwrap();
                let old = (d.handle, d.id);
                w.click("remote-preview-cancel", cx);
                view.update(cx, |v, cx| v.confirm_remote_preview(old.0, old.1, w, cx));
                assert!(view.read(cx).remote_preview_test_pending.is_none());
                old
            })
            .unwrap();
        app.advance_clock(std::time::Duration::from_secs(1));
        app.run_until_parked();
        open_room(&mut app);
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.confirm_remote_preview(old.0, old.1, w, cx);
                assert!(v.remote_preview_test_pending.is_none());
                assert!(v.remote_preview_review.is_some());
            });
            w.render_frame(cx);
            w.click("remote-preview-confirm", cx);
            assert!(view.read(cx).remote_preview_test_pending.is_some());
        })
        .unwrap();
        app.advance_clock(std::time::Duration::from_secs(1));
        app.run_until_parked();
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                // Route ABA must cancel the original worker without changing Store.
                let pending = v.remote_preview_test_pending.take().unwrap();
                v.navigate(Selection::Account(bid), w, cx);
                v.navigate(Selection::Account(id), w, cx);
                assert!(v.open_inspector_pane(id, DotPane::Media, w, cx));
                v.inspector = true;
                assert!(pending.worker.cancellation().load(Ordering::Acquire));
                v.finish_remote_preview(
                    pending.worker,
                    pending.id,
                    pending.pin,
                    pending.result,
                    cx,
                );
                assert!(v.dot_saved_preview.is_none());
                assert!(v.busy.is_empty());
            });
        })
        .unwrap();
        app.run_until_parked();
        open_room(&mut app);
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.click("remote-preview-confirm", cx);
            view.update(cx, |v, cx| {
                let p = v.remote_preview_test_pending.take().unwrap();
                v.finish_remote_preview(p.worker, p.id, p.pin, p.result, cx);
                assert!(
                    v.dot_saved_preview
                        .as_ref()
                        .is_some_and(|s| s.transient.is_some() && s.snapshot.path().is_none())
                );
            });
        })
        .unwrap();
        app.advance_clock(std::time::Duration::from_secs(1));
        app.run_until_parked();
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            crate::reveal_inspector_section(w, "dot-saved-document-open", cx);
            w.click("dot-saved-document-open", cx);
            w.render_frame(cx);
            assert!(w.find("dot-saved-document-rendered-body").visible());
            assert!(view.read(cx).saved_document.is_some());
            w.click("dot-saved-document-close", cx);
            assert!(view.read(cx).dot_saved_preview.is_none());
        })
        .unwrap();
        app.advance_clock(std::time::Duration::from_secs(1));
        app.run_until_parked();
        // Canonical Library node/file-ID path, same fake bytes, no URL-only branch.
        let roster_wire = serde_json::json!({"items":[{"node_id":"lib-canonical","file_id":"file-canonical","title":"Library report","node_type":"file"}]});
        let library_button = SharedString::from("library-file-preview-lib-canonical");
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                assert!(v.open_inspector_pane(id, DotPane::Library, w, cx));
                v.inspector = true;
                v.dot_library_observed = Some(
                    conclave::dot::delete_library_roster_for_desktop_fixture(
                        &account,
                        TOKEN,
                        &roster_wire,
                    )
                    .unwrap(),
                );
                v.remote_preview_test_transport = Some((
                    "text/plain".into(),
                    b"Exact canonical Library text".to_vec(),
                ));
                cx.notify();
            });
        })
        .unwrap();
        app.run_until_parked();
        let open_library = |app: &mut gpui_kit::HeadlessAppContext| {
            app.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                crate::reveal_inspector_section(w, library_button.clone(), cx);
                assert_ne!(w.find(library_button.clone()).disabled(), Some(true));
                w.click(library_button.clone(), cx);
                assert!(view.read(cx).remote_preview_review.is_some());
            })
            .unwrap();
            app.run_until_parked();
        };
        open_library(&mut app);
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                let d = v.remote_preview_review.as_ref().unwrap();
                let (old, id) = (d.handle, d.id);
                v.dot_library_observed = Some(
                    conclave::dot::delete_library_roster_for_desktop_fixture(
                        &account,
                        TOKEN,
                        &roster_wire,
                    )
                    .unwrap(),
                );
                v.confirm_remote_preview(old, id, w, cx);
                assert!(v.remote_preview_test_pending.is_none());
                cx.notify();
            });
            w.render_frame(cx);
        })
        .unwrap();
        app.advance_clock(std::time::Duration::from_secs(1));
        app.run_until_parked();
        open_library(&mut app);
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.click("remote-preview-confirm", cx);
            view.update(cx, |v, cx| {
                let p = v.remote_preview_test_pending.take().unwrap();
                v.finish_remote_preview(p.worker, p.id, p.pin, p.result, cx);
                assert!(
                    v.dot_saved_preview
                        .as_ref()
                        .is_some_and(|s| s.snapshot.path().is_none())
                );
            });
        })
        .unwrap();
        app.advance_clock(std::time::Duration::from_secs(1));
        app.run_until_parked();
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            crate::reveal_inspector_section(w, "dot-saved-text-open", cx);
            w.click("dot-saved-text-open", cx);
            w.render_frame(cx);
            assert!(w.find("dot-saved-literal-body").visible());
            view.update(cx, |v, cx| {
                v.credentials
                    .set(id, "changed-preview-fixture".into())
                    .unwrap();
                cx.notify();
            });
            w.render_frame(cx);
            let v = view.read(cx);
            assert!(v.dot_saved_preview.is_none() && v.saved_document.is_none());
            assert!(v.busy.is_empty());
            assert!(v.dot_download_path.read(cx).value().is_empty());
            assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
            assert!(!dir.path().join("report.md").exists());
        })
        .unwrap();
    }
}
