//! Explicit ordinary room-file Save. The source is the existing observed
//! opaque file ID, not a fresh-history URL or account Library capability.
use super::*;
use conclave::{dot::Downloaded, export::PinnedOutput};

#[derive(Clone, PartialEq, Eq)]
struct Scope {
    // Room-only source witness shared with Preview; Save does not use its
    // Accepted-only predicate or fetch-only plan.
    pin: PreviewPin,
    lifecycle: Option<Id>,
}
pub(crate) struct RoomFileSavePicker {
    token: Id,
    scope: Scope,
}
pub(crate) struct RoomFileSaveReview {
    handle: DialogId,
    id: Id,
    focus: FocusHandle,
    scope: Scope,
    destination: PinnedOutput,
}
pub(crate) struct RoomFileSaveWorker {
    id: Id,
    scope: Scope,
    cancel: Arc<AtomicBool>,
}
struct Transfer {
    id: Id,
    scope: Scope,
    destination: PinnedOutput,
    #[cfg(target_os = "linux")]
    media_scope: Option<SavedMediaScope>,
}
#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
pub(crate) struct RoomFileSaveTestCompletion {
    worker: WorkerRoutePin,
    transfer: Transfer,
    result: conclave::Result<Downloaded>,
}

impl View {
    pub(crate) fn room_file_save_active(&self) -> bool {
        self.room_file_save_picker.is_some()
            || self.room_file_save_review.is_some()
            || self.room_file_save_worker.is_some()
    }

    fn room_file_save_scope(
        &self,
        id: Id,
        local: Id,
        remote: &str,
        file: &str,
        attachment: &RemoteAttachment,
    ) -> Option<Scope> {
        self.room_file_save_paint_scope(id, local, remote, file, attachment, None)
    }
    fn room_file_save_paint_scope(
        &self,
        id: Id,
        local: Id,
        remote: &str,
        file: &str,
        attachment: &RemoteAttachment,
        paint: Option<&MediaPaintRows<'_>>,
    ) -> Option<Scope> {
        if !self.remote_preview_route(id, DotPane::Media)
            || self.saved_document.is_some()
            || self.mixed_attachment_active()
        {
            return None;
        }
        // Ordinary room Save historically admits a current Direct account
        // even if another idle local account has the same remote identity.
        // active_account rejects grouped/archived aliases; idle fences below
        // check active work across all Direct aliases. Preview stays stricter.
        let account = self
            .data
            .active_account(id, RouteUse::Direct)
            .ok()?
            .account();
        if account.provider != Provider::Dot
            || account.remote_profile.is_none()
            || account.remote_room.is_none()
        {
            return None;
        }
        let generation = self.credentials.generation(id)?;
        Some(Scope {
            pin: PreviewPin {
                account: account.clone(),
                generation,
                route_generation: self.profile_switch_route_generation,
                settings_generation: self.app_settings_scope_generation,
                source: self
                    .remote_room_file_source(id, local, remote, file, attachment, false, paint)?,
            },
            lifecycle: self.data.account_lifecycle_revision(id).ok()?,
        })
    }

    fn room_file_save_current(&self, scope: &Scope) -> bool {
        match &scope.pin.source {
            Source::Room {
                local,
                remote,
                file,
                attachment,
                ..
            } => {
                self.room_file_save_scope(scope.pin.account.id, *local, remote, file, attachment)
                    .as_ref()
                    == Some(scope)
            }
            _ => false,
        }
    }

    fn room_file_save_target(&self, scope: &Scope) -> conclave::Result<DownloadTarget> {
        if !self.room_file_save_current(scope) {
            return Err(Error::Conflict);
        }
        let Source::Room { remote, file, .. } = &scope.pin.source else {
            return Err(Error::Conflict);
        };
        self.data
            .dot_download_target(scope.pin.account.id, remote, file)
    }

    fn room_file_save_idle(&self, id: Id) -> bool {
        self.room_file_save_worker.is_none()
            && self.account_file_worker.is_none()
            && self.account_file_picker.is_none()
            && self.account_file_review.is_none()
            && self.history_part_worker.is_none()
            && self.history_part_review.is_none()
            && self.history_save_picker.is_none()
            && self.remote_preview_review.is_none()
            && self.remote_preview_worker.is_none()
            && self.library_url_review_dialog.is_none()
            && self.library_url_worker.is_none()
            && self.library_url_picker.is_none()
            && self.dot_picker_request.is_none()
            && self.dot_watch.as_ref().is_none_or(|w| w.account() != id)
            && !self.outbound_session_busy(id, false)
            && !self.room_caps_busy_ids().contains(&id)
            && conclave::room_dispatch_fence::require_direct_write_idle(&self.data, id).is_ok()
    }

    pub(crate) fn room_file_save_button(
        &self,
        n: usize,
        id: Id,
        row: conclave::dot_media_rows::KnownRow<'_>,
        paint: Option<&MediaPaintRows<'_>>,
        cx: &mut Context<Self>,
    ) -> Button {
        let (remote, file, attachment, local) = row;
        let scope = self.room_file_save_paint_scope(id, local, remote, file, attachment, paint);
        Button::new(SharedString::from(format!("dot-download-{n}")))
            .label(format!("Save {}…", attachment.name.as_deref().unwrap_or("attachment")))
            .accessibility_label(format!("Save room attachment {} ({file})",attachment.name.as_deref().unwrap_or(file)))
            .tooltip(format!("Choose a new local output and review {} ({file}). Ordinary room-file route; no alternate lookup.",attachment.name.as_deref().unwrap_or("attachment")))
            .disabled(scope.is_none()||self.room_file_save_active()||!self.room_file_save_idle(id))
            .on_click(cx.listener(move|v,_,w,cx|{if let Some(scope)=scope.as_ref(){v.choose_room_file_save(scope,w,cx);}}))
    }

    fn choose_room_file_save(&mut self, scope: &Scope, w: &mut Window, cx: &mut Context<Self>) {
        if self.room_file_save_active()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || w.has_active_prompt()
            || !self.room_file_save_idle(scope.pin.account.id)
            || self.room_file_save_target(scope).is_err()
        {
            return;
        }
        let Some(dirs) = directories::BaseDirs::new() else {
            self.status =
                "No local home directory for the system Save chooser. Nothing downloaded.".into();
            cx.notify();
            return;
        };
        let token = Id::new_v4();
        self.room_file_save_picker = Some(RoomFileSavePicker {
            token,
            scope: scope.clone(),
        });
        let response = cx.prompt_for_new_path(dirs.home_dir(), Some("attachment"));
        self.status = "Choose a new local output. Nothing downloaded yet.".into();
        cx.notify();
        cx.spawn_in(w, async move |weak, cx| {
            let result = match response.await {
                Ok(Ok(path)) => Ok(path),
                _ => Err(()),
            };
            let _ = weak.update_in(cx, |v, w, cx| {
                v.finish_room_file_save_choice(token, result, w, cx)
            });
        })
        .detach();
    }

    fn finish_room_file_save_choice(
        &mut self,
        token: Id,
        result: std::result::Result<Option<std::path::PathBuf>, ()>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self
            .room_file_save_picker
            .as_ref()
            .is_some_and(|p| p.token == token)
        {
            return;
        }
        let picker = self.room_file_save_picker.take().unwrap();
        if self.room_file_save_review.is_some()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || w.has_active_prompt()
            || !self.room_file_save_idle(picker.scope.pin.account.id)
            || self.room_file_save_target(&picker.scope).is_err()
        {
            self.status = "Save chooser source changed. Nothing downloaded.".into();
            cx.notify();
            return;
        }
        let path = match result {
            Ok(Some(path)) if path.is_absolute() => path,
            Ok(Some(_)) => {
                self.status =
                    "Choose a new, unused absolute local file. Nothing downloaded.".into();
                cx.notify();
                return;
            }
            Ok(None) => {
                self.status = "Save chooser cancelled. Nothing downloaded.".into();
                cx.notify();
                return;
            }
            Err(()) => {
                self.status = system_chooser_failure_status(SystemChooserFailure::Save {
                    paused_group: false,
                });
                cx.notify();
                return;
            }
        };
        let Ok(destination) = PinnedOutput::prepare(&path) else {
            self.status = "Choose a new, unused local file. Nothing downloaded.".into();
            cx.notify();
            return;
        };
        self.show_room_file_save_review(picker.scope, destination, w, cx);
    }

    fn room_file_save_review_ready(&self, d: &RoomFileSaveReview) -> bool {
        self.room_file_save_picker.is_none()
            && self.room_file_save_idle(d.scope.pin.account.id)
            && self.room_file_save_current(&d.scope)
    }

    fn show_room_file_save_review(
        &mut self,
        scope: Scope,
        destination: PinnedOutput,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = Id::new_v4();
        let weak = cx.weak_entity();
        let previous_focus = w.focused(cx);
        let opening = std::rc::Rc::new(std::cell::Cell::new(None));
        let opened = opening.clone();
        let handle=w.open_dialog(cx,move|dialog,window,app|{
            let Some(handle)=opened.get()else{return dialog;};
            let Some(entity)=weak.upgrade()else{return dialog;};
            let v=entity.read(app);
            let Some(d)=v.room_file_save_review.as_ref().filter(|d|d.handle==handle&&d.id==id)else{return dialog;};
            let ready=v.room_file_save_review_ready(d);
            let title=d.scope.pin.title().to_owned();
            let detail=d.scope.pin.detail();
            let a=&d.scope.pin.account;
            let account=format!("Account: {} • Workspace: {}",a.name,a.dot_account_id.as_deref().unwrap_or("Credential default"));
            let route=format!("Profile: {} • Room: {}",a.remote_profile.as_deref().unwrap_or(""),a.remote_room.as_deref().unwrap_or(""));
            let path=d.destination.path().display().to_string();
            let cancel=weak.clone();let confirm=weak.clone();let closed=weak.clone();
            dialog.title("Review room-file save").width(window.rem_size()*34.).overlay_closable(false)
                .child(v_flex().id("room-file-save-review").gap_2().test_support()
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(div().text_xs().child(account))
                    .child(div().text_xs().child(route))
                    .child(div().text_xs().child(detail))
                    .child(div().text_sm().child("New output file"))
                    .child(div().id("room-file-output-review").max_h(rems(6.)).overflow_y_scroll().child(div().text_xs().whitespace_normal().child(path.clone().test_text(path))).test_support())
                    .child(div().text_sm().child("Confirm the ordinary verified room-file route and one bounded download. No fallback, overwrite or automatic open. Leaving this scope cancels the save."))
                    .when(!ready,|p|p.child(div().text_sm().child("Source changed or unavailable. Cancel and review again; nothing saved."))))
                .footer(h_flex().gap_2().flex_wrap()
                    .child(Button::new("room-file-save-cancel").label("Cancel").on_click(move|_,w,app|{let _=cancel.update(app,|v,cx|v.close_room_file_save_review(handle,id,w,cx));}))
                    .child(Button::new("room-file-save-confirm").primary().label("Download and save new file").disabled(!ready).on_click(move|_,w,app|{let _=confirm.update(app,|v,cx|v.confirm_room_file_save(handle,id,w,cx));})))
                .on_close(move|_,_,app|{let _=closed.update(app,|v,cx|{if v.room_file_save_review.as_ref().is_some_and(|d|d.handle==handle&&d.id==id){v.room_file_save_review=None;cx.notify();}});})
        });
        opening.set(Some(handle));
        let Some(focus) = w.focused(cx).filter(|f| previous_focus.as_ref() != Some(f)) else {
            w.close_dialog_by_id(handle, cx);
            return;
        };
        self.room_file_save_review = Some(RoomFileSaveReview {
            handle,
            id,
            focus,
            scope,
            destination,
        });
        cx.notify();
    }

    fn close_room_file_save_review(
        &mut self,
        handle: DialogId,
        id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .room_file_save_review
            .as_ref()
            .is_some_and(|d| d.handle == handle && d.id == id)
        {
            self.room_file_save_review = None;
            w.close_dialog_by_id(handle, cx);
            cx.notify();
        }
    }

    pub(crate) fn cancel_room_file_save_scope(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.room_file_save_picker.take().is_some() {
            cx.notify();
        }
        if let Some((handle, id)) = self
            .room_file_save_review
            .as_ref()
            .map(|d| (d.handle, d.id))
        {
            self.close_room_file_save_review(handle, id, w, cx);
        }
        if let Some(worker) = self.room_file_save_worker.as_ref()
            && !worker.cancel.swap(true, Ordering::AcqRel)
        {
            cx.notify();
        }
    }

    pub(crate) fn invalidate_room_file_save_scope(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .room_file_save_picker
            .as_ref()
            .is_some_and(|p| !self.room_file_save_current(&p.scope))
        {
            self.room_file_save_picker = None;
            cx.notify();
        }
        if let Some((handle, id)) = self
            .room_file_save_review
            .as_ref()
            .filter(|d| !self.room_file_save_current(&d.scope))
            .map(|d| (d.handle, d.id))
        {
            self.close_room_file_save_review(handle, id, w, cx);
        }
        if let Some(worker) = self.room_file_save_worker.as_ref()
            && !self.room_file_save_current(&worker.scope)
            && !worker.cancel.swap(true, Ordering::AcqRel)
        {
            cx.notify();
        }
    }

    fn confirm_room_file_save(
        &mut self,
        handle: DialogId,
        id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(d) = self
            .room_file_save_review
            .as_ref()
            .filter(|d| d.handle == handle && d.id == id)
        else {
            return;
        };
        if !self.room_file_save_review_ready(d)
            || !w.has_active_dialog(cx)
            || !d.focus.contains_focused(w, cx)
            || w.has_active_sheet(cx)
            || w.has_active_prompt()
        {
            return;
        }
        let Ok(target) = self.room_file_save_target(&d.scope) else {
            return;
        };
        let aid = d.scope.pin.account.id;
        let Ok(worker) =
            WorkerRoutePin::capture(&self.data, &self.credentials, aid, RouteUse::Direct)
        else {
            return;
        };
        let Ok(Some(secret)) = worker.credential(&self.data, &self.credentials) else {
            return;
        };
        let Some(review) = self.room_file_save_review.take() else {
            return;
        };
        w.close_dialog_by_id(handle, cx);
        let cancel = worker.cancellation();
        self.busy.insert(aid, cancel.clone());
        self.room_file_save_worker = Some(RoomFileSaveWorker {
            id,
            scope: review.scope.clone(),
            cancel,
        });
        let transfer = Transfer {
            id,
            scope: review.scope,
            destination: review.destination,
            #[cfg(target_os = "linux")]
            media_scope: target
                .capture_media_scope(&self.data, &self.credentials)
                .ok(),
        };
        self.dot_saved_preview = None;
        self.status =
            "Downloading selected observed Dot file; never opening it automatically…".into();
        cx.notify();
        #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
        if let Some(bytes) = self.room_file_save_test_transport.as_ref() {
            let result = conclave::dot::room_known_downloaded_for_desktop_fixture(
                &target,
                &secret,
                bytes.clone(),
            );
            self.room_file_save_test_pending = Some(RoomFileSaveTestCompletion {
                worker,
                transfer,
                result,
            });
            return;
        }
        let task = cx.background_executor().spawn(async move {
            let result = worker.adapter().and_then(|adapter| {
                adapter.dot_download(
                    worker.account(),
                    Some(secret.as_str()),
                    &target,
                    &worker.cancellation(),
                )
            });
            (worker, transfer, result)
        });
        cx.spawn(async move |weak, cx| {
            let (worker, transfer, result) = task.await;
            let _ = weak.update(cx, |v, cx| {
                v.finish_room_file_save(worker, transfer, result, cx)
            });
        })
        .detach();
    }

    fn finish_room_file_save(
        &mut self,
        worker: WorkerRoutePin,
        transfer: Transfer,
        result: conclave::Result<Downloaded>,
        cx: &mut Context<Self>,
    ) {
        let aid = transfer.scope.pin.account.id;
        let same = self.room_file_save_worker.as_ref().is_some_and(|pending| {
            pending.id == transfer.id
                && pending.scope == transfer.scope
                && worker.owns_lease(Some(&pending.cancel))
        });
        let owns = worker.owns_lease(self.busy.get(&aid));
        if !same || !owns {
            if owns {
                self.busy.remove(&aid);
            }
            if same {
                self.room_file_save_worker = None;
            }
            cx.notify();
            return;
        }
        let current = worker
            .require_current_callback(&self.data, &self.credentials, self.busy.get(&aid))
            .is_ok()
            && self.room_file_save_current(&transfer.scope);
        let challenge = if current {
            result
                .as_ref()
                .err()
                .and_then(|error| self.file_read_challenge_status(&worker, error))
        } else {
            None
        };
        self.busy.remove(&aid);
        self.room_file_save_worker = None;
        if let Some(status) = challenge {
            self.status = status;
            cx.notify();
            return;
        }
        if !current {
            self.status = "Download cancelled or source changed. No file saved.".into();
            cx.notify();
            return;
        }
        let result = result.and_then(|download| {
            let Source::Room { remote, file, .. } = &transfer.scope.pin.source else {
                return Err(Error::Conflict);
            };
            let receipt = download.receipt();
            if receipt.message_id.as_deref() != Some(remote)
                || receipt.file_id != *file
                || receipt.library_node_id.is_some()
            {
                return Err(Error::Conflict);
            }
            #[cfg(target_os = "linux")]
            let preview =
                save_with_media_candidate(&download, &transfer.destination, transfer.media_scope)?;
            #[cfg(not(target_os = "linux"))]
            let preview = download.save_pinned_with_preview(&transfer.destination)?;
            Ok((
                download.receipt().bytes,
                download.receipt().sha256.clone(),
                preview,
            ))
        });
        self.status = match result {
            Ok((bytes, sha, preview)) => {
                #[cfg(target_os = "linux")]
                let preview = preview.filter(|snapshot| match snapshot {
                    SavedPreview::Audio(audio) => audio.matches_current(
                        &self.data,
                        &self.credentials,
                        conclave::download_preview::SavedMediaPane::Media,
                    ),
                    #[cfg(all(
                        feature = "pdf-preview",
                        target_os = "linux",
                        target_arch = "x86_64"
                    ))]
                    SavedPreview::Pdf(pdf) => pdf.matches_current(
                        &self.data,
                        &self.credentials,
                        conclave::download_preview::SavedPdfPane::Media,
                    ),
                    _ => true,
                });
                self.dot_saved_preview = preview.map(|snapshot| {
                    DotSavedPreview::new(transfer.scope.pin.account.clone(), snapshot)
                });
                format!("Saved new file: {bytes} bytes • SHA-256 {sha}")
            }
            Err(e) => format!("Download not confirmed: {e}"),
        };
        cx.notify();
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::{AppContext as _, test::TestWindowExt};
    use std::{cell::RefCell, path::Path, rc::Rc};

    const DATA: &[u8] = b"Exact local synthetic ordinary room file\n";

    #[::core::prelude::v1::test]
    fn native_room_file_system_save_review_and_stale_completion() {
        std::thread::Builder::new()
            .name("ordinary-room-file-save".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                let mut cx = gpui_kit::TestAppContext::build(
                    gpui_kit::TestDispatcher::new(0),
                    Some("ordinary-room-file-save"),
                );
                exercise(&mut cx);
                cx.quit();
                cx.run_until_parked();
            })
            .unwrap()
            .join()
            .unwrap();
    }

    fn exercise(cx: &mut gpui_kit::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut state = Snapshot::default();
        let mut a = Account::new(
            "Room file fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        a.remote_profile = Some("fixture-profile".into());
        a.remote_room = Some("fixture-room".into());
        let proxy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        proxy.set_nonblocking(true).unwrap();
        a.proxy = Some(format!("http://{}", proxy.local_addr().unwrap()));
        let id = a.id;
        state.add_account(a.clone()).unwrap();
        let mut alias = a.clone();
        alias.id = Id::new_v4();
        alias.name = "Direct alias fixture".into();
        let alias_id = alias.id;
        state.add_account(alias).unwrap();
        let message = |remote: &str, file: &str, delivery: Delivery| {
            let mut row = Message::new(
                Role::Assistant,
                "Synthetic observed attachment".into(),
                None,
                delivery,
            )
            .unwrap();
            row.remote_id = Some(remote.into());
            row.dot_attachments = vec![RemoteAttachment {
                attachment_id: Some(format!("{remote}-part")),
                file_id: Some(file.into()),
                name: Some(format!("{file}.txt")),
                mime_type: Some("text/plain".into()),
            }];
            row
        };
        let mut known = message("known-message", "CalpicoFile_fixture", Delivery::Accepted);
        let known_id = known.id;
        let known_attachment = known.dot_attachments[0].clone();
        // File and Part identities are distinct. The original room-file
        // endpoint is keyed only on its opaque file ID and does not need
        // the part ID to be unique across unlike attachment kinds.
        known.dot_attachments.push(RemoteAttachment {
            attachment_id: known_attachment.attachment_id.clone(),
            file_id: None,
            name: Some("Separate attachment part".into()),
            mime_type: Some("text/plain".into()),
        });

        let generic = message("legacy-message", "file_fixture", Delivery::Unknown);
        let generic_id = generic.id;
        let generic_attachment = generic.dot_attachments[0].clone();
        state.append(id, known).unwrap();
        state.append(id, generic).unwrap();
        state.validate().unwrap();
        store.save(&state).unwrap();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
        cx.update(gpui_kit::init);
        let opening = cx.update(move |cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: size(px(1024.), px(768.)),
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
        // Navigate before synthetic credential installation. Every transport
        // confirmation is intercepted by the locally constructed receipt.
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                v.room_file_save_test_transport = Some(DATA.to_vec());
                v.navigate(Selection::Account(id), w, cx);
                assert!(v.open_inspector_pane(id, DotPane::Media, w, cx));
                v.inspector = true;
                v.credentials
                    .set(id, "synthetic-room-credential".into())
                    .unwrap();
                assert!(
                    v.remote_room_preview_source(
                        id,
                        generic_id,
                        "legacy-message",
                        "file_fixture",
                        &generic_attachment
                    )
                    .is_none()
                );
                assert!(
                    v.room_file_save_scope(
                        id,
                        generic_id,
                        "legacy-message",
                        "file_fixture",
                        &generic_attachment
                    )
                    .is_some()
                );
                assert!(
                    v.room_file_save_scope(
                        id,
                        known_id,
                        "known-message",
                        "CalpicoFile_fixture",
                        &known_attachment
                    )
                    .is_some()
                );
                assert!(
                    v.remote_room_preview_source(
                        id,
                        known_id,
                        "known-message",
                        "CalpicoFile_fixture",
                        &known_attachment
                    )
                    .is_none()
                );
                assert_eq!(
                    conclave::dot_media_rows::observed_media_rows(&v.data, id)
                        .parts
                        .len(),
                    1
                );
                assert!(v.room_file_save_idle(id));
                let busy = Arc::new(AtomicBool::new(false));
                v.busy.insert(alias_id, busy);
                assert!(!v.room_file_save_idle(id));
                v.busy.remove(&alias_id);
                let group = conclave::Room::new(
                    "Synthetic grouped alias",
                    vec![alias_id],
                    conclave::RoomMode::Manual,
                )
                .unwrap();
                v.data.rooms.push(group);
                assert!(
                    v.room_file_save_scope(
                        id,
                        generic_id,
                        "legacy-message",
                        "file_fixture",
                        &generic_attachment
                    )
                    .is_none()
                );
                v.data.rooms.pop();
                assert!(
                    v.room_file_save_scope(
                        id,
                        generic_id,
                        "legacy-message",
                        "file_fixture",
                        &generic_attachment
                    )
                    .is_some()
                );
                assert!(v.room_file_save_idle(id));
                cx.notify();
            })
        })
        .unwrap();
        cx.run_until_parked();
        let choose = |cx: &mut gpui_kit::TestAppContext, button: &str| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                let button = SharedString::from(button.to_owned());
                crate::reveal_inspector_section(w, button.clone(), app);
                assert_ne!(w.find(button.clone()).disabled(), Some(true));
                w.click(button, app);
                let v = view.read(app);
                assert!(v.room_file_save_picker.is_some());
                assert!(
                    v.room_file_save_review.is_none()
                        && v.room_file_save_test_pending.is_none()
                        && v.busy.is_empty()
                );
            })
            .unwrap();
            cx.run_until_parked();
            assert!(cx.did_prompt_for_new_path());
        };
        let answer = |cx: &mut gpui_kit::TestAppContext, path: Option<std::path::PathBuf>| {
            cx.simulate_new_path_selection(|_| path);
            cx.run_until_parked();
        };
        let motion = |cx: &mut gpui_kit::TestAppContext| {
            cx.dispatcher
                .advance_clock(std::time::Duration::from_secs(1));
            cx.run_until_parked();
        };
        let idle = |cx: &mut gpui_kit::TestAppContext| {
            cx.update(|app| {
                let v = view.read(app);
                assert!(
                    !v.room_file_save_active()
                        && v.room_file_save_test_pending.is_none()
                        && v.busy.is_empty()
                );
                assert!(v.dot_watch.is_none() && v.dot_live.is_none());
            });
        };
        let open = |cx: &mut gpui_kit::TestAppContext, button: &str, path: &Path, file: &str| {
            choose(cx, button);
            answer(cx, Some(path.to_owned()));
            assert!(!path.exists());
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                assert!(w.find("room-file-save-review").visible());
                let v = view.read(app);
                let d = v.room_file_save_review.as_ref().unwrap();
                assert_eq!(d.destination.path(), path);
                assert!(
                    matches!(&d.scope.pin.source,Source::Room {file:actual,..} if actual==file)
                );
                assert!(v.busy.is_empty() && v.room_file_save_test_pending.is_none());
                (d.handle, d.id)
            })
            .unwrap()
        };
        let confirm = |cx: &mut gpui_kit::TestAppContext| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                assert_ne!(w.find("room-file-save-confirm").disabled(), Some(true));
                w.click("room-file-save-confirm", app);
                let v = view.read(app);
                assert!(
                    v.room_file_save_review.is_none()
                        && v.room_file_save_test_pending.is_some()
                        && v.busy.contains_key(&id)
                );
            })
            .unwrap();
            motion(cx);
        };
        let finish = |cx: &mut gpui_kit::TestAppContext| {
            cx.update(|app| {
                view.update(app, |v, cx| {
                    let pending = v.room_file_save_test_pending.take().unwrap();
                    v.finish_room_file_save(pending.worker, pending.transfer, pending.result, cx);
                })
            });
            cx.run_until_parked();
        };

        let first = dir.path().join("room-東京.txt");
        let stale = dir.path().join("stale.txt");
        let existing = dir.path().join("existing.txt");
        std::fs::write(&existing, b"keep").unwrap();
        // Rows are rendered newest first: legacy generic then opaque known.
        let generic_button = "dot-download-0";
        let known_button = "dot-download-1";
        choose(cx, known_button);
        answer(cx, None);
        idle(cx);
        choose(cx, known_button);
        answer(cx, Some(existing.clone()));
        idle(cx);
        assert_eq!(std::fs::read(&existing).unwrap(), b"keep");
        choose(cx, known_button);
        answer(cx, Some("relative.txt".into()));
        idle(cx);
        choose(cx, known_button);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                let token = v.room_file_save_picker.as_ref().unwrap().token;
                v.finish_room_file_save_choice(token, Err(()), w, cx);
                assert!(v.status.contains("FileChooser support"));
            })
        })
        .unwrap();
        answer(cx, Some(stale.clone()));
        idle(cx);

        // Pane and credential ABA, even though visible source returns.
        choose(cx, known_button);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                assert!(v.open_inspector_pane(id, DotPane::Library, w, cx));
                assert!(v.open_inspector_pane(id, DotPane::Media, w, cx));
                cx.notify();
            })
        })
        .unwrap();
        answer(cx, Some(stale.clone()));
        idle(cx);
        choose(cx, known_button);
        cx.update(|app| {
            view.update(app, |v, cx| {
                v.credentials
                    .set(id, "intermediate-synthetic".into())
                    .unwrap();
                v.credentials
                    .set(id, "synthetic-room-credential".into())
                    .unwrap();
                cx.notify();
            })
        });
        cx.run_until_parked();
        answer(cx, Some(stale.clone()));
        idle(cx);

        // Restored active account with a new lifecycle revision is not the
        // same admission, even with unchanged account, route and credential.
        choose(cx, known_button);
        cx.update(|app| {
            view.update(app, |v, cx| {
                let mut json = serde_json::to_value(&v.data).unwrap();
                json["account_lifecycle"] =
                    serde_json::json!([{"account":id,"revision":Id::new_v4(),"state":"active"}]);
                v.data = serde_json::from_value(json).unwrap();
                v.data.validate().unwrap();
                cx.notify();
            })
        });
        cx.run_until_parked();
        answer(cx, Some(stale.clone()));
        idle(cx);
        assert!(!stale.exists());
        let old = open(cx, known_button, &first, "CalpicoFile_fixture");
        cx.update_window(window, |_, w, app| {
            w.click("room-file-save-cancel", app);
            assert!(view.read(app).room_file_save_review.is_none());
        })
        .unwrap();
        motion(cx);
        let current = open(cx, known_button, &first, "CalpicoFile_fixture");
        assert_ne!(old, current);
        cx.update_window(window, |_, w, app| {
            // Old handle cannot admit new review; covered dialog cannot
            // confirm via its retained callback.
            view.update(app, |v, cx| v.confirm_room_file_save(old.0, old.1, w, cx));
            let top = w.open_dialog(app, |dialog, _, _| {
                dialog.title("Synthetic covering dialog")
            });
            view.update(app, |v, cx| {
                v.confirm_room_file_save(current.0, current.1, w, cx)
            });
            assert!(view.read(app).room_file_save_test_pending.is_none());
            w.close_dialog_by_id(top, app);
        })
        .unwrap();
        motion(cx);
        confirm(cx);
        assert!(!first.exists());
        finish(cx);
        assert_eq!(std::fs::read(&first).unwrap(), DATA);
        cx.update(|app|{
            let v=view.read(app);
            assert!(v.status.contains("Saved new file:"));
            assert!(v.status.contains(&ring::digest::digest(&ring::digest::SHA256,DATA).as_ref().iter().map(|b|format!("{b:02x}")).collect::<String>()));
            assert!(matches!(v.dot_saved_preview.as_ref().map(|p|&p.snapshot),Some(SavedPreview::Text(t)) if t.text().as_bytes()==DATA && t.path()==Some(first.as_path())));
        });
        idle(cx);

        // Generic file-shaped ID on the legacy observed row is still the
        // ordinary room route, never the account-file alternative.
        let second = dir.path().join("generic.txt");
        open(cx, generic_button, &second, "file_fixture");
        confirm(cx);
        finish(cx);
        idle(cx);
        assert_eq!(std::fs::read(&second).unwrap(), DATA);

        let parent = dir.path().join("original-parent");
        let moved = dir.path().join("moved-parent");
        std::fs::create_dir(&parent).unwrap();
        let output = parent.join("blocked.txt");
        open(cx, known_button, &output, "CalpicoFile_fixture");
        confirm(cx);
        std::fs::rename(&parent, &moved).unwrap();
        std::fs::create_dir(&parent).unwrap();
        finish(cx);
        idle(cx);
        assert!(!output.exists() && !moved.join("blocked.txt").exists());

        // A concurrently created destination must never be overwritten.
        open(cx, known_button, &stale, "CalpicoFile_fixture");
        confirm(cx);
        std::fs::write(&stale, b"keep instead").unwrap();
        finish(cx);
        idle(cx);
        assert_eq!(std::fs::read(&stale).unwrap(), b"keep instead");

        // Worker completion must not retire or save through a replacement
        // account lease. Neither exact bytes nor old preview are applied.
        let late = dir.path().join("late.txt");
        open(cx, known_button, &late, "CalpicoFile_fixture");
        confirm(cx);
        let replacement = Arc::new(AtomicBool::new(false));
        cx.update(|app| {
            view.update(app, |v, cx| {
                v.busy.insert(id, replacement.clone());
                cx.notify();
            })
        });
        finish(cx);
        cx.update(|app| {
            view.update(app, |v, cx| {
                assert!(
                    v.busy
                        .get(&id)
                        .is_some_and(|flag| Arc::ptr_eq(flag, &replacement))
                );
                v.busy.remove(&id);
                cx.notify();
            })
        });
        assert!(!late.exists());
        idle(cx);
        let schedule = cx.update(|app| {
            view.update(app, |v, _| {
                let account = v.data.account(id).unwrap().clone();
                let sid = v
                    .data
                    .add_schedule(
                        conclave::schedule::Schedule::new(
                            account,
                            "fixture future",
                            "synthetic",
                            conclave::now_ms(),
                            120,
                            Some(120),
                        )
                        .unwrap(),
                    )
                    .unwrap();
                v.store.save(&v.data).unwrap();
                sid
            })
        });
        // Actual stock Save review + fixture callback; generic storage 403
        // and cancelled original never install hold. The matching current
        // first-party typed challenge pauses the exact future slot.
        for mode in 0..3 {
            let destination = dir.path().join(format!("challenge-{mode}.txt"));
            open(cx, known_button, &destination, "CalpicoFile_fixture");
            confirm(cx);
            cx.update(|app| {
                view.update(app, |v, cx| {
                    let pending = v.room_file_save_test_pending.take().unwrap();
                    let before = std::fs::read(v.store.path()).unwrap();
                    if mode == 1 {
                        pending.worker.cancellation().store(true, Ordering::Release);
                    }
                    v.finish_room_file_save(
                        pending.worker,
                        pending.transfer,
                        Err(if mode == 0 {
                            Error::Http(403)
                        } else {
                            Error::DotChallenge
                        }),
                        cx,
                    );
                    assert!(v.busy.is_empty() && v.room_file_save_worker.is_none());
                    assert!(v.dot_saved_preview.is_none() && !destination.exists());
                    assert!(!v.dot_challenge_holds.blocks_automatic(alias_id));
                    if mode == 2 {
                        assert!(v.dot_challenge_holds.blocks_automatic(id));
                        assert!(!v.dot_challenge_holds.schedule_pause_pending(id));
                        assert!(
                            v.data
                                .schedules
                                .iter()
                                .find(|s| s.id == schedule)
                                .unwrap()
                                .next_at_ms
                                .is_none()
                        );
                        let disk: Snapshot =
                            serde_json::from_slice(&std::fs::read(v.store.path()).unwrap())
                                .unwrap();
                        assert_eq!(disk.schedules, v.data.schedules);
                        assert!(v.status.contains("nothing saved or displayed"));
                    } else {
                        assert!(!v.dot_challenge_holds.blocks_schedule(id));
                        assert!(
                            v.data
                                .schedules
                                .iter()
                                .find(|s| s.id == schedule)
                                .unwrap()
                                .next_at_ms
                                .is_some()
                        );
                        assert_eq!(std::fs::read(v.store.path()).unwrap(), before);
                    }
                    cx.notify();
                })
            });
            cx.run_until_parked();
        }
        cx.update(|app| {
            view.update(app, |v, cx| {
                v.credentials.remove(id);
                v.stop_dot_watch();
                v.set_group_watch(None);
                cx.notify();
            })
        });
        assert_eq!(
            proxy.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
impl View {
    pub(crate) fn media_test_room_equivalence(
        &self,
        id: Id,
        rows: &conclave::dot_media_rows::MediaRows<'_>,
        paint: Option<&MediaPaintRows<'_>>,
    ) -> (usize, usize) {
        let mut result = (0, 0);
        for &(remote, file, attachment, local) in &rows.known {
            let fresh = self.room_file_save_scope(id, local, remote, file, attachment);
            let rendered =
                self.room_file_save_paint_scope(id, local, remote, file, attachment, paint);
            assert!(fresh == rendered, "room scope differs for {remote}/{file}");
            result.0 += usize::from(rendered.is_some());
            result.1 += usize::from(
                rendered.is_some() && !self.room_file_save_active() && self.room_file_save_idle(id),
            );
        }
        result
    }

    pub(crate) fn media_test_hold_room_picker(&mut self, id: Id) {
        let media = conclave::dot_media_rows::observed_media_rows(&self.data, id);
        let (remote, file, att, local) = media.known[0];
        let scope = self
            .room_file_save_scope(id, local, remote, file, att)
            .unwrap();
        self.room_file_save_picker = Some(RoomFileSavePicker {
            token: Id::new_v4(),
            scope,
        });
    }
    pub(crate) fn media_test_room_picker_current(&self) -> bool {
        self.room_file_save_picker
            .as_ref()
            .is_some_and(|picker| self.room_file_save_current(&picker.scope))
    }
}
