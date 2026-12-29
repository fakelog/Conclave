//! Runtime half of a reviewed local Account lifecycle transition.
//! Rare workspace-wide CAS: do not archive/restore while an ambiguous
//! asynchronous operation or unsubmitted review/draft is alive.
use super::*;
use conclave::local_drafts::DraftTarget;

impl View {
    /// Called from the explicit Settings lifecycle review at open/confirm.
    /// No read, cancellation, credential mutation or network action. Runtime
    /// safety is stricter than durable eligibility and treats a cancelled
    /// flag as unfinished until its exact worker retires.
    pub(super) fn archive_runtime_scope(&self, id: Id, cx: &App) -> Option<BTreeSet<Id>> {
        if !self.app_settings_open
            || !self
                .data
                .account(id)
                .is_ok_and(|a| a.provider == Provider::Dot)
            || self.lifecycle_workers_pending(cx)
            || self.lifecycle_reviews_pending(cx)
        {
            return None;
        }
        let mut protected = BTreeSet::new();
        for kept in self.kept_drafts.entries() {
            match kept.pin().target() {
                DraftTarget::Direct(account) => {
                    protected.insert(account);
                }
                // A retained group pin is intentionally opaque (and may be
                // quarantined from a prior roster). Do not infer which
                // former member it contained. All accounts are protected
                // until the user resolves that local draft.
                DraftTarget::Group(_) => {
                    return None;
                }
            }
        }
        if self.schedule_target == Some(id)
            && (!self.schedule_name.read(cx).value().trim().is_empty()
                || !self.schedule_prompt.read(cx).value().trim().is_empty())
        {
            protected.insert(id);
        }
        Some(protected)
    }
    pub(super) fn account_lifecycle_runtime_idle(&self, id: Id, cx: &App) -> bool {
        self.archive_runtime_scope(id, cx)
            .is_some_and(|protected| !protected.contains(&id))
    }
    // This is intentionally a global idle boundary. Lifecycle commit uses a
    // whole-Snapshot CAS and success renews shared presentation epochs. Do
    // not disturb another account's in-flight callback or an unscoped job.
    fn lifecycle_workers_pending(&self, cx: &App) -> bool {
        self.vault_busy
            || !self.busy.is_empty()
            || !self.streaming.is_empty()
            || !self.approving.is_empty()
            || self.native.lifecycle_work_pending(cx)
            || self.dot_live.is_some()
            || self.dot_watch.is_some()
            || self.group_watch.is_some()
            || !self.dot_watch_leases.is_empty()
            || !self.group_observation_leases.is_empty()
            || !self.unsent_dispatches.is_empty()
            || self.other_profile_runtime_in_flight
            || self.other_profile_runtime_pending.is_some()
            || self.dot_primary_pending.is_some()
            || self.verified_memory_pending.is_some()
            || self.signed_files_lease.is_some()
            || self.reply_files_read.is_some()
            || self.reply_files_lease.is_some()
            || self.mixed_attachment_worker.is_some()
            || self.mixed_send_lease.is_some()
            || self.group_text_worker.is_some()
            || self.library_url_worker.is_some()
            || self.account_file_worker.is_some()
            || self.history_part_worker.is_some()
            || self.remote_preview_worker.is_some()
            || self.dot_picker_request.is_some()
            || self.history_save_picker.is_some()
            || self.saved_document_worker_active()
            || self.sealed_memory.lifecycle_work_pending(cx)
            || self.goal_editor.lifecycle_work_pending()
            || self.page_editor.lifecycle_work_pending()
            || self.profile_create_editor.lifecycle_work_pending()
            || self.selected_runtime_editor.lifecycle_work_pending()
            || self.search_busy
            || self.slack_posting
    }
    fn lifecycle_reviews_pending(&self, cx: &App) -> bool {
        // The lifecycle dialog itself is deliberately not part of this
        // predicate. Its caller independently checks the exact DialogId,
        // Settings scope/row/review and unrelated overlay at open/confirm.
        self.adding
            || self.add_dialog.is_some()
            || self.add_review.is_some()
            || self.room_creating
            || self.workbench_tool.is_some()
            || self.command_palette.is_some()
            || self.direct_reader.is_some()
            || self.saved_document.is_some()
            || self.metadata_dialog.is_some()
            || self.dot_batch_dialog.is_some()
            || self.rename_dialog.is_some()
            || self.clear_account_dialog.is_some()
            || self.remove_unused_dialog.is_some()
            || self.sections_dialog.is_some()
            || self.install_account_dialog.is_some()
            || self.room_caps_dialog.is_some()
            || self.room_rename_dialog.is_some()
            || self.room_move_dialog.is_some()
            || self.room_notes_dialog.is_some()
            || self.account_notes_dialog.is_some()
            || self.account_facts_dialog.is_some()
            || self.room_note_prompt_dialog.is_some()
            || self.room_remove_empty_dialog.is_some()
            || self.group_queue_removal_dialog.is_some()
            || self.group_queue_resume_dialog.is_some()
            || self.group_final_dialog.is_some()
            || self.group_forward.is_some()
            || self.group_text_dialog.is_some()
            || self
                .group_recipients
                .as_ref()
                .is_some_and(|r| !r.selected.is_empty())
            || self.selected_export_dialog.is_some()
            || self.artifact_final_review.is_some()
            || self.html_export_review.is_some()
            || self.json_export_review.is_some()
            || self.transcript_export.is_some()
            || self.prompt_editor_open
            || self.prompt_delete_review.is_some()
            || self.prompt_transfer.is_some()
            || self.schedule_create_review.is_some()
            || self.schedule_calendar.is_some()
            || self.schedule_edit.is_some()
            || self.schedule_timing_edit.is_some()
            || self.schedule_timing_review.is_some()
            || self.schedule_delete_dialog.is_some()
            || self.schedule_retarget_dialog.is_some()
            || self.paused_schedule_run_dialog.is_some()
            || self.memory_migration_dialog.is_some()
            || self.verified_memory_review.is_some()
            || self.dot_memory_source_review.is_some()
            || self.dot_memory_draft_origin.is_some()
            || self.dot_memory_save_review.is_some()
            || self.mcp_preview.is_some()
            || self.mcp_import_dialog.is_some()
            || self.mcp_remove_dialog.is_some()
            || self.signed_files_dialog.is_some()
            || self.reply_files_dialog.is_some()
            || self.mixed_attachment_dialog.is_some()
            || self.library_url_review_dialog.is_some()
            || self.account_file_picker.is_some()
            || self.account_file_review.is_some()
            || self.history_part_review.is_some()
            || self.group_preview_dialog.is_some()
            || self.remote_preview_review.is_some()
            || self.dot_delete_draft.is_some()
            || self.dot_create_draft.is_some()
            || self.dot_page_draft.is_some()
            || self.dot_goal_change.is_some()
            || self.dot_runtime_change.is_some()
            || self.other_profile_runtime_draft.is_some()
            || self.other_profile_runtime_ui_pin.is_some()
            || self.dot_outbox_review.is_some()
            || self.unsent_ui.lifecycle_review_pending()
            || self.quarantine_settings.lifecycle_review_pending()
            || self.app_settings_has_draft(cx)
            || self.attachment_draft_pending(cx)
            || self.restored_draft.is_some()
            || self.quick_brief.lifecycle_draft_pending(cx)
            || !self.secret.read(cx).value().trim().is_empty()
            || !self.add_secret.read(cx).value().trim().is_empty()
            || !self.vault_pass.read(cx).value().is_empty()
            || !self.dot_goal_draft.read(cx).value().trim().is_empty()
            || !self.dot_create_name.read(cx).value().trim().is_empty()
            || !self.dot_create_color.read(cx).value().trim().is_empty()
            || !self.dot_page_title.read(cx).value().trim().is_empty()
            || !self.dot_memory_edit_text.read(cx).value().trim().is_empty()
    }

    /// Call ONLY after successful atomic lifecycle Store commit while the
    /// reviewed Settings route remains idle. No provider operation, vault
    /// read/write or credential change; no retained history/draft deletion.
    pub(super) fn invalidate_account_lifecycle_runtime(
        &mut self,
        id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Archive and Restore both change the persistent lifecycle revision.
        // Renew UI generations as well; no pre-transition painted action,
        // editor selection or route review may return after an ABA cycle.
        self.app_settings_scope_generation = Id::new_v4();
        self.direct_scroll_generation = Id::new_v4();
        self.dot_starter_draft_revision = Id::new_v4();
        self.workspace_context_generation = Id::new_v4();
        self.group_forward_open_generation = Id::new_v4();
        self.invalidate_profile_switch_route();
        self.reset_older_history();
        self.clear_quarantine_settings();
        self.invalidate_schedule_authorization(w, cx);
        self.invalidate_picker_grant(Some(id));
        self.native.invalidate_all();
        self.quick_brief.invalidate_lifecycle_choices(w, cx);
        self.clear_primary_observation();
        self.clear_artifact_source();
        self.direct_search = None;
        self.direct_article_expanded.clear();
        self.virtual_direct = None;
        self.virtual_direct_request = None;
        self.search_open = None;
        self.search_results = Default::default();
        self.dots.remove(&id);
        self.roomless_dots.remove(&id);
        self.model_catalogs.remove(&id);
        self.workspace_quota.forget(id);
        if self
            .last_dot_history_read
            .as_ref()
            .is_some_and(|(a, _)| a.id == id)
        {
            self.last_dot_history_read = None;
        }
        if self
            .dot_threads_observed
            .as_ref()
            .is_some_and(|(a, _)| a.id == id)
        {
            self.dot_threads_observed = None;
        }
        if self
            .dot_goal_observed
            .as_ref()
            .is_some_and(|(a, _)| a.id == id)
        {
            self.dot_goal_observed = None;
        }
        if self
            .dot_usage_limits
            .as_ref()
            .is_some_and(|(a, _)| a.id == id)
        {
            self.dot_usage_limits = None;
        }
        if self
            .dot_usage_models
            .as_ref()
            .is_some_and(|(a, _)| a.id == id)
        {
            self.dot_usage_models = None;
        }
        if self
            .dot_library_observed
            .as_ref()
            .is_some_and(|roster| roster.account_id() == id)
        {
            self.dot_library_observed = None;
        }
        if self
            .dot_saved_preview
            .as_ref()
            .is_some_and(|saved| saved.target.id == id)
        {
            self.dot_saved_preview = None;
        }
        if self.schedule_target == Some(id) {
            self.schedule_target = None;
        }
        self.room_members.remove(&id);
        self.dot_auth_hints_open = false;
        // Do not call navigate/leave_app_settings. In particular, restoring
        // does not select the newly active account, start any observer or
        // install a credential. Underlying exact target is detached locally.
        if self.selection == Selection::Account(id) {
            self.selection = Selection::Workspace;
            self.group_management = false;
            self.dot_pane = DotPane::Chat;
            self.workbench_page = WorkbenchPage::Chat;
            self.workbench_section_closed = None;
            self.workspace_artifacts = false;
            self.room_history_member = None;
            self.unsent_ui = unsent::UnsentUi::default();
            self.dot_outbox_open = false;
            self.dot_outbox_offset = 0;
            self.dot_outbox_review = None;
        }
        self.reconcile_local_drafts();
        cx.notify();
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use conclave::{
        account_lifecycle::{LifecycleReview, LifecycleState},
        local_drafts::RoutePin,
    };
    use std::{cell::RefCell, rc::Rc};
    #[::core::prelude::v1::test]
    fn native_account_lifecycle_runtime_idle_dormancy_no_navigation_or_vault_mutation() {
        std::thread::Builder::new()
            .name("lifecycle-runtime".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                let dispatcher = gpui_kit::TestDispatcher::new(0);
                let mut cx = gpui_kit::TestAppContext::build(dispatcher, Some("lifecycle-runtime"));
                exercise(&mut cx);
                cx.run_until_parked();
                cx.quit();
                cx.run_until_parked();
            })
            .unwrap()
            .join()
            .unwrap();
    }
    fn exercise(cx: &mut gpui_kit::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let vault = dir.path().join("credentials.vault");
        let vault_bytes = b"opaque synthetic vault fixture";
        std::fs::write(&vault, vault_bytes).unwrap();
        let store = Store::new(path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut accounts = Vec::new();
        for name in ["Alpha", "Beta"] {
            let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("fixture-profile-{name}"));
            a.remote_room = Some(format!("fixture-room-{name}"));
            data.add_account(a.clone()).unwrap();
            accounts.push(a);
        }
        let a = accounts[0].clone();
        let b = accounts[1].clone();
        data.append(
            a.id,
            Message::new(
                Role::Assistant,
                "Retained answer".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
        store.save(&data).unwrap();
        let baseline = std::fs::read(&path).unwrap();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
        cx.update(gpui_kit::init);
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
                move |w, app| {
                    let view = app.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(view.clone());
                    view
                },
            )
        });
        cx.run_until_parked();
        let window = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                // Enter Settings BEFORE installing synthetic credentials.
                v.selection = Selection::Account(a.id);
                v.dot_pane = DotPane::Chat;
                v.open_app_settings(w, cx);
                assert!(v.app_settings_open);
                assert!(v.credentials.is_empty());
                v.credentials
                    .set(a.id, "synthetic-alpha-only".into())
                    .unwrap();
                v.credentials
                    .set(b.id, "synthetic-beta-only".into())
                    .unwrap();
                let alpha_gen = v.credentials.generation(a.id);
                let beta_gen = v.credentials.generation(b.id);
                assert!(v.account_lifecycle_runtime_idle(a.id, cx));
                // Draining and even orphaned lease records deny admission; no
                // cancellation flag is mistaken for worker completion.
                let cancelled = Arc::new(AtomicBool::new(true));
                v.busy.insert(b.id, cancelled.clone());
                assert!(v.archive_runtime_scope(a.id, cx).is_none());
                assert!(Arc::ptr_eq(v.busy.get(&b.id).unwrap(), &cancelled));
                v.busy.remove(&b.id);
                v.dot_watch_leases.insert(b.id, cancelled.clone());
                assert!(v.archive_runtime_scope(a.id, cx).is_none());
                v.dot_watch_leases.remove(&b.id);
                v.dot_watch = Some(DirectWatch {
                    watch: conclave::dot::Watch::new(&b, u64::MAX).unwrap(),
                    credential_generation: beta_gen.unwrap(),
                });
                assert!(v.archive_runtime_scope(a.id, cx).is_none());
                v.dot_watch = None;
                v.dot_picker_request = Some(Id::new_v4());
                assert!(v.archive_runtime_scope(a.id, cx).is_none());
                v.dot_picker_request = None;
                v.vault_busy = true;
                assert!(v.archive_runtime_scope(a.id, cx).is_none());
                v.vault_busy = false;
                v.composer
                    .update(cx, |input, cx| input.set_value("unsent text", w, cx));
                assert!(v.archive_runtime_scope(a.id, cx).is_none());
                assert_eq!(v.composer.read(cx).value().as_ref(), "unsent text");
                v.composer
                    .update(cx, |input, cx| input.set_value("", w, cx));

                // Opaque group retained draft blocks globally even if its
                // current members differ from the original roster. Preserve it.
                let prior_fixture = v.data.clone();
                let group = v
                    .data
                    .create_owned_room("Group fixture", vec![b.id], conclave::RoomMode::Manual)
                    .unwrap();
                let group_pin =
                    RoutePin::capture(&v.data, &v.credentials, DraftTarget::Group(group)).unwrap();
                let group_draft = v.kept_drafts.keep(group_pin, "kept group".into()).unwrap();
                v.data.remove_owned_member(group, b.id).unwrap();
                assert!(v.archive_runtime_scope(a.id, cx).is_none());
                assert_eq!(v.kept_drafts.entries()[0].text(), "kept group");
                v.kept_drafts.discard(group_draft).unwrap();
                v.data = prior_fixture;
                // Exact different Direct retained draft is not deleted or
                // weakened by archiving/restoring Alpha.
                let beta_pin =
                    RoutePin::capture(&v.data, &v.credentials, DraftTarget::Direct(b.id)).unwrap();
                let beta_draft = v
                    .kept_drafts
                    .keep(beta_pin, "keep Beta text".into())
                    .unwrap();
                let protected = v.archive_runtime_scope(a.id, cx).unwrap();
                assert_eq!(protected, BTreeSet::from([b.id]));
                assert!(v.account_lifecycle_runtime_idle(a.id, cx));
                assert!(!v.account_lifecycle_runtime_idle(b.id, cx));
                v.last_dot_history_read = Some((a.clone(), alpha_gen.unwrap()));
                v.dot_library_observed = Some(
                    conclave::dot::library_url_only_roster_for_desktop_fixture(
                        &a,
                        "synthetic-alpha-only",
                    )
                    .unwrap(),
                );
                v.dot_auth_hints_open = true;
                assert_eq!(std::fs::read(&path).unwrap(), baseline);
                let before = (
                    v.app_settings_scope_generation,
                    v.profile_switch_route_generation,
                    v.direct_scroll_generation,
                );
                let review = LifecycleReview::prepare(
                    &v.data,
                    &v.credentials,
                    a.id,
                    LifecycleState::Archived,
                    &protected,
                )
                .unwrap();
                let approval = review.id();
                v.store
                    .confirm_account_lifecycle(
                        &mut v.data,
                        &v.credentials,
                        review,
                        approval,
                        &protected,
                    )
                    .unwrap();
                v.invalidate_account_lifecycle_runtime(a.id, w, cx);
                assert!(v.data.is_account_archived(a.id));
                assert!(v.app_settings_open && v.selection == Selection::Workspace);
                assert_ne!(before.0, v.app_settings_scope_generation);
                assert_ne!(before.1, v.profile_switch_route_generation);
                assert_ne!(before.2, v.direct_scroll_generation);
                assert!(v.last_dot_history_read.is_none() && v.dot_library_observed.is_none());
                assert!(!v.dot_auth_hints_open);
                assert_eq!(v.credentials.generation(a.id), alpha_gen);
                assert_eq!(v.credentials.generation(b.id), beta_gen);
                assert_eq!(
                    v.credentials.get(a.id).unwrap().as_str(),
                    "synthetic-alpha-only"
                );
                assert_eq!(
                    v.credentials.get(b.id).unwrap().as_str(),
                    "synthetic-beta-only"
                );
                assert!(
                    v.data
                        .active_account(a.id, conclave::active_route::RouteUse::Management)
                        .is_err()
                );
                assert_eq!(v.data.messages(a.id)[0].text, "Retained answer");
                assert_eq!(v.kept_drafts.entries()[0].id(), beta_draft);
                assert_eq!(v.kept_drafts.entries()[0].text(), "keep Beta text");
                assert!(!v.kept_drafts.entries()[0].quarantined());
                assert_eq!(std::fs::read(&vault).unwrap(), vault_bytes);
                let protected = v.archive_runtime_scope(a.id, cx).unwrap();
                let after_archive = (
                    v.app_settings_scope_generation,
                    v.profile_switch_route_generation,
                );
                let restore = LifecycleReview::prepare(
                    &v.data,
                    &v.credentials,
                    a.id,
                    LifecycleState::Active,
                    &protected,
                )
                .unwrap();
                let approval = restore.id();
                v.store
                    .confirm_account_lifecycle(
                        &mut v.data,
                        &v.credentials,
                        restore,
                        approval,
                        &protected,
                    )
                    .unwrap();
                v.invalidate_account_lifecycle_runtime(a.id, w, cx);
                assert!(!v.data.is_account_archived(a.id));
                assert!(v.app_settings_open && v.selection == Selection::Workspace);
                assert_ne!(after_archive.0, v.app_settings_scope_generation);
                assert_ne!(after_archive.1, v.profile_switch_route_generation);
                assert!(
                    v.dot_watch.is_none()
                        && v.group_watch.is_none()
                        && v.dot_live.is_none()
                        && v.busy.is_empty()
                        && !v.native.has_jobs()
                );
                assert_eq!(v.credentials.generation(a.id), alpha_gen);
                assert_eq!(v.data.messages(a.id)[0].text, "Retained answer");
                assert_eq!(v.kept_drafts.entries()[0].text(), "keep Beta text");
                assert_eq!(std::fs::read(&vault).unwrap(), vault_bytes);
                // Remove synthetic credentials before returning to event loop.
                v.credentials = Credentials::default();
                cx.notify();
            })
        })
        .unwrap();
    }
}
