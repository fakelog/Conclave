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
                source: self.remote_room_file_source(id, local, remote, file, attachment, false)?,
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

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn room_file_save_button(
        &self,
        n: usize,
        id: Id,
        local: Id,
        remote: &str,
        file: &str,
        attachment: &RemoteAttachment,
        cx: &mut Context<Self>,
    ) -> Button {
        let scope = self.room_file_save_scope(id, local, remote, file, attachment);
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
        self.busy.remove(&aid);
        self.room_file_save_worker = None;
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
