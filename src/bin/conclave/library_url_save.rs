//! Explicit reviewed Library Save for known-ID and URL-only nodes. The
//! typed targets are distinct; no fallback, hidden download or stale write.
use super::*;
use conclave::{
    active_route::{RouteUse, WorkerRoutePin},
    dot::{
        DownloadTarget, Downloaded, LibraryNode, LibraryRoster, LibraryUrlOnlyDownloaded,
        LibraryUrlOnlyTarget,
    },
    export::PinnedOutput,
    room_ownership::RoomOwner,
};
use gpui_kit::component::{WindowExt as _, dialog::DialogId};

#[derive(Clone, PartialEq, Eq)]
struct LibraryUrlBase {
    account: Account,
    generation: Id,
    lifecycle: Option<Id>,
    route_generation: Id,
    settings_generation: Id,
    observation: Id,
    owner: RoomOwner,
    epoch: Option<conclave::MemberEpoch>,
    management: bool,
}
#[derive(Clone, PartialEq, Eq)]
struct LibraryUrlScope {
    base: LibraryUrlBase,
    node: LibraryNode,
}
impl LibraryUrlBase {
    fn pin(self, roster: &LibraryRoster, node: &LibraryNode) -> conclave::Result<LibraryUrlScope> {
        if self.observation != roster.observation_id()
            || (node.file_id.is_none() && !node.url_only_downloadable)
        {
            return Err(Error::Conflict);
        }
        let mut rows = roster.items.iter().filter(|r| r.id == node.id);
        if rows.next() != Some(node) || rows.next().is_some() {
            return Err(Error::Conflict);
        }
        Ok(LibraryUrlScope {
            base: self,
            node: node.clone(),
        })
    }
}
/// Render-only witness for one Library roster; never retained as capability.
/// Every click, chooser, confirmation and completion reacquires a fresh scope.
pub(super) struct LibraryUrlPaintScope {
    base: LibraryUrlBase,
    enabled: bool,
}
impl LibraryUrlPaintScope {
    fn pin(&self, roster: &LibraryRoster, node: &LibraryNode) -> Option<LibraryUrlScope> {
        self.base.clone().pin(roster, node).ok()
    }
}
enum LibrarySaveTarget {
    Known(DownloadTarget),
    UrlOnly(LibraryUrlOnlyTarget),
}
struct KnownLibraryDownload {
    downloaded: Downloaded,
    media_scope: Option<conclave::download_preview::SavedMediaScope>,
}
enum LibrarySaveDownloaded {
    Known(Box<KnownLibraryDownload>),
    UrlOnly(LibraryUrlOnlyDownloaded),
}
pub(super) struct LibraryUrlPicker {
    token: Id,
    scope: LibraryUrlScope,
    target: LibrarySaveTarget,
}
pub(super) struct LibraryUrlReviewDialog {
    handle: DialogId,
    review_id: Id,
    scope: LibraryUrlScope,
    target: LibrarySaveTarget,
    destination: PinnedOutput,
    focus: FocusHandle,
}
pub(super) struct LibraryUrlWorker {
    review_id: Id,
    scope: LibraryUrlScope,
    cancel: Arc<AtomicBool>,
}
#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
pub(super) struct LibraryUrlTestCompletion {
    pin: WorkerRoutePin,
    scope: LibraryUrlScope,
    review_id: Id,
    destination: PinnedOutput,
    result: conclave::Result<LibrarySaveDownloaded>,
}
impl View {
    fn library_url_route(&self, id: Id) -> bool {
        self.selection == Selection::Account(id)
            && self.dot_pane == DotPane::Library
            && self.workbench_page == WorkbenchPage::Chat
            && self.details_visible()
            && self.workbench_section_closed
                != Some((self.selection, self.dot_pane, self.workbench_page))
            && !self.app_settings_open
            && !self.adding
            && !self.room_creating
            && !self.vault_busy
            && self.workbench_tool.is_none()
            && self.command_palette.is_none()
            && self.saved_document.is_none()
            && self.selected_export_dialog.is_none()
            && self.paused_schedule_run_dialog.is_none()
            && !self.mixed_attachment_active()
    }
    fn library_url_owner(
        &self,
        id: Id,
    ) -> conclave::Result<(RoomOwner, Option<conclave::MemberEpoch>)> {
        let owner = self.data.room_owner(id)?;
        match owner {
            RoomOwner::Direct if !self.group_management => Ok((owner, None)),
            RoomOwner::Group(group) if self.group_management => {
                let epoch = self
                    .data
                    .rooms
                    .iter()
                    .find(|r| r.id == group)
                    .ok_or(Error::NotFound)?
                    .member_epoch(id)?;
                Ok((owner, Some(epoch)))
            }
            _ => Err(Error::Conflict),
        }
    }
    fn library_url_base(&self, id: Id) -> conclave::Result<(LibraryUrlBase, &LibraryRoster)> {
        if !self.library_url_route(id) {
            return Err(Error::Conflict);
        }
        let account = self
            .data
            .active_account(id, RouteUse::Management)?
            .account();
        let (owner, epoch) = self.library_url_owner(id)?;
        let generation = self
            .credentials
            .generation(id)
            .ok_or(Error::MissingCredential)?;
        let secret = self.credentials.get(id).ok_or(Error::MissingCredential)?;
        let roster = self
            .dot_library_observed
            .as_ref()
            .filter(|r| r.matches_credential(account, secret.as_str()))
            .ok_or(Error::Conflict)?;
        Ok((
            LibraryUrlBase {
                account: account.clone(),
                generation,
                lifecycle: self.data.account_lifecycle_revision(id)?,
                route_generation: self.profile_switch_route_generation,
                settings_generation: self.app_settings_scope_generation,
                observation: roster.observation_id(),
                owner,
                epoch,
                management: self.group_management,
            },
            roster,
        ))
    }
    fn library_url_scope(&self, id: Id, node: &LibraryNode) -> conclave::Result<LibraryUrlScope> {
        if node.file_id.is_none() && !node.url_only_downloadable {
            return Err(Error::Conflict);
        }
        let (base, roster) = self.library_url_base(id)?;
        base.pin(roster, node)
    }
    pub(super) fn library_url_paint_scope(&self, id: Id) -> Option<LibraryUrlPaintScope> {
        let roster = self.dot_library_observed.as_ref()?;
        if !roster
            .items
            .iter()
            .any(|node| node.file_id.is_some() || node.url_only_downloadable)
        {
            return None;
        }
        let (base, _) = self.library_url_base(id).ok()?;
        Some(LibraryUrlPaintScope {
            base,
            enabled: self.library_url_review_dialog.is_none() && self.library_url_idle(id),
        })
    }
    fn library_url_scope_current(&self, scope: &LibraryUrlScope) -> bool {
        self.library_url_scope(scope.base.account.id, &scope.node)
            .is_ok_and(|fresh| fresh == *scope)
    }
    fn library_url_idle(&self, id: Id) -> bool {
        self.library_url_worker.is_none()
            && !self.room_file_save_active()
            && self.library_url_picker.is_none()
            && self.account_file_picker.is_none()
            && self.account_file_review.is_none()
            && self.remote_preview_review.is_none()
            && self.history_save_picker.is_none()
            && self.dot_picker_request.is_none()
            && self.account_file_worker.is_none()
            && self.history_part_worker.is_none()
            && !self.proxy_locked(id)
            && !self.room_caps_busy_ids().contains(&id)
            && self.rename_dialog.is_none()
            && self.clear_account_dialog.is_none()
            && self.remove_unused_dialog.is_none()
            && self.sections_dialog.is_none()
            && self.install_account_dialog.is_none()
            && self.metadata_dialog.is_none()
            && self.dot_batch_dialog.is_none()
            && self.group_final_dialog.is_none()
            && self.room_caps_dialog.is_none()
            && self.room_rename_dialog.is_none()
            && self.room_move_dialog.is_none()
            && self.room_notes_dialog.is_none()
            && self.room_remove_empty_dialog.is_none()
            && self.room_note_prompt_dialog.is_none()
            && self.memory_migration_dialog.is_none()
            && self.mcp_import_dialog.is_none()
            && self.mcp_remove_dialog.is_none()
            && self.schedule_delete_dialog.is_none()
            && !self.group_text_reference_active()
    }
    pub(super) fn library_url_save_button(
        &self,
        node: &LibraryNode,
        paint: Option<&LibraryUrlPaintScope>,
        cx: &mut Context<Self>,
    ) -> Button {
        let painted = paint.and_then(|p| p.pin(self.dot_library_observed.as_ref()?, node));
        let enabled = paint.is_some_and(|p| p.enabled) && painted.is_some();
        let known = node.file_id.is_some();
        Button::new(SharedString::from(format!("lib-{}-save-{}", if known {"known"} else {"url"}, node.id)))
            .small().outline().icon(gpui_kit::assets::IconName::ArrowDown).w(rems(2.)).h(rems(2.))
            .accessibility_label(format!("Save {}library file {} ({})", if known {""} else {"URL-only "}, node.title,node.id))
            .tooltip(format!("Save {} ({}). Choose a new local file and review; nothing downloaded before confirmation.",node.title,node.id))
            .disabled(!enabled)
            .on_click(cx.listener(move |v, _, w, cx| {
                if let Some(scope) = painted.as_ref() {
                    v.choose_library_url_output(scope, w, cx);
                }
            }))
    }
    fn choose_library_url_output(
        &mut self,
        scope: &LibraryUrlScope,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.library_url_review_dialog.is_some()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || w.has_active_prompt()
            || !self.library_url_idle(scope.base.account.id)
            || !self.library_url_scope_current(scope)
        {
            return;
        }
        // The already observed node yields only a private exact capability,
        // never a URL or fetch. No output is pinned until the user chooses.
        let result = self
            .dot_library_observed
            .as_ref()
            .ok_or(Error::Conflict)
            .and_then(|roster| match scope.node.file_id.as_deref() {
                Some(file) => roster
                    .download_target(&scope.base.account, &scope.node.id, file)
                    .map(LibrarySaveTarget::Known),
                None => roster
                    .url_only_target(&scope.base.account, &scope.node.id)
                    .map(LibrarySaveTarget::UrlOnly),
            });
        let Ok(target) = result else {
            self.status = "Library node changed. Nothing downloaded.".into();
            cx.notify();
            return;
        };
        let Some(dirs) = directories::BaseDirs::new() else {
            self.status =
                "No local home directory for the system Save chooser. Nothing downloaded.".into();
            cx.notify();
            return;
        };
        let token = Id::new_v4();
        self.library_url_picker = Some(LibraryUrlPicker {
            token,
            scope: scope.clone(),
            target,
        });
        // Never expose an untrusted remote filename to the system chooser.
        let response = cx.prompt_for_new_path(dirs.home_dir(), Some("library-file"));
        self.status = "Choose a new local output. Nothing downloaded yet.".into();
        cx.notify();
        cx.spawn_in(w, async move |weak, cx| {
            let result = match response.await {
                Ok(Ok(path)) => Ok(path),
                _ => Err(()),
            };
            let _ = weak.update_in(cx, |v, w, cx| {
                v.finish_library_url_choice(token, result, w, cx)
            });
        })
        .detach();
    }
    fn finish_library_url_choice(
        &mut self,
        token: Id,
        result: std::result::Result<Option<std::path::PathBuf>, ()>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self
            .library_url_picker
            .as_ref()
            .is_some_and(|picker| picker.token == token)
        {
            return;
        }
        let picker = self.library_url_picker.take().unwrap();
        if self.library_url_review_dialog.is_some()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || w.has_active_prompt()
            || !self.library_url_idle(picker.scope.base.account.id)
            || !self.library_url_scope_current(&picker.scope)
        {
            self.status = "Library Save chooser target changed. Nothing downloaded.".into();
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
        // Metadata-only local pin; this does not create a file.
        let Ok(destination) = PinnedOutput::prepare(&path) else {
            self.status = "Choose a new, unused local file. Nothing downloaded.".into();
            cx.notify();
            return;
        };
        self.show_library_url_review(picker.scope, picker.target, destination, w, cx);
    }
    fn show_library_url_review(
        &mut self,
        scope: LibraryUrlScope,
        target: LibrarySaveTarget,
        destination: PinnedOutput,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let review_id = Id::new_v4();
        let weak = cx.weak_entity();
        let previous_focus = w.focused(cx);
        let opening = std::rc::Rc::new(std::cell::Cell::new(None));
        let close_id = opening.clone();
        let handle=w.open_dialog(cx,move|dialog,window,app|{
            let Some(handle)=close_id.get() else{return dialog;};let Some(entity)=weak.upgrade() else{return dialog;};let v=entity.read(app);
            let Some(d)=v.library_url_review_dialog.as_ref().filter(|d|d.handle==handle&&d.review_id==review_id) else{return dialog;};
            let current=v.library_url_review_current(d);
            let title=d.scope.node.title.clone();let node_id=d.scope.node.id.clone();let account=d.scope.base.account.name.clone();
            let workspace=d.scope.base.account.dot_account_id.as_deref().unwrap_or("Credential default (not inferred)").to_owned();
            let path=d.destination.path().to_string_lossy().into_owned();
            let detail=match d.scope.node.file_id.as_deref() {
                Some(file)=>format!("Exact library node: {node_id} • File: {file}"),
                None=>format!("Exact library node: {node_id} • URL-only file"),
            };
            let review_text=match (&d.target,d.scope.base.owner) {
                (LibrarySaveTarget::Known(_),RoomOwner::Direct)=>"Confirm a fresh account Library lookup, exact file metadata and one bounded download. A supported local preview may be offered only after saving. No automatic open or overwrite. Leaving this scope cancels the save.",
                (LibrarySaveTarget::Known(_),RoomOwner::Group(_))=>"Confirm a fresh account Library lookup, exact file metadata and one bounded download. Group management is save-only; no preview or overwrite. Leaving this scope cancels the save.",
                (LibrarySaveTarget::UrlOnly(_),_)=>"Confirm one fresh account library lookup and one bounded storage download. The reviewed node has no server file ID; save-only, no automatic preview or overwrite. Leaving this scope cancels the save.",
            };
            let cancel=weak.clone();let confirm=weak.clone();let closed=weak.clone();
            dialog.title("Review library file save").width(window.rem_size()*34.).overlay_closable(false)
                .child(v_flex().id("library-url-save-dialog").gap_2().test_support()
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(div().text_xs().child(detail))
                    .child(div().text_xs().child(format!("Account: {account} • Workspace: {workspace}")))
                    .child(div().text_sm().child("New output file"))
                    .child(div().id("library-url-output-review").max_h(rems(6.)).overflow_y_scroll().child(div().text_xs().whitespace_normal().child(path.clone().test_text(path))).test_support())
                    .child(div().text_sm().child(review_text))
                    .when(!current,|p|p.child(div().text_sm().child("Review changed or is unavailable. Cancel and reopen; nothing saved."))))
                .footer(h_flex().gap_2().flex_wrap()
                    .child(Button::new("library-url-save-cancel").label("Cancel").on_click(move|_,w,app|{let _=cancel.update(app,|v,cx|v.close_library_url_review(handle,review_id,w,cx));}))
                    .child(Button::new("library-url-save-confirm").primary().label("Download and save new file").disabled(!current).on_click(move|_,w,app|{let _=confirm.update(app,|v,cx|v.confirm_library_url_save(handle,review_id,w,cx));})))
                .on_close(move|_,_,app|{let _=closed.update(app,|v,cx|{if v.library_url_review_dialog.as_ref().is_some_and(|d|d.handle==handle&&d.review_id==review_id){v.library_url_review_dialog=None;cx.notify();}});})
        });
        opening.set(Some(handle));
        let Some(focus) = w.focused(cx).filter(|f| previous_focus.as_ref() != Some(f)) else {
            w.close_dialog_by_id(handle, cx);
            return;
        };
        self.library_url_review_dialog = Some(LibraryUrlReviewDialog {
            handle,
            review_id,
            scope,
            target,
            destination,
            focus,
        });
        cx.notify();
    }
    fn library_url_review_current(&self, d: &LibraryUrlReviewDialog) -> bool {
        self.library_url_idle(d.scope.base.account.id) && self.library_url_scope_current(&d.scope)
    }
    fn close_library_url_review(
        &mut self,
        handle: DialogId,
        review_id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .library_url_review_dialog
            .as_ref()
            .is_some_and(|d| d.handle == handle && d.review_id == review_id)
        {
            self.library_url_review_dialog = None;
            w.close_dialog_by_id(handle, cx);
            cx.notify();
        }
    }
    pub(super) fn cancel_library_url_scope(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.library_url_picker.take().is_some() {
            cx.notify();
        }
        if let Some((handle, review_id)) = self
            .library_url_review_dialog
            .as_ref()
            .map(|d| (d.handle, d.review_id))
        {
            self.close_library_url_review(handle, review_id, w, cx);
        }
        if let Some(worker) = self.library_url_worker.as_ref()
            && !worker.cancel.swap(true, Ordering::AcqRel)
        {
            cx.notify();
        }
    }
    pub(super) fn invalidate_library_url_scope(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        // Existing scoped overlay invalidation pattern: only react to an
        // actual lost owner/pane/credential, never notify unconditionally.
        if self
            .library_url_picker
            .as_ref()
            .is_some_and(|p| !self.library_url_scope_current(&p.scope))
        {
            self.library_url_picker = None;
            self.status = "Library Save chooser target changed. Nothing downloaded.".into();
            cx.notify();
        }
        if let Some((handle, id)) = self
            .library_url_review_dialog
            .as_ref()
            .filter(|d| !self.library_url_scope_current(&d.scope))
            .map(|d| (d.handle, d.review_id))
        {
            self.close_library_url_review(handle, id, w, cx);
        }
        if let Some(worker) = self.library_url_worker.as_ref()
            && !self.library_url_scope_current(&worker.scope)
            && !worker.cancel.swap(true, Ordering::AcqRel)
        {
            cx.notify();
        }
    }
    fn confirm_library_url_save(
        &mut self,
        handle: DialogId,
        review_id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(d) = self
            .library_url_review_dialog
            .as_ref()
            .filter(|d| d.handle == handle && d.review_id == review_id)
        else {
            return;
        };
        if !self.library_url_review_current(d)
            || !w.has_active_dialog(cx)
            || !d.focus.contains_focused(w, cx)
            || w.has_active_sheet(cx)
            || w.has_active_prompt()
        {
            return;
        }
        let id = d.scope.base.account.id;
        let Ok(pin) =
            WorkerRoutePin::capture(&self.data, &self.credentials, id, RouteUse::Management)
        else {
            return;
        };
        let Ok(Some(secret)) = pin.credential(&self.data, &self.credentials) else {
            return;
        };
        let d = self.library_url_review_dialog.take().unwrap();
        w.close_dialog_by_id(handle, cx);
        let scope = d.scope;
        let destination = d.destination;
        let target = d.target;
        let media_scope = match (&target, scope.base.owner) {
            (LibrarySaveTarget::Known(target), RoomOwner::Direct) => target
                .capture_media_scope(&self.data, &self.credentials)
                .ok(),
            _ => None,
        };
        if matches!(&target, LibrarySaveTarget::Known(_)) {
            self.dot_saved_preview = None;
        }
        let flag = pin.cancellation();
        self.busy.insert(id, flag.clone());
        self.library_url_worker = Some(LibraryUrlWorker {
            review_id,
            scope: scope.clone(),
            cancel: flag,
        });
        self.status = "Rechecking exact library node; downloading only after this review…".into();
        cx.notify();
        #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
        if let Some(bytes) = self.library_url_test_transport.as_ref() {
            let result = match &target {
                LibrarySaveTarget::Known(target) => {
                    conclave::dot::library_known_downloaded_for_desktop_fixture(
                        target,
                        bytes.clone(),
                    )
                    .map(|downloaded| {
                        LibrarySaveDownloaded::Known(Box::new(KnownLibraryDownload {
                            downloaded,
                            media_scope,
                        }))
                    })
                }
                LibrarySaveTarget::UrlOnly(target) => {
                    conclave::dot::library_url_only_downloaded_for_desktop_fixture(
                        target,
                        bytes.clone(),
                    )
                    .map(LibrarySaveDownloaded::UrlOnly)
                }
            };
            self.library_url_test_pending = Some(LibraryUrlTestCompletion {
                pin,
                scope,
                review_id,
                destination,
                result,
            });
            return;
        }
        // Detached worker only retrieves bytes; never writes the output file.
        let task = cx.background_executor().spawn(async move {
            let result = pin.adapter().and_then(|adapter| match target {
                LibrarySaveTarget::Known(target) => adapter
                    .dot_download(
                        pin.account(),
                        Some(secret.as_str()),
                        &target,
                        &pin.cancellation(),
                    )
                    .map(|downloaded| {
                        LibrarySaveDownloaded::Known(Box::new(KnownLibraryDownload {
                            downloaded,
                            media_scope,
                        }))
                    }),
                LibrarySaveTarget::UrlOnly(target) => adapter
                    .dot_download_library_url_only(
                        pin.account(),
                        Some(secret.as_str()),
                        &target,
                        &pin.cancellation(),
                    )
                    .map(LibrarySaveDownloaded::UrlOnly),
            });
            (pin, result)
        });
        cx.spawn(async move |weak, cx| {
            let (pin, result) = task.await;
            let _ = weak.update(cx, |v, cx| {
                v.finish_library_url_save(pin, scope, review_id, destination, result, cx)
            });
        })
        .detach();
    }
    fn finish_library_url_save(
        &mut self,
        pin: WorkerRoutePin,
        scope: LibraryUrlScope,
        review_id: Id,
        destination: PinnedOutput,
        result: conclave::Result<LibrarySaveDownloaded>,
        cx: &mut Context<Self>,
    ) {
        let id = scope.base.account.id;
        let same_worker = self.library_url_worker.as_ref().is_some_and(|worker| {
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
                self.library_url_worker = None;
            }
            if owns_lease || same_worker {
                cx.notify();
            }
            return;
        }
        let current = pin
            .require_current_callback(&self.data, &self.credentials, self.busy.get(&id))
            .is_ok()
            && self.library_url_scope_current(&scope);
        if current
            && let Some(status) = result
                .as_ref()
                .err()
                .and_then(|error| self.file_read_challenge_status(&pin, error))
        {
            self.busy.remove(&id);
            self.library_url_worker = None;
            self.status = status;
            cx.notify();
            return;
        }
        // The bounded exclusive local commit is serialized with this exact
        // current UI state; no detached worker can write after navigation,
        // credential replacement, or cancellation.
        self.status = if current {
            match result {
                Ok(LibrarySaveDownloaded::Known(known))
                    if scope.node.file_id.as_deref()
                        == Some(known.downloaded.receipt().file_id.as_str())
                        && known.downloaded.receipt().library_node_id.as_deref()
                            == Some(scope.node.id.as_str())
                        && known.downloaded.receipt().message_id.is_none() =>
                {
                    let KnownLibraryDownload {
                        downloaded,
                        media_scope,
                    } = *known;
                    let saved = if scope.base.owner == RoomOwner::Direct {
                        #[cfg(target_os = "linux")]
                        let saved =
                            save_with_media_candidate(&downloaded, &destination, media_scope);
                        #[cfg(not(target_os = "linux"))]
                        let saved = {
                            let _ = media_scope;
                            downloaded.save_pinned_with_preview(&destination)
                        };
                        saved
                    } else {
                        downloaded.save_pinned(&destination).map(|()| None)
                    };
                    match saved {
                        Ok(preview) => {
                            // Current exact callback and direct ownership are
                            // already proved. Scoped media must additionally
                            // match the current viewer before offering it.
                            #[cfg(target_os = "linux")]
                            let preview = preview.filter(|snapshot| match snapshot {
                                conclave::download_preview::SavedPreview::Audio(audio) => audio
                                    .matches_current(
                                        &self.data,
                                        &self.credentials,
                                        conclave::download_preview::SavedMediaPane::Library,
                                    ),
                                #[cfg(all(feature = "pdf-preview", target_arch = "x86_64"))]
                                conclave::download_preview::SavedPreview::Pdf(pdf) => pdf
                                    .matches_current(
                                        &self.data,
                                        &self.credentials,
                                        conclave::download_preview::SavedPdfPane::Library,
                                    ),
                                _ => true,
                            });
                            self.dot_saved_preview = preview.map(|snapshot| {
                                DotSavedPreview::new(scope.base.account.clone(), snapshot)
                            });
                            format!(
                                "Saved new library file: {} bytes • SHA-256 {}",
                                downloaded.receipt().bytes,
                                downloaded.receipt().sha256
                            )
                        }
                        Err(e) => {
                            format!("Library file not saved: {e}. Destination was not overwritten.")
                        }
                    }
                }
                Ok(LibrarySaveDownloaded::UrlOnly(downloaded))
                    if scope.node.file_id.is_none()
                        && downloaded.receipt().library_node_id == scope.node.id =>
                {
                    match downloaded.save_pinned(&destination) {
                        Ok(()) => format!(
                            "Saved new URL-only library file: {} bytes • SHA-256 {}",
                            downloaded.receipt().bytes,
                            downloaded.receipt().sha256
                        ),
                        Err(e) => {
                            format!("Library file not saved: {e}. Destination was not overwritten.")
                        }
                    }
                }
                Ok(_) => "Library file identity changed. Nothing saved.".into(),
                Err(e) => format!("Library download not confirmed: {e}. Refresh the list."),
            }
        } else {
            "Library download cancelled or scope changed. Nothing saved.".into()
        };
        self.busy.remove(&id);
        self.library_url_worker = None;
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
    const SECRET: &str = "synthetic-local-library-fixture-key";
    const DATA: &[u8] = b"exact synthetic Library bytes\n";
    #[::core::prelude::v1::test]
    fn native_url_only_library_review_and_stale_save_fences() {
        run_exercise(false);
    }
    #[::core::prelude::v1::test]
    fn native_known_library_review_and_stale_save_fences() {
        run_exercise(true);
    }
    #[::core::prelude::v1::test]
    fn native_library_nodes_keep_exact_actions_in_roster_rows() {
        for (width, height) in [(1440., 900.), (1024., 768.)] {
            std::thread::Builder::new()
                .name("library-node-rows".into())
                .stack_size(64 * 1024 * 1024)
                .spawn(move || {
                    let mut cx = gpui_kit::TestAppContext::build(
                        gpui_kit::TestDispatcher::new(0),
                        Some("library-node-rows"),
                    );
                    exercise_node_rows(&mut cx, width, height);
                    cx.quit();
                    cx.run_until_parked();
                })
                .unwrap()
                .join()
                .unwrap();
        }
    }
    fn exercise_node_rows(cx: &mut gpui_kit::TestAppContext, width: f32, height: f32) {
        use serde_json::json;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut state = Snapshot::default();
        let mut account = Account::new(
            "Mixed Library fixture",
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
        store.save(&state).unwrap();
        let baseline = std::fs::read(&path).unwrap();
        // 25 items, duplicate visible titles, deliberately interleaved types.
        let mut rows = vec![
            json!({"node_id":"page_fixture","title":"Same title","node_type":"page"}),
            json!({"node_id":"known_fixture","file_id":"file_known_fixture","title":"Same title","node_type":"file"}),
        ];
        rows.push(json!({"node_id":"libfile_page_fixture","title":"Same title","node_type":"page","account_id":"fixture-workspace","download_url":"https://files.oaiusercontent.com/synthetic-only"}));
        for i in 0..21 {
            rows.push(json!({"node_id":format!("unknown_fixture_{i}"),"title":format!("Unknown {i}"),"node_type":"unknown"}));
        }
        rows.push(json!({"node_id":"libfile_row_fixture","title":"Same title","node_type":"file","account_id":"fixture-workspace","download_url":"https://files.oaiusercontent.com/synthetic-only"}));
        let roster = || {
            conclave::dot::delete_library_roster_for_desktop_fixture(
                &account,
                SECRET,
                &json!({"items":rows}),
            )
            .unwrap()
        };
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
        cx.update(gpui_kit::init);
        cx.update(|app| Theme::change(ThemeMode::Light, None, app));
        let opening = cx.update(move |app| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: size(px(width), px(height)),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                app,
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
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                // Never navigate with a credential. Any accidental confirm is
                // intercepted by existing synthetic transport seams.
                v.navigate(Selection::Account(id), w, cx);
                assert!(v.open_inspector_pane(id, DotPane::Library, w, cx));
                v.inspector = true;
                v.credentials.set(id, SECRET.into()).unwrap();
                v.dot_library_observed = Some(roster());
                v.library_url_test_transport = Some(DATA.to_vec());
                v.remote_preview_test_transport = Some(("text/plain".into(), DATA.to_vec()));
                v.dot_delete_fixture =
                    Some(super::super::dot_delete_ui::DeleteUiFixture::default());
                cx.notify();
            })
        })
        .unwrap();
        cx.run_until_parked();
        // Reach the nested stock scroll host, then use only pointer-wheel
        // input to place the desired button center inside both clip bounds.
        let reach = |w: &mut Window, button: &str, app: &mut App| {
            for _ in 0..40 {
                w.render_frame(app);
                let outer = w.find("workbench-scroll").bounds();
                let list = w.find("dot-library-nodes").bounds();
                let item = w.find(SharedString::from(button.to_owned()));
                let center = item.bounds().center();
                let top = outer.origin.y.max(px(0.));
                let bottom = (outer.origin.y + outer.size.height).min(w.viewport_size().height);
                let list_top = list.origin.y.max(top);
                let list_bottom = (list.origin.y + list.size.height).min(bottom);
                if item.visible() && center.y > list_top + px(2.) && center.y < list_bottom - px(2.)
                {
                    return;
                }
                if list.origin.y < top || list.origin.y + list.size.height > bottom {
                    let delta = ((top + bottom) / 2. - list.center().y).clamp(px(-150.), px(150.));
                    let position = point(outer.origin.x + px(2.), (top + bottom) / 2.);
                    let modifiers = w.modifiers();
                    w.dispatch_event(
                        MouseMoveEvent {
                            position,
                            pressed_button: None,
                            modifiers,
                        }
                        .to_platform_input(),
                        app,
                    );
                    w.dispatch_event(
                        ScrollEvent {
                            position,
                            delta: ScrollDelta::Pixels(point(px(0.), delta)),
                            modifiers,
                            ..Default::default()
                        }
                        .to_platform_input(),
                        app,
                    );
                } else {
                    let delta = (list.center().y - center.y).clamp(px(-220.), px(220.));
                    w.scroll(
                        "dot-library-nodes",
                        ScrollDelta::Pixels(point(px(0.), delta)),
                        app,
                    );
                }
            }
            panic!("Library row action center not reachable: {button}");
        };
        let assert_idle = |app: &App| {
            let v = view.read(app);
            assert!(
                v.library_url_picker.is_none()
                    && v.library_url_review_dialog.is_none()
                    && v.library_url_worker.is_none()
                    && v.library_url_test_pending.is_none()
            );
            assert!(
                v.remote_preview_review.is_none()
                    && v.remote_preview_worker.is_none()
                    && v.busy.is_empty()
            );
            assert!(v.dot_watch.is_none() && v.dot_live.is_none());
            assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
        };
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            let page = w.find("dot-library-node-page_fixture").bounds();
            let known = w.find("dot-library-node-known_fixture").bounds();
            let unknown = w.find("dot-library-node-unknown_fixture_0").bounds();
            let url = w.find("dot-library-node-libfile_row_fixture").bounds();
            assert!(
                page.origin.y < known.origin.y
                    && known.origin.y < unknown.origin.y
                    && unknown.origin.y < url.origin.y
            );
            assert!(w.try_find("dot-library-file-buttons").is_none());
            // Original-style flat rows: create form above one bounded list,
            // exact title/identity on the left and compact row actions on
            // the right, independent of available viewport width.
            let list = w.find("dot-library-nodes").bounds();
            let create = w.find("dot-page-preview").bounds();
            assert!(create.origin.y + create.size.height <= list.origin.y);
            assert!(list.size.height <= px(340.));
            assert_eq!(
                w.find("dot-library-read").label(),
                Some("Refresh account library")
            );
            let check_row = |row: &str, label: &str, actions: &[(&str, &str, bool)]| {
                let bounds = w
                    .find(SharedString::from(format!("dot-library-node-{row}")))
                    .bounds();
                let info = w.find(SharedString::from(format!("dot-library-node-info-{row}")));
                let left = info.bounds();
                assert_eq!(info.label(), Some(label));
                assert!(
                    bounds.size.height <= w.rem_size() * 3.5,
                    "flat row too tall: {row}, {bounds:?}"
                );
                assert!(
                    left.origin.x >= bounds.origin.x
                        && left.origin.x + left.size.width <= bounds.origin.x + bounds.size.width
                );
                let mut last = left.origin.x + left.size.width;
                for &(action, expected, icon) in actions {
                    let element = w.find(SharedString::from(action.to_owned()));
                    let hit = element.bounds();
                    assert_eq!(element.label(), Some(expected));
                    assert!(
                        hit.origin.x >= last
                            && hit.origin.x + hit.size.width
                                <= bounds.origin.x + bounds.size.width + px(0.5),
                        "overlap {row}/{action}: {left:?} {hit:?} {bounds:?}"
                    );
                    assert!(
                        hit.origin.y >= bounds.origin.y
                            && hit.origin.y + hit.size.height
                                <= bounds.origin.y + bounds.size.height + px(0.5)
                    );
                    if icon {
                        assert!(
                            hit.size.width >= w.rem_size() * 2. - px(0.5)
                                && hit.size.height >= w.rem_size() * 2. - px(0.5),
                            "compact icon hit target shrank: {action} {hit:?}"
                        );
                        assert!((hit.center().y - bounds.center().y).abs() <= px(1.));
                    }
                    last = hit.origin.x + hit.size.width;
                }
            };
            check_row(
                "page_fixture",
                "Same title • page • page_fixture",
                &[(
                    "review-delete-page-page_fixture",
                    "Review delete Same title (page_fixture)",
                    false,
                )],
            );
            check_row(
                "known_fixture",
                "Same title • file • known_fixture",
                &[
                    (
                        "library-file-preview-known_fixture",
                        "Review preview Same title (known_fixture)",
                        true,
                    ),
                    (
                        "lib-known-save-known_fixture",
                        "Save library file Same title (known_fixture)",
                        true,
                    ),
                ],
            );
            check_row(
                "libfile_page_fixture",
                "Same title • page • libfile_page_fixture",
                &[(
                    "review-delete-page-libfile_page_fixture",
                    "Review delete Same title (libfile_page_fixture)",
                    false,
                )],
            );
            check_row(
                "unknown_fixture_0",
                "Unknown 0 • unknown • unknown_fixture_0",
                &[],
            );
            check_row(
                "libfile_row_fixture",
                "Same title • file • libfile_row_fixture",
                &[
                    (
                        "library-url-preview-libfile_row_fixture",
                        "Review preview Same title (libfile_row_fixture)",
                        true,
                    ),
                    (
                        "lib-url-save-libfile_row_fixture",
                        "Save URL-only library file Same title (libfile_row_fixture)",
                        true,
                    ),
                ],
            );
            assert!(
                w.within("dot-library-node-libfile_page_fixture")
                    .try_find("review-delete-page-libfile_page_fixture")
                    .is_some()
            );
            assert!(
                w.within("dot-library-node-libfile_page_fixture")
                    .try_find("lib-url-save-libfile_page_fixture")
                    .is_none()
            );
            assert!(
                w.within("dot-library-node-page_fixture")
                    .try_find("review-delete-page-page_fixture")
                    .is_some()
            );
            assert!(
                w.within("dot-library-node-page_fixture")
                    .try_find("lib-known-save-known_fixture")
                    .is_none()
            );
            assert!(
                w.within("dot-library-node-known_fixture")
                    .try_find("lib-known-save-known_fixture")
                    .is_some()
            );
            assert!(
                w.within("dot-library-node-known_fixture")
                    .try_find("library-file-preview-known_fixture")
                    .is_some()
            );
            assert!(
                w.within("dot-library-node-libfile_row_fixture")
                    .try_find("lib-url-save-libfile_row_fixture")
                    .is_some()
            );
            assert!(
                w.within("dot-library-node-libfile_row_fixture")
                    .try_find("library-url-preview-libfile_row_fixture")
                    .is_some()
            );
            assert!(
                w.within("dot-library-node-unknown_fixture_0")
                    .try_find("review-delete-page-unknown_fixture_0")
                    .is_none()
            );
            assert_idle(app);
        })
        .unwrap();
        for (node, button, known) in [
            ("known_fixture", "lib-known-save-known_fixture", true),
            (
                "libfile_row_fixture",
                "lib-url-save-libfile_row_fixture",
                false,
            ),
        ] {
            let output = dir.path().join(format!("{node}.txt"));
            cx.update_window(window, |_, w, app| {
                reach(w, button, app);
                assert_ne!(
                    w.find(SharedString::from(button.to_owned())).disabled(),
                    Some(true)
                );
                w.within(SharedString::from(format!("dot-library-node-{node}")))
                    .click(SharedString::from(button.to_owned()), app);
                let v = view.read(app);
                assert_eq!(v.library_url_picker.as_ref().unwrap().scope.node.id, node);
                assert!(v.busy.is_empty() && v.library_url_test_pending.is_none());
            })
            .unwrap();
            cx.run_until_parked();
            assert!(cx.did_prompt_for_new_path());
            cx.simulate_new_path_selection(|_| Some(output.clone()));
            cx.run_until_parked();
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                assert!(w.find("library-url-save-dialog").visible());
                let v = view.read(app);
                let d = v.library_url_review_dialog.as_ref().unwrap();
                assert_eq!(d.scope.node.id, node);
                assert_eq!(d.scope.node.title, "Same title");
                assert_eq!(d.destination.path(), output.as_path());
                assert_eq!(matches!(&d.target, LibrarySaveTarget::Known(_)), known);
                assert!(
                    v.library_url_test_pending.is_none() && v.busy.is_empty() && !output.exists()
                );
                w.click("library-url-save-cancel", app);
            })
            .unwrap();
            cx.dispatcher
                .advance_clock(std::time::Duration::from_secs(1));
            cx.run_until_parked();
            cx.update(|app| assert_idle(app));
            assert!(!output.exists());
        }
        for (node, button, url_only) in [
            ("known_fixture", "library-file-preview-known_fixture", false),
            (
                "libfile_row_fixture",
                "library-url-preview-libfile_row_fixture",
                true,
            ),
        ] {
            cx.update_window(window, |_, w, app| {
                reach(w, button, app);
                assert_ne!(
                    w.find(SharedString::from(button.to_owned())).disabled(),
                    Some(true)
                );
                w.within(SharedString::from(format!("dot-library-node-{node}")))
                    .click(SharedString::from(button.to_owned()), app);
                let v = view.read(app);
                assert_eq!(v.library_preview_fixture_node(), Some((node, url_only)));
                assert!(v.remote_preview_worker.is_none() && v.busy.is_empty());
                w.render_frame(app);
                assert!(w.find("remote-preview-review").visible());
                w.click("remote-preview-cancel", app);
            })
            .unwrap();
            cx.dispatcher
                .advance_clock(std::time::Duration::from_secs(1));
            cx.run_until_parked();
            cx.update(|app| assert_idle(app));
        }
        // Exact old paint witness cannot authorize same IDs in a fresh roster.
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                let old = v
                    .library_url_scope(id, &v.dot_library_observed.as_ref().unwrap().items[1])
                    .unwrap();
                v.dot_library_observed = Some(roster());
                v.choose_library_url_output(&old, w, cx);
                assert!(v.library_url_picker.is_none());
                cx.notify();
            })
        })
        .unwrap();
        cx.run_until_parked();
        assert!(!cx.did_prompt_for_new_path());
        cx.update_window(window, |_, w, app| {
            let button = "review-delete-page-page_fixture";
            reach(w, button, app);
            w.within("dot-library-node-page_fixture").click(button, app);
            let v = view.read(app);
            assert_eq!(v.library_delete_fixture_target(), Some("page_fixture"));
            assert!(v.dot_delete_draft.is_none() && v.busy.contains_key(&id));
            assert!(v.dot_watch.is_none() && v.dot_live.is_none());
            assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
        })
        .unwrap();
    }
    fn run_exercise(known: bool) {
        std::thread::Builder::new()
            .name("library-url-save".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(move || {
                let dispatcher = gpui_kit::TestDispatcher::new(0);
                let mut cx = gpui_kit::TestAppContext::build(dispatcher, Some("library-url-save"));
                exercise(&mut cx, known);
                cx.run_until_parked();
                cx.quit();
                cx.run_until_parked();
            })
            .unwrap()
            .join()
            .unwrap();
    }
    fn exercise(cx: &mut gpui_kit::TestAppContext, known: bool) {
        let button = if known {
            "lib-known-save-known-fixture"
        } else {
            "lib-url-save-libfile_native_fixture"
        };
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut data = Snapshot::default();
        let mut a = Account::new(
            "Library account",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        a.set_dot_account_id("fixture-workspace").unwrap();
        let proxy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        proxy.set_nonblocking(true).unwrap();
        a.proxy = Some(format!("http://{}", proxy.local_addr().unwrap()));
        let id = a.id;
        let roster = |secret: &str| {
            if known {
                conclave::dot::delete_library_roster_for_desktop_fixture(&a,secret,&serde_json::json!({"items":[{"node_id":"known-fixture","file_id":"file_known_fixture","title":"Known fixture","node_type":"file"}]})).unwrap()
            } else {
                conclave::dot::library_url_only_roster_for_desktop_fixture(&a, secret).unwrap()
            }
        };
        data.add_account(a.clone()).unwrap();
        store.save(&data).unwrap();
        // No selected remote profile/room, hence no automatic direct watch.
        // Synthetic transport mode remains installed for EVERY confirmation.
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
        cx.update(gpui_kit::init);
        cx.update(|cx| Theme::change(ThemeMode::Light, None, cx));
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
                    let v = cx.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        cx.run_until_parked();
        let window = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        let select_library = |cx: &mut gpui_kit::TestAppContext| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                w.click(SharedString::from(format!("account-{id}")), app);
                if !view.read(app).details_visible() {
                    w.click("toggle-inspector", app);
                }
                w.render_frame(app);
                if w.try_find("dot-pane-Library").is_none() {
                    w.click("workbench-category-Pages", app);
                }
                crate::reveal_inspector_section(w, "dot-pane-Library", app);
                crate::open_inspector_section(w, "dot-pane-Library", app);
                assert!(view.read(app).dot_pane == DotPane::Library);
            })
            .unwrap();
            cx.run_until_parked();
        };
        let choose = |cx: &mut gpui_kit::TestAppContext| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                // A sliver-visible icon is insufficient for the real click:
                // stock test click uses its full bounds center. Keep that
                // center inside the actual inspector viewport after reflow.
                let mut reachable = false;
                for _ in 0..18 {
                    let target = w.find(button);
                    let center = target.bounds().center();
                    let pane = w.find("workbench-scroll").bounds();
                    let window = w.viewport_size();
                    if target.visible()
                        && center.x > pane.origin.x + px(2.)
                        && center.x < pane.origin.x + pane.size.width - px(2.)
                        && center.y > pane.origin.y + px(2.)
                        && center.y < pane.origin.y + pane.size.height - px(2.)
                        && center.x > px(2.)
                        && center.x < window.width - px(2.)
                        && center.y > px(2.)
                        && center.y < window.height - px(2.)
                    {
                        reachable = true;
                        break;
                    }
                    w.scroll(
                        "workbench-scroll",
                        ScrollDelta::Pixels(point(px(0.), pane.center().y - center.y)),
                        app,
                    );
                    w.render_frame(app);
                }
                assert!(
                    reachable,
                    "real Library Save pointer unreachable: {:?}, pane {:?}",
                    w.find(button).bounds(),
                    w.find("workbench-scroll").bounds()
                );
                assert_ne!(w.find(button).disabled(), Some(true));
                w.click(button, app);
                let v = view.read(app);
                assert!(
                    v.library_url_picker.is_some(),
                    "real Library Save click did not admit picker: {}",
                    v.status
                );
                assert!(
                    v.library_url_review_dialog.is_none()
                        && v.library_url_test_pending.is_none()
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
        let open = |cx: &mut gpui_kit::TestAppContext, path: &Path| {
            choose(cx);
            answer(cx, Some(path.to_owned()));
            assert!(!path.exists());
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                assert!(w.find("library-url-save-dialog").visible());
                assert!(w.find("library-url-output-review").visible());
                let d = view.read(app).library_url_review_dialog.as_ref().unwrap();
                assert_eq!(d.scope.base.account.id, id);
                assert_eq!(d.destination.path(), path);
                let v = view.read(app);
                assert!(
                    v.library_url_picker.is_none()
                        && v.library_url_worker.is_none()
                        && v.library_url_test_pending.is_none()
                        && v.busy.is_empty()
                );
                assert!(!path.exists());
                if known {
                    assert_eq!(d.scope.node.id,"known-fixture");
                    assert_eq!(d.scope.node.file_id.as_deref(),Some("file_known_fixture"));
                    assert!(matches!(&d.target,LibrarySaveTarget::Known(_)));
                } else {
                    assert_eq!(d.scope.node.id, "libfile_native_fixture");
                    assert!(matches!(&d.target,LibrarySaveTarget::UrlOnly(t) if t.node_id()=="libfile_native_fixture"));
                    assert!(d.scope.node.file_id.is_none());
                }
                assert_eq!(
                    d.scope.base.account.dot_account_id.as_deref(),
                    Some("fixture-workspace")
                );
                (d.handle, d.review_id)
            })
            .unwrap()
        };
        let motion = |cx: &mut gpui_kit::TestAppContext| {
            cx.dispatcher
                .advance_clock(std::time::Duration::from_secs(1));
            cx.run_until_parked();
        };
        let confirm = |cx: &mut gpui_kit::TestAppContext| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                assert!(w.find("library-url-save-confirm").visible());
                assert_ne!(w.find("library-url-save-confirm").disabled(), Some(true));
                w.click("library-url-save-confirm", app);
                let v = view.read(app);
                assert!(v.library_url_review_dialog.is_none());
                assert!(
                    v.library_url_test_pending.is_some()
                        && v.library_url_worker.is_some()
                        && v.busy.contains_key(&id)
                );
            })
            .unwrap();
            motion(cx);
        };
        let finish = |cx: &mut gpui_kit::TestAppContext| {
            cx.update_window(window, |_, _, app| {
                view.update(app, |v, cx| {
                    let pending = v.library_url_test_pending.take().unwrap();
                    v.finish_library_url_save(
                        pending.pin,
                        pending.scope,
                        pending.review_id,
                        pending.destination,
                        pending.result,
                        cx,
                    );
                });
            })
            .unwrap();
            cx.run_until_parked();
        };
        select_library(cx);
        cx.update(|app| {
            view.update(app, |v, cx| {
                v.credentials.set(id, SECRET.into()).unwrap();
                v.dot_library_observed = Some(roster(SECRET));
                v.library_url_test_transport = Some(DATA.to_vec());
                cx.notify();
            })
        });
        cx.run_until_parked();
        if !known {
            cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                use std::{hint::black_box, time::Instant};
                let original = v.data.clone();
                let original_roster = v.dot_library_observed.take().unwrap();
                let a = v.data.account(id).unwrap().clone();
                let full_roster = conclave::dot::library_url_only_roster_batch_for_desktop_fixture(&a, SECRET, 25).unwrap();
                v.dot_library_observed = Some(full_roster.clone());
                // Large valid workspace, but never start or render unrelated
                // bots; all credentials remain synthetic and only the
                // observed Library selection is evaluated in this callback.
                let mut members = Vec::new();
                for i in 1..512 {
                    let mut other = Account::new(&format!("fixture {i}"), Provider::Dot, Provider::Dot.default_url(), "").unwrap();
                    other.remote_profile = Some(format!("synthetic-profile-{i}"));
                    other.remote_room = Some(format!("synthetic-room-{i}"));
                    members.push(other.id);
                    v.data.add_account(other).unwrap();
                }
                for (i, chunk) in members.chunks(32).enumerate() {
                    v.data.rooms.push(conclave::Room::new(&format!("fixture group {i}"), chunk.to_vec(), conclave::RoomMode::Manual).unwrap());
                }
                v.data.validate().unwrap();
                let assert_scope = |v: &View| {
                    let roster = v.dot_library_observed.as_ref().unwrap();
                    let paint = v.library_url_paint_scope(id).unwrap();
                    assert_eq!(paint.enabled, v.library_url_review_dialog.is_none() && v.library_url_idle(id));
                    for node in &roster.items {
                        assert!(paint.pin(roster,node) == v.library_url_scope(id,node).ok());
                    }
                    let mut changed = roster.items[0].clone();
                    changed.title.push_str(" changed");
                    assert!(paint.pin(roster,&changed).is_none());
                    assert!(v.library_url_scope(id,&changed).is_err());
                    paint.pin(roster,&roster.items[0]).unwrap()
                };
                let old_scope = assert_scope(v);
                let roster = v.dot_library_observed.as_ref().unwrap();
                let direct = || roster.items.iter().map(|node| {
                    let pin = v.library_url_scope(id,node).ok();
                    let enabled = v.library_url_review_dialog.is_none() && v.library_url_idle(id) && pin.is_some();
                    (pin,enabled)
                }).collect::<Vec<_>>();
                let shared = || {
                    let paint = v.library_url_paint_scope(id).unwrap();
                    roster.items.iter().map(|node| {
                        let pin = paint.pin(roster,node);
                        let enabled = paint.enabled && pin.is_some();
                        (pin,enabled)
                    }).collect::<Vec<_>>()
                };
                assert!(direct() == shared());
                black_box(direct()); black_box(shared());
                fn sample<T>(f: &impl Fn() -> T) -> f64 {
                    let t=Instant::now();
                    for _ in 0..10 {black_box(f());}
                    t.elapsed().as_secs_f64()*1000.0/10.0
                }
                let mut before=Vec::new(); let mut after=Vec::new();
                for i in 0..7 {
                    if i%2==0 {before.push(sample(&direct));after.push(sample(&shared));}
                    else {after.push(sample(&shared));before.push(sample(&direct));}
                }
                before.sort_by(f64::total_cmp);after.sort_by(f64::total_cmp);
                eprintln!("Library Save exact View scope capture, 512 accounts/16 groups/25 nodes, ms per batch min/median/max {:.3}/{:.3}/{:.3} -> {:.3}/{:.3}/{:.3}",
                    before[0],before[3],before[6],after[0],after[3],after[6]);
                // Exact node match remains mandatory, including duplicate
                // logical rows in a tampered display roster.
                v.dot_library_observed.as_mut().unwrap().items.push(full_roster.items[0].clone());
                let roster=v.dot_library_observed.as_ref().unwrap();
                let paint=v.library_url_paint_scope(id).unwrap();
                assert!(paint.pin(roster,&roster.items[0]).is_none());
                assert!(v.library_url_scope(id,&roster.items[0]).is_err());
                v.dot_library_observed=Some(full_roster);
                // Fresh observation with identical display rows must
                // invalidate an old painted click before a chooser opens.
                v.dot_library_observed=Some(conclave::dot::library_url_only_roster_batch_for_desktop_fixture(&a, SECRET, 25).unwrap());
                assert!(!v.library_url_scope_current(&old_scope));
                v.choose_library_url_output(&old_scope,w,cx);
                assert!(v.library_url_picker.is_none());
                // Group management still binds the current exact member epoch.
                v.data.rooms.push(conclave::Room::new("Managed group",vec![id],conclave::RoomMode::Manual).unwrap());
                let group=v.data.rooms.last().unwrap().id;
                v.group_management=true;
                let grouped=assert_scope(v);
                assert_eq!(grouped.base.owner,RoomOwner::Group(group));
                assert_eq!(grouped.base.epoch,Some(v.data.rooms.last().unwrap().member_epoch(id).unwrap()));
                assert!(!v.library_url_scope_current(&old_scope));
                v.group_management=false;
                assert!(v.library_url_paint_scope(id).is_none());
                v.data=original;
                v.dot_library_observed=Some(original_roster);
                assert!(!v.library_url_scope_current(&grouped));
                cx.notify();
            });
        }).unwrap();
            cx.run_until_parked();
            assert!(!cx.did_prompt_for_new_path());
        }
        let first = dir.path().join("first-東京.bin");
        let other = dir.path().join("other.bin");
        let stale = dir.path().join("stale.bin");
        cx.update(|app| {
            let v = view.read(app);
            assert!(
                v.library_url_picker.is_none()
                    && v.library_url_review_dialog.is_none()
                    && v.library_url_worker.is_none()
                    && v.library_url_test_pending.is_none()
                    && v.busy.is_empty()
            );
        });
        assert!(!first.exists() && !other.exists() && !stale.exists());
        choose(cx);
        answer(cx, None);
        cx.update(|app| {
            let v = view.read(app);
            assert!(v.status.contains("cancelled") && v.library_url_review_dialog.is_none());
            assert!(
                v.library_url_picker.is_none()
                    && v.library_url_worker.is_none()
                    && v.library_url_test_pending.is_none()
                    && v.busy.is_empty()
            );
            assert!(!first.exists() && !other.exists() && !stale.exists());
        });
        // Test platform has no error injection: use exact completion seam
        // and then drain the original simulated native chooser response.
        choose(cx);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                let token = v.library_url_picker.as_ref().unwrap().token;
                v.finish_library_url_choice(token, Err(()), w, cx);
                assert!(v.status.contains("FileChooser support"));
            });
        })
        .unwrap();
        answer(cx, Some(stale.clone()));
        cx.update(|app| {
            let v = view.read(app);
            assert!(
                v.library_url_picker.is_none()
                    && v.library_url_review_dialog.is_none()
                    && v.library_url_worker.is_none()
                    && v.library_url_test_pending.is_none()
                    && v.busy.is_empty()
            );
        });
        assert!(!first.exists() && !other.exists() && !stale.exists());
        // A cancelled chooser's exact opening may not fill a replacement,
        // even when its source and destination are identical.
        choose(cx);
        let old_token = cx
            .update_window(window, |_, w, app| {
                view.update(app, |v, cx| {
                    let token = v.library_url_picker.as_ref().unwrap().token;
                    v.cancel_library_url_scope(w, cx);
                    token
                })
            })
            .unwrap();
        answer(cx, Some(stale.clone()));
        choose(cx);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                let replacement = v.library_url_picker.as_ref().unwrap().token;
                assert_ne!(replacement, old_token);
                v.finish_library_url_choice(old_token, Ok(Some(first.clone())), w, cx);
                assert_eq!(v.library_url_picker.as_ref().unwrap().token, replacement);
                assert!(v.library_url_review_dialog.is_none());
            });
        })
        .unwrap();
        answer(cx, None);
        // Pane ABA retires the exact old route before any output pin.
        choose(cx);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                assert!(v.open_inspector_pane(id, DotPane::Media, w, cx));
                assert!(v.open_inspector_pane(id, DotPane::Library, w, cx));
                cx.notify();
            });
        })
        .unwrap();
        answer(cx, Some(stale.clone()));
        cx.update(|app| {
            let v = view.read(app);
            assert!(v.library_url_review_dialog.is_none() && v.library_url_test_pending.is_none());
        });
        // The typed PathBuf still has the shared PinnedOutput's strict
        // absolute/UTF-8/control/filename validation.
        for invalid in [
            std::path::PathBuf::from("relative.txt"),
            dir.path().join("bad\nname"),
        ] {
            choose(cx);
            answer(cx, Some(invalid));
            cx.update(|app| {
                let v = view.read(app);
                assert!(
                    v.library_url_review_dialog.is_none()
                        && v.library_url_test_pending.is_none()
                        && v.busy.is_empty()
                );
            });
        }
        // Same account/node metadata in a replacement observation is not the
        // painted source. Reject old chooser without touching the path.
        choose(cx);
        cx.update(|app| {
            view.update(app, |v, cx| {
                v.dot_library_observed = Some(roster(SECRET));
                cx.notify();
            });
        });
        cx.run_until_parked();
        answer(cx, Some(stale.clone()));
        cx.update(|app| {
            let v = view.read(app);
            assert!(
                v.library_url_picker.is_none()
                    && v.library_url_worker.is_none()
                    && v.library_url_test_pending.is_none()
                    && v.busy.is_empty()
            );
            assert!(!first.exists() && !other.exists() && !stale.exists());
            assert!(v.library_url_review_dialog.is_none() && v.busy.is_empty());
        });
        let old_review = open(cx, &first);
        cx.update_window(window, |_, w, app| {
            let v = view.read(app);
            let d = v.library_url_review_dialog.as_ref().unwrap();
            assert_eq!(
                d.scope.base.generation,
                v.credentials.generation(id).unwrap()
            );
            assert_eq!(d.destination.path(), first.as_path());
            assert!(!first.exists() && v.library_url_test_pending.is_none() && v.busy.is_empty());
            w.click("library-url-save-cancel", app);
            assert!(view.read(app).library_url_review_dialog.is_none());
        })
        .unwrap();
        motion(cx);
        let replacement = open(cx, &other);
        assert_ne!(replacement, old_review);
        cx.update_window(window, |_, w, app| {
            // A previously painted confirmation cannot take the new typed
            // destination, and even a current handle cannot act beneath
            // an unrelated modal.
            view.update(app, |v, cx| {
                v.confirm_library_url_save(old_review.0, old_review.1, w, cx)
            });
            let top = w.open_dialog(app, |dialog, _, _| {
                dialog.title("Synthetic covering dialog")
            });
            view.update(app, |v, cx| {
                v.confirm_library_url_save(replacement.0, replacement.1, w, cx)
            });
            let v = view.read(app);
            assert!(v.library_url_test_pending.is_none() && v.busy.is_empty());
            assert_eq!(
                v.library_url_review_dialog
                    .as_ref()
                    .unwrap()
                    .destination
                    .path(),
                other.as_path()
            );
            assert!(!first.exists() && !other.exists());
            w.close_dialog_by_id(top, app);
        })
        .unwrap();
        motion(cx);
        // Current review still works after cover dismissal; explicitly
        // cancel its own scope while the synthetic completion is held.
        confirm(cx);
        assert!(!other.exists());
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                v.cancel_library_url_scope(w, cx);
                assert!(
                    v.library_url_worker
                        .as_ref()
                        .unwrap()
                        .cancel
                        .load(Ordering::Acquire)
                );
                assert!(v.busy.contains_key(&id));
            });
        })
        .unwrap();
        finish(cx);
        assert!(!first.exists() && !other.exists());
        cx.update(|app| {
            let v = view.read(app);
            assert!(v.library_url_worker.is_none() && v.busy.is_empty());
        });
        // The exact owned lease is not a replaceable map key.
        let _ = open(cx, &first);
        confirm(cx);
        let replacement = Arc::new(AtomicBool::new(false));
        cx.update(|app| {
            view.update(app, |v, cx| {
                v.busy.insert(id, replacement.clone());
                cx.notify();
            })
        });
        finish(cx);
        assert!(!first.exists());
        cx.update(|app| {
            view.update(app, |v, cx| {
                assert!(Arc::ptr_eq(v.busy.get(&id).unwrap(), &replacement));
                v.busy.remove(&id);
                cx.notify();
            })
        });
        // Navigate away and back with the same account/path before the fake
        // completion; the exact prior worker remains cancelled.
        let _ = open(cx, &first);
        confirm(cx);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| v.navigate(Selection::Workspace, w, cx));
            assert!(view.read(app).selection == Selection::Workspace);
        })
        .unwrap();
        select_library(cx);
        finish(cx);
        assert!(!first.exists());
        // Exact credential generation and current node metadata are both
        // rechecked at completion, even with the same local account UUID.
        let _ = open(cx, &first);
        confirm(cx);
        cx.update(|app| {
            view.update(app, |v, cx| {
                v.credentials
                    .set(id, "replacement synthetic key".into())
                    .unwrap();
                v.dot_library_observed = Some(roster("replacement synthetic key"));
                cx.notify();
            })
        });
        cx.run_until_parked();
        finish(cx);
        assert!(!first.exists());
        let _ = open(cx, &first);
        confirm(cx);
        cx.update(|app| {
            view.update(app, |v, cx| {
                v.dot_library_observed.as_mut().unwrap().items[0].title =
                    "Changed fixture metadata".into();
                cx.notify();
            })
        });
        cx.run_until_parked();
        finish(cx);
        assert!(!first.exists());
        cx.update(|app| {
            view.update(app, |v, cx| {
                v.dot_library_observed = Some(roster("replacement synthetic key"));
                cx.notify();
            })
        });
        cx.run_until_parked();
        // Existing output is rejected at review, not overwritten by a send.
        std::fs::write(&other, b"existing sentinel").unwrap();
        choose(cx);
        answer(cx, Some(other.clone()));
        cx.update(|app| {
            let v = view.read(app);
            assert!(
                v.library_url_review_dialog.is_none()
                    && v.library_url_test_pending.is_none()
                    && v.busy.is_empty()
            );
            assert!(v.status.contains("unused local file"));
        });
        assert_eq!(std::fs::read(&other).unwrap(), b"existing sentinel");
        // Parent replacement after the exact review cannot write through a
        // fresh pathname or the originally pinned descriptor.
        let parent = dir.path().join("approved-parent");
        let moved = dir.path().join("old-parent");
        std::fs::create_dir(&parent).unwrap();
        let child = parent.join("report.bin");
        let _ = open(cx, &child);
        confirm(cx);
        std::fs::rename(&parent, &moved).unwrap();
        std::fs::create_dir(&parent).unwrap();
        finish(cx);
        assert!(!child.exists() && !moved.join("report.bin").exists());
        // Successful explicit current completion saves the exact test bytes
        // only after the exact worker/lease/typed destination callback checks.
        let _ = open(cx, &first);
        confirm(cx);
        assert!(!first.exists());
        finish(cx);
        assert_eq!(std::fs::read(&first).unwrap(), DATA);
        assert!(!stale.exists());
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(
            std::fs::metadata(&first).unwrap().permissions().mode() & 0o777,
            0o600
        );
        cx.update(|app| {
            let v = view.read(app);
            assert!(v.library_url_worker.is_none() && v.busy.is_empty());
            if known {
                assert!(v.status.contains("Saved new library file"));
                assert!(matches!(v.dot_saved_preview.as_ref().map(|p|&p.snapshot),Some(conclave::download_preview::SavedPreview::Text(t)) if t.text().as_bytes()==DATA && t.path()==Some(first.as_path())));
            } else {
                assert!(v.status.contains("Saved new URL-only library file"));
                assert!(v.dot_saved_preview.is_none());
            }
        });
        for mode in 0..3 {
            let destination = dir.path().join(format!("challenge-{mode}.bin"));
            let _ = open(cx, &destination);
            confirm(cx);
            cx.update(|app| {
                view.update(app, |v, cx| {
                    let pending = v.library_url_test_pending.take().unwrap();
                    let before = std::fs::read(v.store.path()).unwrap();
                    if mode == 1 {
                        pending.pin.cancellation().store(true, Ordering::Release);
                    }
                    v.finish_library_url_save(
                        pending.pin,
                        pending.scope,
                        pending.review_id,
                        pending.destination,
                        Err(if mode == 0 {
                            Error::Http(403)
                        } else {
                            Error::DotChallenge
                        }),
                        cx,
                    );
                    assert!(
                        v.library_url_worker.is_none()
                            && v.busy.is_empty()
                            && !destination.exists()
                    );
                    assert_eq!(v.dot_challenge_holds.blocks_automatic(id), mode == 2);
                    assert!(!v.dot_challenge_holds.schedule_pause_pending(id));
                    assert_eq!(std::fs::read(v.store.path()).unwrap(), before);
                    if mode == 2 {
                        assert!(v.status.contains("nothing saved or displayed"));
                    }
                })
            });
            motion(cx);
        }
        if known {
            let grouped = dir.path().join("grouped.bin");
            cx.update_window(window, |_, w, app| {
                view.update(app, |v, cx| {
                    v.data.rooms.push(
                        conclave::Room::new("Managed group", vec![id], conclave::RoomMode::Manual)
                            .unwrap(),
                    );
                    v.data.validate().unwrap();
                    v.group_management = true;
                    let node = v.dot_library_observed.as_ref().unwrap().items[0].clone();
                    let scope = v.library_url_scope(id, &node).unwrap();
                    assert!(matches!(scope.base.owner, RoomOwner::Group(_)));
                    v.choose_library_url_output(&scope, w, cx);
                    assert!(v.library_url_picker.is_some());
                });
            })
            .unwrap();
            cx.run_until_parked();
            assert!(cx.did_prompt_for_new_path());
            answer(cx, Some(grouped.clone()));
            assert!(!grouped.exists());
            cx.update(|app| {
                let v = view.read(app);
                assert!(
                    v.library_url_review_dialog.is_some()
                        && v.library_url_test_pending.is_none()
                        && v.busy.is_empty()
                );
            });
            confirm(cx);
            assert!(!grouped.exists());
            finish(cx);
            assert_eq!(std::fs::read(grouped).unwrap(), DATA);
            cx.update(|app| {
                let v = view.read(app);
                assert!(
                    v.dot_saved_preview.is_none()
                        && v.library_url_worker.is_none()
                        && v.busy.is_empty()
                );
            });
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
