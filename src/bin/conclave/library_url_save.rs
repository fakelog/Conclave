//! Explicit reviewed save-only URL-based Library node. No arbitrary URLs,
//! fabricated file_id, hidden downloads, or stale worker output writes.
use super::*;
use conclave::{
    active_route::{RouteUse, WorkerRoutePin},
    dot::{LibraryNode, LibraryUrlOnlyDownloaded, LibraryUrlOnlyTarget},
    export::PinnedOutput,
    room_ownership::RoomOwner,
};
use gpui_kit::component::{WindowExt as _, dialog::DialogId};

#[derive(Clone, PartialEq, Eq)]
struct LibraryUrlScope {
    account: Account,
    generation: Id,
    owner: RoomOwner,
    epoch: Option<conclave::MemberEpoch>,
    management: bool,
    node: LibraryNode,
    raw_path: SharedString,
}
pub(super) struct LibraryUrlReviewDialog {
    handle: DialogId,
    review_id: Id,
    scope: LibraryUrlScope,
    target: LibraryUrlOnlyTarget,
    destination: PinnedOutput,
    invalidated: bool,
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
    result: conclave::Result<LibraryUrlOnlyDownloaded>,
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
    fn library_url_scope(
        &self,
        id: Id,
        node: &LibraryNode,
        cx: &App,
    ) -> conclave::Result<LibraryUrlScope> {
        if !self.library_url_route(id) || !node.url_only_downloadable || node.file_id.is_some() {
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
        let roster = self
            .dot_library_observed
            .as_ref()
            .filter(|r| r.matches(account))
            .ok_or(Error::Conflict)?;
        let mut rows = roster.items.iter().filter(|r| r.id == node.id);
        if rows.next() != Some(node) || rows.next().is_some() {
            return Err(Error::Conflict);
        }
        let raw_path = self.dot_download_path.read(cx).value();
        if raw_path.trim().is_empty() {
            return Err(Error::Invalid("new output path"));
        }
        Ok(LibraryUrlScope {
            account: account.clone(),
            generation,
            owner,
            epoch,
            management: self.group_management,
            node: node.clone(),
            raw_path,
        })
    }
    fn library_url_scope_current(&self, scope: &LibraryUrlScope, cx: &App) -> bool {
        self.library_url_scope(scope.account.id, &scope.node, cx)
            .is_ok_and(|fresh| fresh == *scope)
    }
    fn library_url_idle(&self, id: Id) -> bool {
        self.library_url_worker.is_none()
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
        id: Id,
        node: &LibraryNode,
        cx: &mut Context<Self>,
    ) -> Button {
        let enabled = self.library_url_review_dialog.is_none()
            && self.library_url_idle(id)
            && self.library_url_scope(id, node, cx).is_ok();
        let painted = node.clone();
        Button::new(SharedString::from(format!("lib-url-save-{}", node.id)))
            .label(format!("Review save {}", node.title))
            .accessibility_label(format!("Review URL-only library file {}", node.title))
            .tooltip("Review exact node and new output path before a fresh authenticated download")
            .disabled(!enabled)
            .on_click(
                cx.listener(move |v, _, w, cx| v.open_library_url_review(id, &painted, w, cx)),
            )
    }
    fn open_library_url_review(
        &mut self,
        id: Id,
        node: &LibraryNode,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.library_url_review_dialog.is_some()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || !self.library_url_idle(id)
        {
            return;
        }
        let result =
            (|| -> conclave::Result<(LibraryUrlScope, LibraryUrlOnlyTarget, PinnedOutput)> {
                let scope = self.library_url_scope(id, node, cx)?;
                let roster = self.dot_library_observed.as_ref().ok_or(Error::Conflict)?;
                let target = roster.url_only_target(&scope.account, &scope.node.id)?;
                let destination =
                    PinnedOutput::prepare(std::path::Path::new(scope.raw_path.trim()))?;
                Ok((scope, target, destination))
            })();
        let (scope, target, destination) = match result {
            Ok(r) => r,
            Err(e) => {
                self.status = format!("Library save review unavailable: {e}.");
                cx.notify();
                return;
            }
        };
        let review_id = Id::new_v4();
        let weak = cx.weak_entity();
        let opening = std::rc::Rc::new(std::cell::Cell::new(None));
        let close_id = opening.clone();
        let handle=w.open_dialog(cx,move|dialog,window,app|{
            let Some(handle)=close_id.get() else{return dialog;};let Some(entity)=weak.upgrade() else{return dialog;};let v=entity.read(app);
            let Some(d)=v.library_url_review_dialog.as_ref().filter(|d|d.handle==handle&&d.review_id==review_id) else{return dialog;};
            let current=v.library_url_review_current(d,app);
            let title=d.scope.node.title.clone();let node_id=d.scope.node.id.clone();let account=d.scope.account.name.clone();
            let workspace=d.scope.account.dot_account_id.as_deref().unwrap_or("Credential default (not inferred)").to_owned();
            let path=d.destination.path().to_string_lossy().into_owned();
            let cancel=weak.clone();let confirm=weak.clone();let closed=weak.clone();
            dialog.title("Review library file save").width(window.rem_size()*34.).overlay_closable(false)
                .child(v_flex().id("library-url-save-dialog").gap_2().test_support()
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(div().text_xs().child(format!("Exact library node: {node_id} • file")))
                    .child(div().text_xs().child(format!("Account: {account} • Workspace: {workspace}")))
                    .child(div().text_sm().child("New output file"))
                    .child(div().id("library-url-output-review").max_h(rems(6.)).overflow_y_scroll().child(div().text_xs().whitespace_normal().child(path.clone().test_text(path))).test_support())
                    .child(div().text_sm().child("Confirm one fresh account library lookup and one bounded storage download. The reviewed node has no server file ID; save-only, no automatic preview or overwrite. Leaving this scope cancels the save."))
                    .when(!current,|p|p.child(div().text_sm().child("Review changed or is unavailable. Cancel and reopen; nothing saved."))))
                .footer(h_flex().gap_2().flex_wrap()
                    .child(Button::new("library-url-save-cancel").label("Cancel").on_click(move|_,w,app|{let _=cancel.update(app,|v,cx|v.close_library_url_review(handle,review_id,w,cx));}))
                    .child(Button::new("library-url-save-confirm").primary().label("Download and save new file").disabled(!current).on_click(move|_,w,app|{let _=confirm.update(app,|v,cx|v.confirm_library_url_save(handle,review_id,w,cx));})))
                .on_close(move|_,_,app|{let _=closed.update(app,|v,cx|{if v.library_url_review_dialog.as_ref().is_some_and(|d|d.handle==handle&&d.review_id==review_id){v.library_url_review_dialog=None;cx.notify();}});})
        });
        opening.set(Some(handle));
        self.library_url_review_dialog = Some(LibraryUrlReviewDialog {
            handle,
            review_id,
            scope,
            target,
            destination,
            invalidated: false,
        });
        cx.notify();
    }
    fn library_url_review_current(&self, d: &LibraryUrlReviewDialog, cx: &App) -> bool {
        !d.invalidated
            && self.library_url_idle(d.scope.account.id)
            && self.library_url_scope_current(&d.scope, cx)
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
    pub(super) fn invalidate_library_url_path(&mut self, cx: &App) {
        let raw = self.dot_download_path.read(cx).value();
        if let Some(d) = self.library_url_review_dialog.as_mut()
            && d.scope.raw_path != raw
        {
            d.invalidated = true;
        }
        if let Some(worker) = self.library_url_worker.as_ref()
            && worker.scope.raw_path != raw
        {
            worker.cancel.store(true, Ordering::Release);
        }
    }
    pub(super) fn invalidate_library_url_scope(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        // Existing scoped overlay invalidation pattern: only react to an
        // actual lost owner/pane/path/credential, never notify unconditionally.
        if let Some((handle, id)) = self
            .library_url_review_dialog
            .as_ref()
            .filter(|d| !self.library_url_scope_current(&d.scope, cx))
            .map(|d| (d.handle, d.review_id))
        {
            self.close_library_url_review(handle, id, w, cx);
        }
        if let Some(worker) = self.library_url_worker.as_ref()
            && !self.library_url_scope_current(&worker.scope, cx)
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
        if !self.library_url_review_current(d, cx) {
            return;
        }
        let id = d.scope.account.id;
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
            let result = conclave::dot::library_url_only_downloaded_for_desktop_fixture(
                &target,
                bytes.clone(),
            );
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
            let result = pin.adapter().and_then(|adapter| {
                adapter.dot_download_library_url_only(
                    pin.account(),
                    Some(secret.as_str()),
                    &target,
                    &pin.cancellation(),
                )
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
        result: conclave::Result<LibraryUrlOnlyDownloaded>,
        cx: &mut Context<Self>,
    ) {
        let id = scope.account.id;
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
            && self.library_url_scope_current(&scope, cx);
        // The bounded exclusive local commit is serialized with this exact
        // current UI state; no detached worker can write after navigation,
        // path edit, credential replacement, or cancellation.
        self.status = if current {
            match result {
                Ok(downloaded) if downloaded.receipt().library_node_id == scope.node.id => {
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
    const DATA: &[u8] = b"exact synthetic URL-only bytes\n";
    const BUTTON: &str = "lib-url-save-libfile_native_fixture";
    #[::core::prelude::v1::test]
    fn native_url_only_library_review_and_stale_save_fences() {
        std::thread::Builder::new()
            .name("library-url-save".into())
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
        let mut a = Account::new(
            "Library account",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        a.set_dot_account_id("fixture-workspace").unwrap();
        let id = a.id;
        data.add_account(a.clone()).unwrap();
        store.save(&data).unwrap();
        // No selected remote profile/room, hence no automatic direct watch.
        // Synthetic transport mode remains installed for EVERY confirmation.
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
        let select_library = |cx: &mut gpui_kit::HeadlessAppContext| {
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
        let open = |cx: &mut gpui_kit::HeadlessAppContext| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                crate::reveal_inspector_section(w, BUTTON, app);
                assert!(w.find(BUTTON).visible());
                assert_ne!(w.find(BUTTON).disabled(), Some(true));
                w.click(BUTTON, app);
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                assert!(w.find("library-url-save-dialog").visible());
                assert!(w.find("library-url-output-review").visible());
                let d = view.read(app).library_url_review_dialog.as_ref().unwrap();
                assert_eq!(d.scope.account.id, id);
                assert_eq!(d.scope.node.id, "libfile_native_fixture");
                assert_eq!(d.target.node_id(), "libfile_native_fixture");
                assert!(d.scope.node.file_id.is_none());
                assert_eq!(
                    d.scope.account.dot_account_id.as_deref(),
                    Some("fixture-workspace")
                );
                (d.handle, d.review_id)
            })
            .unwrap()
        };
        let motion = |cx: &mut gpui_kit::HeadlessAppContext| {
            cx.advance_clock(std::time::Duration::from_secs(1));
            cx.run_until_parked();
        };
        let confirm = |cx: &mut gpui_kit::HeadlessAppContext| {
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
        let finish = |cx: &mut gpui_kit::HeadlessAppContext| {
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
        select_library(&mut cx);
        cx.update(|app| {
            view.update(app, |v, cx| {
                v.credentials.set(id, SECRET.into()).unwrap();
                v.dot_library_observed = Some(
                    conclave::dot::library_url_only_roster_for_desktop_fixture(&a, SECRET).unwrap(),
                );
                v.library_url_test_transport = Some(DATA.to_vec());
                cx.notify();
            })
        });
        cx.run_until_parked();
        let first = dir.path().join("first.bin");
        let other = dir.path().join("other.bin");
        set_path(&mut cx, &first);
        let old_review = open(&mut cx);
        cx.update_window(window, |_, w, app| {
            let v = view.read(app);
            let d = v.library_url_review_dialog.as_ref().unwrap();
            assert_eq!(d.scope.generation, v.credentials.generation(id).unwrap());
            assert_eq!(d.destination.path(), first.as_path());
            assert!(!first.exists() && v.library_url_test_pending.is_none() && v.busy.is_empty());
            w.click("library-url-save-cancel", app);
            assert!(view.read(app).library_url_review_dialog.is_none());
        })
        .unwrap();
        motion(&mut cx);
        let stale_path = open(&mut cx);
        set_path(&mut cx, &other);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                v.confirm_library_url_save(stale_path.0, stale_path.1, w, cx)
            });
            let v = view.read(app);
            assert!(v.library_url_test_pending.is_none() && v.busy.is_empty());
            assert!(!first.exists() && !other.exists());
        })
        .unwrap();
        motion(&mut cx);
        set_path(&mut cx, &first);
        let fresh = open(&mut cx);
        assert_ne!(fresh.1, old_review.1);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                v.confirm_library_url_save(old_review.0, old_review.1, w, cx)
            });
            assert!(view.read(app).library_url_test_pending.is_none());
        })
        .unwrap();
        confirm(&mut cx);
        assert!(!first.exists());
        // Change then restore the input; cancellation remains sticky and the
        // original pinned path receives no bytes after a delayed completion.
        set_path(&mut cx, &other);
        set_path(&mut cx, &first);
        cx.update(|app| {
            let v = view.read(app);
            assert!(
                v.library_url_worker
                    .as_ref()
                    .unwrap()
                    .cancel
                    .load(Ordering::Acquire)
            );
            assert!(v.busy.contains_key(&id));
        });
        finish(&mut cx);
        assert!(!first.exists() && !other.exists());
        cx.update(|app| {
            let v = view.read(app);
            assert!(v.library_url_worker.is_none() && v.busy.is_empty());
        });
        // The exact owned lease is not a replaceable map key.
        let _ = open(&mut cx);
        confirm(&mut cx);
        let replacement = Arc::new(AtomicBool::new(false));
        cx.update(|app| {
            view.update(app, |v, cx| {
                v.busy.insert(id, replacement.clone());
                cx.notify();
            })
        });
        finish(&mut cx);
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
        let _ = open(&mut cx);
        confirm(&mut cx);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| v.navigate(Selection::Workspace, w, cx));
            assert!(view.read(app).selection == Selection::Workspace);
        })
        .unwrap();
        select_library(&mut cx);
        set_path(&mut cx, &first);
        finish(&mut cx);
        assert!(!first.exists());
        // Exact credential generation and current node metadata are both
        // rechecked at completion, even with the same local account UUID.
        let _ = open(&mut cx);
        confirm(&mut cx);
        cx.update(|app| {
            view.update(app, |v, cx| {
                v.credentials
                    .set(id, "replacement synthetic key".into())
                    .unwrap();
                v.dot_library_observed = Some(
                    conclave::dot::library_url_only_roster_for_desktop_fixture(
                        &a,
                        "replacement synthetic key",
                    )
                    .unwrap(),
                );
                cx.notify();
            })
        });
        cx.run_until_parked();
        finish(&mut cx);
        assert!(!first.exists());
        let _ = open(&mut cx);
        confirm(&mut cx);
        cx.update(|app| {
            view.update(app, |v, cx| {
                v.dot_library_observed.as_mut().unwrap().items[0].title =
                    "Changed fixture metadata".into();
                cx.notify();
            })
        });
        cx.run_until_parked();
        finish(&mut cx);
        assert!(!first.exists());
        cx.update(|app| {
            view.update(app, |v, cx| {
                v.dot_library_observed = Some(
                    conclave::dot::library_url_only_roster_for_desktop_fixture(
                        &a,
                        "replacement synthetic key",
                    )
                    .unwrap(),
                );
                cx.notify();
            })
        });
        cx.run_until_parked();
        // Existing output is rejected at review, not overwritten by a send.
        std::fs::write(&other, b"existing sentinel").unwrap();
        set_path(&mut cx, &other);
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            crate::reveal_inspector_section(w, BUTTON, app);
            w.click(BUTTON, app);
            assert!(view.read(app).library_url_review_dialog.is_none());
        })
        .unwrap();
        assert_eq!(std::fs::read(&other).unwrap(), b"existing sentinel");
        // Parent replacement after the exact review cannot write through a
        // fresh pathname or the originally pinned descriptor.
        let parent = dir.path().join("approved-parent");
        let moved = dir.path().join("old-parent");
        std::fs::create_dir(&parent).unwrap();
        let child = parent.join("report.bin");
        set_path(&mut cx, &child);
        let _ = open(&mut cx);
        confirm(&mut cx);
        std::fs::rename(&parent, &moved).unwrap();
        std::fs::create_dir(&parent).unwrap();
        finish(&mut cx);
        assert!(!child.exists() && !moved.join("report.bin").exists());
        // Successful explicit current completion saves the exact test bytes
        // only after the shared worker/lease/path callback checks.
        set_path(&mut cx, &first);
        let _ = open(&mut cx);
        confirm(&mut cx);
        assert!(!first.exists());
        finish(&mut cx);
        assert_eq!(std::fs::read(&first).unwrap(), DATA);
        cx.update(|app| {
            let v = view.read(app);
            assert!(v.library_url_worker.is_none() && v.busy.is_empty());
            assert!(v.status.contains("Saved new URL-only library file"));
            assert!(v.dot_saved_preview.is_none());
        });
    }
}
