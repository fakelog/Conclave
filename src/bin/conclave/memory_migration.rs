//! Offline memory plans, separately reviewed root-goal restore, and local composer transfer. No automatic memory text send.
use super::*;
#[cfg(test)]
use conclave::dot_goal::GoalChange;
use conclave::{
    active_route::{RouteUse, WorkerRoutePin},
    dot_goal::GoalObservation,
    dot_memory_snapshot::{
        MemoryGoalMigrationReview, MemoryGoalRestoreReview, MemoryMigrationDestination,
        MemoryMigrationSource, MemoryMigrationSummary, MemoryTextDraftReview,
        MemoryTextMigrationReview, OfflineMemoryGoalPlan, OfflineMemoryTextPlan,
    },
};
use gpui_kit::component::{
    ActiveTheme, WindowExt as _,
    dialog::DialogId,
    form::{Field, Form},
    group_box::{GroupBox, GroupBoxVariants},
    radio::{Radio, RadioGroup},
};

pub(super) struct MemoryMigrationDialog {
    handle: DialogId,
    focus: FocusHandle,
    source: Id,
    source_path: String,
    source_approval: String,
    edited_sha256: String,
    pub(super) destination: Option<(Account, GoalObservation)>,
    goal_input: Entity<TextareaState>,
    before_preview: Entity<TextareaState>,
    text_preview: Entity<TextareaState>,
    pub(super) goal_review: Option<MemoryGoalMigrationReview>,
    pub(super) text_review: Option<MemoryTextMigrationReview>,
    pub(super) goal_plan: Option<OfflineMemoryGoalPlan>,
    pub(super) goal_restore_review: Option<MemoryGoalRestoreReview>,
    goal_restore_nonce: Id,
    goal_restore_lifecycle: Option<Option<Id>>,
    pub(super) text_plan: Option<OfflineMemoryTextPlan>,
    pub(super) text_transfer_review: Option<MemoryTextDraftReview>,
    goal_feedback: Option<(String, bool)>,
    text_feedback: Option<(String, bool)>,
}
struct GoalRestorePresentation {
    view: dot_challenge_hold::ManagementReadViewPin,
    source: Id,
    source_path: String,
    source_approval: String,
    edited_sha256: String,
}
impl GoalRestorePresentation {
    fn visible(&self, view: &View, w: &mut Window, cx: &mut Context<View>) -> bool {
        self.view.visible(view, self.source)
            && view.memory_migration_dialog.is_none()
            && view.direct_reader.is_none()
            && view.workbench_section_closed.is_none()
            && !w.has_active_dialog(cx)
            && !w.has_active_sheet(cx)
            && !w.has_active_prompt()
            && view.dot_memory_draft_origin.as_ref().is_some_and(|origin| {
                origin.matches(&view.data, self.source)
                    && origin.summary().approval_sha256 == self.source_approval
                    && origin.summary().source.to_str() == Some(self.source_path.as_str())
            })
            && view.dot_memory_source_path.read(cx).value().as_ref() == self.source_path
            && sha_text(&view.dot_memory_edit_text.read(cx).value()) == self.edited_sha256
    }
}
#[cfg(test)]
pub(super) type GoalRestoreFixture = Arc<
    dyn Fn(&Account, &GoalChange, &AtomicBool) -> conclave::Result<GoalObservation> + Send + Sync,
>;
fn sha_text(text: &str) -> String {
    ring::digest::digest(&ring::digest::SHA256, text.as_bytes())
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
impl View {
    fn migration_destination_reason(&self, source: Id, account: &Account) -> Option<&'static str> {
        if account.id == source || account.provider != Provider::Dot {
            return Some("Not a distinct Dot account");
        }
        if self
            .data
            .active_account_for(account, conclave::active_route::RouteUse::Direct)
            .is_err()
        {
            return Some("Direct account route unavailable");
        }
        if account.proxy.is_some() || account.dot_account_id.is_some() {
            return Some("Exact workspace/proxy goal route unsupported");
        }
        if !account
            .remote_profile
            .as_deref()
            .is_some_and(conclave::dot::valid_id)
            || !account
                .remote_room
                .as_deref()
                .is_some_and(conclave::dot::valid_id)
        {
            return Some("Select exact profile and room first");
        }
        if self.data.account(source).is_ok_and(|a| {
            a.remote_profile == account.remote_profile || a.remote_room == account.remote_room
        }) {
            return Some("Aliases source profile or room");
        }
        if self.proxy_locked(account.id) {
            return Some("Local work active");
        }
        if !self
            .dot_goal_observed
            .as_ref()
            .is_some_and(|(target, goal)| {
                target == account
                    && account.remote_profile.as_deref() == Some(goal.profile.as_str())
                    && account.remote_room.as_deref() == Some(goal.room.as_str())
                    && conclave::dot::valid_id(&goal.thread)
                    && goal.goal.as_ref().is_none_or(|g| g.len() <= 64 * 1024)
            })
        {
            return Some("Read exact destination goal manually first");
        }
        None
    }
    fn migration_dialog_matches(&self, id: DialogId) -> bool {
        self.memory_migration_dialog
            .as_ref()
            .is_some_and(|d| d.handle == id)
    }
    fn migration_dialog_scope_current(
        &self,
        d: &MemoryMigrationDialog,
        cx: &Context<Self>,
    ) -> bool {
        self.dot_memory_edit_allowed(d.source)
            && self.install_account_dialog.is_none()
            && self.clear_account_dialog.is_none()
            && self.dot_memory_draft_origin.as_ref().is_some_and(|o| {
                o.matches(&self.data, d.source)
                    && o.summary().approval_sha256 == d.source_approval
                    && o.summary().source.to_str() == Some(d.source_path.as_str())
            })
            && self.dot_memory_source_path.read(cx).value().as_ref() == d.source_path
            && sha_text(&self.dot_memory_edit_text.read(cx).value()) == d.edited_sha256
            && d.goal_restore_review.as_ref().is_none_or(|r| {
                r.credential_matches(&self.credentials)
                    && d.destination.as_ref().is_some_and(|(account, _)| {
                        self.data.account_lifecycle_revision(account.id).ok()
                            == d.goal_restore_lifecycle
                            && d.goal_restore_lifecycle.is_some()
                    })
            })
            && d.text_transfer_review
                .as_ref()
                .is_none_or(|r| r.credential_matches(&self.credentials))
            && d.destination.as_ref().is_none_or(|(a, goal)| {
                self.data.account(a.id).ok() == Some(a)
                    && self.migration_destination_reason(d.source, a).is_none()
                    && self
                        .dot_goal_observed
                        .as_ref()
                        .is_some_and(|(current, g)| current == a && g == goal)
            })
    }
    pub(super) fn close_memory_migration(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = self.memory_migration_dialog.take() {
            w.close_dialog_by_id(d.handle, cx);
            cx.notify();
        }
    }
    pub(super) fn invalidate_memory_migration(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .memory_migration_dialog
            .as_ref()
            .is_some_and(|d| !self.migration_dialog_scope_current(d, cx))
        {
            self.close_memory_migration(w, cx);
            self.status="Offline migration review closed because the exact source or destination scope changed.".into();
        }
    }
    pub(super) fn open_memory_migration(
        &mut self,
        source: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.memory_migration_dialog.is_some()
            || !self.dot_memory_edit_allowed(source)
            || self.workbench_tool.is_some()
            || self.add_dialog.is_some()
            || self.command_palette.is_some()
            || self.rename_dialog.is_some()
            || self.install_account_dialog.is_some()
            || self.clear_account_dialog.is_some()
            || self.saved_document.is_some()
        {
            return;
        }
        let Some(origin) = self
            .dot_memory_draft_origin
            .as_ref()
            .filter(|o| o.matches(&self.data, source))
        else {
            return;
        };
        let source_path = self.dot_memory_source_path.read(cx).value().to_string();
        let edited = self.dot_memory_edit_text.read(cx).value();
        if origin.summary().source.to_str() != Some(source_path.as_str())
            || edited.trim().is_empty()
            || edited.len() > conclave::dot_memory_snapshot::MAX_LOCAL_DRAFT_BYTES
        {
            self.status = "Open a valid reviewed local memory draft first.".into();
            cx.notify();
            return;
        }
        let source_approval = origin.summary().approval_sha256.clone();
        let edited_sha256 = sha_text(&edited);
        let goal_input = cx.new(|cx| {
            TextareaState::new(w, cx)
                .placeholder("Explicit desired root goal (optional separate plan)")
        });
        let before_preview = cx.new(|cx| TextareaState::new(w, cx));
        let text_preview = cx.new(|cx| TextareaState::new(w, cx));
        cx.observe(&goal_input, |this, observed, cx| {
            if let Some(d) = this
                .memory_migration_dialog
                .as_mut()
                .filter(|d| d.goal_input.entity_id() == observed.entity_id())
            {
                let current = d.goal_input.read(cx).value();
                if d.goal_review
                    .as_ref()
                    .is_some_and(|r| r.desired() != current.as_ref())
                    || d.goal_plan
                        .as_ref()
                        .is_some_and(|p| p.desired() != current.as_ref())
                    || d.goal_restore_review
                        .as_ref()
                        .is_some_and(|r| r.desired() != current.as_ref())
                {
                    d.goal_review = None;
                    d.goal_plan = None;
                    d.goal_restore_review = None;
                    d.goal_restore_lifecycle = None;
                    d.goal_feedback = Some(("Desired goal changed. Review again.".into(), true));
                }
            }
            cx.notify();
        })
        .detach();
        let weak = cx.weak_entity();
        let opening_id = std::rc::Rc::new(std::cell::Cell::new(None));
        let close_id = opening_id.clone();
        let previous_focus = w.focused(cx);
        let handle = w.open_dialog(cx, move |dialog, window, app| {
            let Some(dialog_id) = close_id.get() else {
                return dialog;
            };
            let body = weak.upgrade().map(|entity| {
                entity.update(app, |view, cx| {
                    if !view.migration_dialog_matches(dialog_id) {
                        return div().into_any_element();
                    }
                    view.memory_migration_body(window.viewport_size().height * 0.62, cx)
                        .into_any_element()
                })
            });
            let footer = weak.upgrade().map(|entity| {
                entity.update(app, |view, cx| {
                    if !view.migration_dialog_matches(dialog_id) {
                        return div().into_any_element();
                    }
                    Button::new("memory-migration-close")
                        .label("Close")
                        .on_click(cx.listener(move |this, _, w, cx| {
                            if this.migration_dialog_matches(dialog_id) {
                                this.close_memory_migration(w, cx);
                            }
                        }))
                        .into_any_element()
                })
            });
            let on_close = weak.clone();
            let close_id = close_id.clone();
            dialog
                .title("Memory migration review")
                .width(px(680.))
                .overlay_closable(false)
                .child(body.unwrap_or_else(|| div().into_any_element()))
                .footer(footer.unwrap_or_else(|| div().into_any_element()))
                .on_close(move |_, _, app| {
                    let _ = on_close.update(app, |view, cx| {
                        if close_id
                            .get()
                            .is_some_and(|id| view.migration_dialog_matches(id))
                        {
                            view.memory_migration_dialog = None;
                            cx.notify();
                        }
                    });
                })
        });
        opening_id.set(Some(handle));
        let Some(focus) = w
            .focused(cx)
            .filter(|focus| Some(focus) != previous_focus.as_ref())
        else {
            w.close_dialog_by_id(handle, cx);
            return;
        };
        self.memory_migration_dialog = Some(MemoryMigrationDialog {
            handle,
            focus,
            source,
            source_path,
            source_approval,
            edited_sha256,
            destination: None,
            goal_input,
            before_preview,
            text_preview,
            goal_review: None,
            text_review: None,
            goal_plan: None,
            goal_restore_review: None,
            goal_restore_nonce: Id::new_v4(),
            goal_restore_lifecycle: None,
            text_plan: None,
            text_transfer_review: None,
            goal_feedback: None,
            text_feedback: None,
        });
        cx.notify();
    }
    fn choose_memory_migration_destination(
        &mut self,
        dialog_id: DialogId,
        id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(d) = self
            .memory_migration_dialog
            .as_ref()
            .filter(|d| d.handle == dialog_id && self.migration_dialog_scope_current(d, cx))
        else {
            return;
        };
        let Ok(a) = self.data.account(id) else {
            return;
        };
        if self.migration_destination_reason(d.source, a).is_some() {
            return;
        }
        let Some((target, goal)) = self
            .dot_goal_observed
            .as_ref()
            .filter(|(target, _)| target == a)
        else {
            return;
        };
        let (target, goal) = (target.clone(), goal.clone());
        if let Some(d) = self.memory_migration_dialog.as_mut() {
            if d.destination
                .as_ref()
                .is_some_and(|(a, g)| a == &target && g == &goal)
            {
                return;
            }
            d.destination = Some((target, goal.clone()));
            d.goal_review = None;
            d.text_review = None;
            d.goal_plan = None;
            d.goal_restore_review = None;
            d.goal_restore_lifecycle = None;
            d.text_plan = None;
            d.text_transfer_review = None;
            d.goal_feedback = None;
            d.text_feedback = None;
            d.goal_input.update(cx, |i, cx| i.set_value("", w, cx));
            d.text_preview.update(cx, |i, cx| i.set_value("", w, cx));
            d.before_preview.update(cx, |i, cx| {
                i.set_value(goal.goal.as_deref().unwrap_or_default(), w, cx)
            });
            cx.notify();
        }
    }
    fn prepare_memory_goal_plan(&mut self, dialog_id: DialogId, cx: &mut Context<Self>) {
        let result = (|| -> conclave::Result<MemoryGoalMigrationReview> {
            let d = self
                .memory_migration_dialog
                .as_ref()
                .filter(|d| d.handle == dialog_id && self.migration_dialog_scope_current(d, cx))
                .ok_or(Error::Conflict)?;
            let (a, g) = d
                .destination
                .as_ref()
                .ok_or(Error::Invalid("Select destination"))?;
            let origin = self
                .dot_memory_draft_origin
                .as_ref()
                .ok_or(Error::Conflict)?;
            let path = std::path::PathBuf::from(&d.source_path);
            let edited = self.dot_memory_edit_text.read(cx).value();
            let desired = d.goal_input.read(cx).value();
            MemoryGoalMigrationReview::prepare(
                &self.data,
                MemoryMigrationSource::new(origin, d.source, &path, &edited),
                MemoryMigrationDestination::new(a.id, a, g),
                &desired,
            )
        })();
        if let Some(d) = self
            .memory_migration_dialog
            .as_mut()
            .filter(|d| d.handle == dialog_id)
        {
            d.goal_review = None;
            d.goal_plan = None;
            d.goal_restore_review = None;
            d.goal_restore_lifecycle = None;
            d.goal_feedback = Some(match result {
                Ok(review) => {
                    d.goal_review = Some(review);
                    ("Goal preview only. Nothing restored.".into(), false)
                }
                Err(e) => (format!("Goal plan unavailable: {e}"), true),
            });
            cx.notify();
        }
    }
    fn confirm_memory_goal_plan(&mut self, dialog_id: DialogId, cx: &mut Context<Self>) {
        let Some(review) = self
            .memory_migration_dialog
            .as_mut()
            .filter(|d| d.handle == dialog_id)
            .and_then(|d| d.goal_review.take())
        else {
            return;
        };
        let result = (|| -> conclave::Result<OfflineMemoryGoalPlan> {
            let d = self
                .memory_migration_dialog
                .as_ref()
                .filter(|d| self.migration_dialog_scope_current(d, cx))
                .ok_or(Error::Conflict)?;
            let (a, g) = d
                .destination
                .as_ref()
                .ok_or(Error::Invalid("Select destination"))?;
            let origin = self
                .dot_memory_draft_origin
                .as_ref()
                .ok_or(Error::Conflict)?;
            let path = std::path::PathBuf::from(&d.source_path);
            let edited = self.dot_memory_edit_text.read(cx).value();
            let desired = d.goal_input.read(cx).value();
            let approved = review.summary().approval_sha256.clone();
            review.confirm(
                &self.data,
                MemoryMigrationSource::new(origin, d.source, &path, &edited),
                MemoryMigrationDestination::new(a.id, a, g),
                &desired,
                &approved,
            )
        })();
        if let Some(d) = self
            .memory_migration_dialog
            .as_mut()
            .filter(|d| d.handle == dialog_id)
        {
            d.goal_feedback = Some(match result {
                Ok(plan) => {
                    d.goal_plan = Some(plan);
                    (
                        "Offline goal plan reviewed. No remote goal restored or changed.".into(),
                        false,
                    )
                }
                Err(e) => (format!("Goal plan not confirmed: {e}. Review again."), true),
            });
            cx.notify();
        }
    }
    fn review_remote_memory_goal(&mut self, dialog_id: DialogId, cx: &mut Context<Self>) {
        let Some(plan) = self
            .memory_migration_dialog
            .as_mut()
            .filter(|d| d.handle == dialog_id)
            .and_then(|d| d.goal_plan.take())
        else {
            return;
        };
        let result = (|| -> conclave::Result<(MemoryGoalRestoreReview, Option<Id>)> {
            let d = self
                .memory_migration_dialog
                .as_ref()
                .filter(|d| self.migration_dialog_scope_current(d, cx))
                .ok_or(Error::Conflict)?;
            let (a, g) = d
                .destination
                .as_ref()
                .ok_or(Error::Invalid("Select destination"))?;
            let origin = self
                .dot_memory_draft_origin
                .as_ref()
                .ok_or(Error::Conflict)?;
            let path = std::path::PathBuf::from(&d.source_path);
            let edited = self.dot_memory_edit_text.read(cx).value();
            let desired = d.goal_input.read(cx).value();
            let review = plan.prepare_restore(
                &self.data,
                MemoryMigrationSource::new(origin, d.source, &path, &edited),
                MemoryMigrationDestination::new(a.id, a, g),
                &self.credentials,
                &desired,
            )?;
            Ok((review, self.data.account_lifecycle_revision(a.id)?))
        })();
        if let Some(d) = self
            .memory_migration_dialog
            .as_mut()
            .filter(|d| d.handle == dialog_id)
        {
            d.goal_restore_review = None;
            d.goal_restore_lifecycle = None;
            d.goal_restore_nonce = Id::new_v4();
            d.goal_feedback = Some(match result {
                Ok((review, lifecycle)) => {
                    d.goal_restore_review = Some(review);
                    d.goal_restore_lifecycle = Some(lifecycle);
                    (
                        "Separate remote goal restore reviewed. No network request yet.".into(),
                        false,
                    )
                }
                Err(e) => (
                    format!("Remote goal review unavailable: {e}. Review offline goal again."),
                    true,
                ),
            });
            cx.notify();
        }
    }
    fn apply_reviewed_memory_goal(
        &mut self,
        dialog_id: DialogId,
        expected_nonce: Id,
        expected_digest: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !w.has_active_dialog(cx) || w.has_active_sheet(cx) || w.has_active_prompt() {
            return;
        }
        let Some(dialog) = self.memory_migration_dialog.as_ref().filter(|d| {
            d.handle == dialog_id
                && d.goal_restore_nonce == expected_nonce
                && d.focus.contains_focused(w, cx)
                && self.migration_dialog_scope_current(d, cx)
                && d.goal_restore_review.as_ref().is_some_and(|review| {
                    review.approval_sha256() == expected_digest
                        && review.desired() == d.goal_input.read(cx).value().as_ref()
                })
        }) else {
            return;
        };
        let source = dialog.source;
        let source_path = dialog.source_path.clone();
        let source_approval = dialog.source_approval.clone();
        let edited_sha256 = dialog.edited_sha256.clone();
        let reviewed_lifecycle = dialog.goal_restore_lifecycle;
        let Some(dialog) = self.memory_migration_dialog.as_mut() else {
            return;
        };
        let Some(review) = dialog.goal_restore_review.take() else {
            return;
        };
        dialog.goal_restore_nonce = Id::new_v4();
        dialog.goal_restore_lifecycle = None;
        let result =
            (|| -> conclave::Result<conclave::dot_memory_snapshot::AuthorizedMemoryGoalRestore> {
                let d = self
                    .memory_migration_dialog
                    .as_ref()
                    .filter(|d| self.migration_dialog_scope_current(d, cx))
                    .ok_or(Error::Conflict)?;
                let (a, g) = d
                    .destination
                    .as_ref()
                    .ok_or(Error::Invalid("Select destination"))?;
                let origin = self
                    .dot_memory_draft_origin
                    .as_ref()
                    .ok_or(Error::Conflict)?;
                let path = std::path::PathBuf::from(&d.source_path);
                let edited = self.dot_memory_edit_text.read(cx).value();
                let desired = d.goal_input.read(cx).value();
                review.authorize(
                    &self.data,
                    MemoryMigrationSource::new(origin, d.source, &path, &edited),
                    MemoryMigrationDestination::new(a.id, a, g),
                    &self.credentials,
                    &desired,
                    expected_digest,
                )
            })();
        let (account, change, generation) = match result {
            Ok(authorized) => authorized.into_goal_change(),
            Err(e) => {
                if let Some(d) = self
                    .memory_migration_dialog
                    .as_mut()
                    .filter(|d| d.handle == dialog_id)
                {
                    d.goal_feedback = Some((
                        format!("Remote goal restore not started: {e}. Review again."),
                        true,
                    ));
                }
                cx.notify();
                return;
            }
        };
        let id = account.id;
        // Last exact lane/identity/credential-generation gate before reading
        // the session secret. No user draft, source credential or text send.
        if self.proxy_locked(id)
            || self.data.require_direct_owner(id).is_err()
            || self.data.account(id).ok() != Some(&account)
            || self.credentials.generation(id) != Some(generation)
            || reviewed_lifecycle.is_none()
            || self.data.account_lifecycle_revision(id).ok() != reviewed_lifecycle
        {
            self.status = "Remote goal restore not started; destination or session changed.".into();
            self.close_memory_migration(w, cx);
            cx.notify();
            return;
        }
        let Ok(pin) = WorkerRoutePin::capture(&self.data, &self.credentials, id, RouteUse::Direct)
        else {
            return;
        };
        if pin.account() != &account {
            return;
        }
        let Ok(Some(secret)) = pin.credential(&self.data, &self.credentials) else {
            self.status =
                "Remote goal restore not started; destination session credential unavailable."
                    .into();
            self.close_memory_migration(w, cx);
            cx.notify();
            return;
        };
        let flag = pin.cancellation();
        self.busy.insert(id, flag.clone());
        // Prior is no longer reusable even if the transport response is
        // ambiguous. Drop offline text review and close the dialog. A new
        // user-invoked goal read/review is required on any failed attempt.
        self.dot_goal_observed = None;
        self.invalidate_goal_editor_registration();
        self.close_memory_migration(w, cx);
        let presentation = GoalRestorePresentation {
            view: dot_challenge_hold::ManagementReadViewPin::capture(self),
            source,
            source_path,
            source_approval,
            edited_sha256,
        };
        self.status="Rechecking destination root and exact prior goal, then at most one approved goal set. Memory text will not be sent.".into();
        cx.notify();
        let expected = account.clone();
        let expected_before = change.before().clone();
        let desired = change.desired().map(str::to_owned);
        let worker_flag = flag.clone();
        #[cfg(test)]
        let fixture = self.memory_goal_restore_fixture.clone();
        let task = cx.background_executor().spawn(async move {
            #[cfg(test)]
            let result = {
                // Native GUI tests never fall through to a protected provider.
                drop(secret);
                if worker_flag.load(Ordering::Acquire) {
                    Err(Error::Cancelled)
                } else {
                    fixture
                        .ok_or(Error::Unsupported)
                        .and_then(|fixture| fixture(pin.account(), &change, &worker_flag))
                }
            };
            #[cfg(not(test))]
            let result = pin.adapter().and_then(|adapter| {
                adapter.dot_change_goal(pin.account(), Some(secret.as_str()), &change, &worker_flag)
            });
            (pin, result)
        });
        cx.spawn_in(w,async move|weak,cx|{
            let (pin,result)=task.await;
            let _=weak.update_in(cx,|this,w,cx|{
                if matches!(&result,Err(Error::DotChallenge)) {
                    this.finish_memory_goal_restore_challenge(&pin,&presentation,w,cx);
                    return;
                }
                let Some(current) = pin.retire_callback(&this.data,&this.credentials,&mut this.busy) else {return;};
                if current.is_err() {
                    if presentation.visible(this,w,cx) {
                        this.status="Remote goal operation ended with changed scope or cancellation; result not adopted. Read destination goal before another explicit change. No automatic retry or memory text send.".into();
                    }
                    cx.notify();return;
                }
                let visible=presentation.visible(this,w,cx);
                let status=match result{
                    Ok(observed) if observed.profile==expected_before.profile && observed.room==expected_before.room
                        && observed.thread==expected_before.thread && observed.goal==desired => {
                        // Do not overwrite a different freshly retained
                        // observation if the user inspected another account.
                        if this.dot_goal_observed.is_none(){this.dot_goal_observed=Some((expected,observed));}
                        "Destination goal change confirmed by exact read-back. No memory text sent.".into()
                    }
                    Ok(_)=>"Destination goal change not confirmed by exact read-back. Read destination goal before another explicit change; no automatic retry or memory text send.".into(),
                    Err(e)=>format!("Destination goal change not confirmed: {e}. Read destination goal before another explicit change; no automatic retry or memory text send."),
                };
                if visible {this.status=status;}
                cx.notify();
            });
        }).detach();
    }
    fn finish_memory_goal_restore_challenge(
        &mut self,
        pin: &WorkerRoutePin,
        presentation: &GoalRestorePresentation,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = pin.account().id;
        let lease = self.busy.get(&id).cloned();
        if !pin.owns_lease(lease.as_ref()) {
            return;
        }
        let prior_status = self.status.clone();
        let visible = presentation.visible(self, w, cx);
        if self.record_dot_challenge(pin, lease.as_ref(), &Error::DotChallenge) {
            self.status = if !visible {
                prior_status
            } else if self.dot_challenge_holds.schedule_pause_pending(id) {
                "Dot challenge reported. Destination goal restore unconfirmed; schedule pause not saved. Automatic scheduled work stays blocked this session. Explicitly pause all enabled schedules for the destination account before closing or restarting Conclave. Complete verification on the official ChatGPT site if requested. Read destination goal before another manual change; no automatic retry or memory text send.".into()
            } else {
                "Dot challenge reported. Destination goal restore unconfirmed; automatic observation and schedules paused for the destination account only. Complete verification on the official ChatGPT site if requested. Read destination goal before another manual change; no automatic retry or memory text send.".into()
            };
        }
        let _ = pin.retire_callback(&self.data, &self.credentials, &mut self.busy);
        cx.notify();
    }
    fn prepare_memory_text_plan(
        &mut self,
        dialog_id: DialogId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let result = (|| -> conclave::Result<MemoryTextMigrationReview> {
            let d = self
                .memory_migration_dialog
                .as_ref()
                .filter(|d| d.handle == dialog_id && self.migration_dialog_scope_current(d, cx))
                .ok_or(Error::Conflict)?;
            let (a, g) = d
                .destination
                .as_ref()
                .ok_or(Error::Invalid("Select destination"))?;
            let origin = self
                .dot_memory_draft_origin
                .as_ref()
                .ok_or(Error::Conflict)?;
            let path = std::path::PathBuf::from(&d.source_path);
            let edited = self.dot_memory_edit_text.read(cx).value();
            MemoryTextMigrationReview::prepare(
                &self.data,
                MemoryMigrationSource::new(origin, d.source, &path, &edited),
                MemoryMigrationDestination::new(a.id, a, g),
            )
        })();
        if let Some(d) = self
            .memory_migration_dialog
            .as_mut()
            .filter(|d| d.handle == dialog_id)
        {
            d.text_review = None;
            d.text_plan = None;
            d.text_transfer_review = None;
            d.text_preview.update(cx, |i, cx| i.set_value("", w, cx));
            d.text_feedback = Some(match result {
                Ok(review) => {
                    d.text_preview
                        .update(cx, |i, cx| i.set_value(review.text(), w, cx));
                    d.text_review = Some(review);
                    ("Memory text preview only. Nothing sent.".into(), false)
                }
                Err(e) => (format!("Memory text plan unavailable: {e}"), true),
            });
            cx.notify();
        }
    }
    fn confirm_memory_text_plan(
        &mut self,
        dialog_id: DialogId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(review) = self
            .memory_migration_dialog
            .as_mut()
            .filter(|d| d.handle == dialog_id)
            .and_then(|d| d.text_review.take())
        else {
            return;
        };
        let result = (|| -> conclave::Result<OfflineMemoryTextPlan> {
            let d = self
                .memory_migration_dialog
                .as_ref()
                .filter(|d| self.migration_dialog_scope_current(d, cx))
                .ok_or(Error::Conflict)?;
            if d.text_preview.read(cx).value().as_ref() != review.text() {
                return Err(Error::Conflict);
            }
            let (a, g) = d
                .destination
                .as_ref()
                .ok_or(Error::Invalid("Select destination"))?;
            let origin = self
                .dot_memory_draft_origin
                .as_ref()
                .ok_or(Error::Conflict)?;
            let path = std::path::PathBuf::from(&d.source_path);
            let edited = self.dot_memory_edit_text.read(cx).value();
            let approved = review.summary().approval_sha256.clone();
            review.confirm(
                &self.data,
                MemoryMigrationSource::new(origin, d.source, &path, &edited),
                MemoryMigrationDestination::new(a.id, a, g),
                &approved,
            )
        })();
        if let Some(d) = self
            .memory_migration_dialog
            .as_mut()
            .filter(|d| d.handle == dialog_id)
        {
            d.text_feedback = Some(match result {
                Ok(plan) => {
                    d.text_plan = Some(plan);
                    ("Offline memory text plan reviewed. Nothing sent; remote retention is unverified.".into(),false)
                }
                Err(e) => {
                    d.text_preview.update(cx, |i, cx| i.set_value("", w, cx));
                    (
                        format!("Memory text plan not confirmed: {e}. Review again."),
                        true,
                    )
                }
            });
            cx.notify();
        }
    }
    fn memory_text_transfer_reason(&self, a: &Account, cx: &Context<Self>) -> Option<&'static str> {
        if self
            .data
            .active_account_for(a, conclave::active_route::RouteUse::Direct)
            .is_err()
        {
            return Some("Direct destination route unavailable");
        }
        if self.credentials.generation(a.id).is_none() {
            return Some("Unlock the destination session explicitly first");
        }
        // A native chooser grant, including a pending/invalidated grant,
        // cannot disappear because of automatic navigation to another account.
        if self.generic_files_pending(cx) {
            return Some("Finish or discard chosen files first");
        }
        // Never overwrite a current draft/preview, even whitespace, or
        // bypass older queued/kept destination work (including aliases).
        if self.app_settings_has_draft(cx)
            || !self.composer.read(cx).value().is_empty()
            || self.restored_draft.is_some()
        {
            return Some("Finish the existing composer or preview first");
        }
        let same = |other: &Account| {
            other.id == a.id || conclave::room_dispatch_fence::dot_alias(a, other)
        };
        if self
            .data
            .accounts
            .iter()
            .filter(|other| same(other))
            .any(|other| {
                self.proxy_locked(other.id)
                    || self.native.has_job_for(other.id)
                    || self
                        .dot_watch
                        .as_ref()
                        .is_some_and(|watch| watch.account() == other.id)
                    || self.dot_watch_leases.contains_key(&other.id)
                    || self.group_observation_leases.contains_key(&other.id)
                    || self
                        .dot_live
                        .as_ref()
                        .is_some_and(|(target, _)| same(target))
            })
            || self
                .data
                .dot_unsent
                .items()
                .iter()
                .any(|item| same(item.target()))
        {
            return Some("Resolve destination work and unsent queue first");
        }
        if self.kept_drafts.entries().iter().any(|draft| {
            if let conclave::local_drafts::DraftTarget::Direct(id) = draft.pin().target() {
                self.data.account(id).is_ok_and(same)
            } else {
                false
            }
        }) {
            return Some("Resolve the destination's kept or quarantined draft first");
        }
        None
    }
    fn review_memory_text_transfer(&mut self, dialog_id: DialogId, cx: &mut Context<Self>) {
        let result = (|| -> conclave::Result<MemoryTextDraftReview> {
            let d = self
                .memory_migration_dialog
                .as_ref()
                .filter(|d| d.handle == dialog_id && self.migration_dialog_scope_current(d, cx))
                .ok_or(Error::Conflict)?;
            let (a, _) = d.destination.as_ref().ok_or(Error::Conflict)?;
            if self.memory_text_transfer_reason(a, cx).is_some() {
                return Err(Error::Conflict);
            }
            let d = self
                .memory_migration_dialog
                .as_mut()
                .ok_or(Error::Conflict)?;
            let plan = d.text_plan.take().ok_or(Error::Conflict)?;
            if d.text_preview.read(cx).value().as_ref() != plan.text() {
                return Err(Error::Conflict);
            }
            let (a, g) = d.destination.as_ref().ok_or(Error::Conflict)?;
            let origin = self
                .dot_memory_draft_origin
                .as_ref()
                .ok_or(Error::Conflict)?;
            let path = std::path::PathBuf::from(&d.source_path);
            let edited = self.dot_memory_edit_text.read(cx).value();
            plan.prepare_draft_transfer(
                &self.data,
                MemoryMigrationSource::new(origin, d.source, &path, &edited),
                MemoryMigrationDestination::new(a.id, a, g),
                &self.credentials,
            )
        })();
        if let Some(d) = self
            .memory_migration_dialog
            .as_mut()
            .filter(|d| d.handle == dialog_id)
        {
            d.text_transfer_review = None;
            d.text_feedback = Some(match result {
                Ok(review) => {
                    d.text_transfer_review = Some(review);
                    ("Review the exact text and destination. Confirm only opens a local composer, leaving the source editor. Nothing sent.".into(), false)
                }
                Err(e) => (
                    format!("Destination draft review blocked: {e}. Review again."),
                    true,
                ),
            });
            cx.notify();
        }
    }
    fn open_reviewed_memory_text_draft(
        &mut self,
        dialog_id: DialogId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let result = (|| -> conclave::Result<_> {
            let d = self
                .memory_migration_dialog
                .as_ref()
                .filter(|d| d.handle == dialog_id && self.migration_dialog_scope_current(d, cx))
                .ok_or(Error::Conflict)?;
            let (a, _) = d.destination.as_ref().ok_or(Error::Conflict)?;
            if self.memory_text_transfer_reason(a, cx).is_some() {
                return Err(Error::Conflict);
            }
            let d = self
                .memory_migration_dialog
                .as_mut()
                .ok_or(Error::Conflict)?;
            let review = d.text_transfer_review.take().ok_or(Error::Conflict)?;
            if d.text_preview.read(cx).value().as_ref() != review.text() {
                return Err(Error::Conflict);
            }
            let (a, g) = d.destination.as_ref().ok_or(Error::Conflict)?;
            let origin = self
                .dot_memory_draft_origin
                .as_ref()
                .ok_or(Error::Conflict)?;
            let path = std::path::PathBuf::from(&d.source_path);
            let edited = self.dot_memory_edit_text.read(cx).value();
            let approved = review.approval_sha256().to_owned();
            let (pin, text) = review.confirm(
                &self.data,
                MemoryMigrationSource::new(origin, d.source, &path, &edited),
                MemoryMigrationDestination::new(a.id, a, g),
                &self.credentials,
                &approved,
            )?;
            Ok((a.id, pin, text))
        })();
        match result {
            Ok((id, pin, text)) => {
                self.navigate(Selection::Account(id), w, cx);
                if self.selection == Selection::Account(id)
                    && !self.group_management
                    && self.dot_pane == DotPane::Chat
                    && self.current_draft_pin().ok().as_ref() == Some(&pin)
                    && self.composer.read(cx).value().is_empty()
                {
                    self.restored_draft = Some((pin, false));
                    self.composer
                        .update(cx, |i, cx| i.set_value(text.as_str(), w, cx));
                    self.status = "Memory text placed in exact destination composer. Review and choose Send or Queue yourself. Nothing sent, no retention verified.".into();
                } else {
                    self.status = "Destination route changed; no text transferred.".into();
                }
            }
            Err(e) => self.status = format!("Destination draft not opened: {e}. Nothing sent."),
        }
        cx.notify();
    }
    fn migration_summary(summary: &MemoryMigrationSummary) -> impl IntoElement {
        v_flex()
            .gap_1()
            .min_w_0()
            .child(div().text_xs().child(format!(
                "Destination account SHA-256: {}",
                summary.destination_account_sha256
            )))
            .child(
                div()
                    .text_xs()
                    .child(format!("Prior goal SHA-256: {}", summary.prior_goal_sha256)),
            )
            .child(div().text_xs().child(format!(
                "Payload: {} bytes · SHA-256 {}",
                summary.payload_bytes, summary.payload_sha256
            )))
            .child(
                div()
                    .text_xs()
                    .child(format!("Approval SHA-256: {}", summary.approval_sha256)),
            )
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .child("Offline only — execution not authorized"),
            )
    }
    fn memory_migration_body(
        &self,
        max_height: Pixels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let Some(d) = self.memory_migration_dialog.as_ref() else {
            return div().into_any_element();
        };
        if !self.migration_dialog_scope_current(d, cx) {
            return div()
                .child("Scope changed. Close and review again.")
                .into_any_element();
        }
        let Some(origin) = self.dot_memory_draft_origin.as_ref() else {
            return div().into_any_element();
        };
        let dialog_id = d.handle;
        let s = origin.summary();
        let Ok(source_account) = self.data.account(d.source) else {
            return div().into_any_element();
        };
        let candidates: Vec<_> = self
            .data
            .accounts
            .iter()
            .filter(|a| a.id != d.source && a.provider == Provider::Dot)
            .collect();
        let ids = candidates.iter().map(|a| a.id).collect::<Vec<_>>();
        let selected = d
            .destination
            .as_ref()
            .and_then(|(a, _)| ids.iter().position(|id| *id == a.id));
        let picker = RadioGroup::vertical("memory-migration-destination-picker")
            .selected_index(selected)
            .children(candidates.iter().map(|a| {
                let reason = self.migration_destination_reason(d.source, a);
                Radio::new(SharedString::from(format!(
                    "memory-migration-target-{}",
                    a.id
                )))
                .label(format!(
                    "{} · {} · {}",
                    a.name,
                    a.id,
                    reason.unwrap_or("Exact local goal observation retained")
                ))
                .disabled(reason.is_some())
            }))
            .on_change(cx.listener(move |this, index, w, cx| {
                if let Some(id) = ids.get(*index) {
                    this.choose_memory_migration_destination(dialog_id, *id, w, cx);
                }
            }));
        let muted = cx.theme().muted_foreground;
        let mut body=v_flex().id("memory-migration-dialog").gap_3().min_h_0().min_w_0().max_h(max_height).overflow_y_scroll()
            .child(div().text_sm().child("Goal and text plans are offline by default. Only a separate reviewed Apply goal restore can contact the selected destination. Memory text is never sent here. Closing discards these reviews."))
            .child(GroupBox::new().outline().title("Selected reviewed local source")
                .child(v_flex().gap_1().min_w_0()
                    .child(div().text_xs().child(format!("Local account: {} · {}",source_account.name,s.account_id)))
                    .child(div().text_xs().child(format!("Profile: {} · Room: {}",source_account.remote_profile.as_deref().unwrap_or("unavailable"),source_account.remote_room.as_deref().unwrap_or("unavailable"))))
                    .child(div().text_xs().child(format!("Workspace: {} · Proxy: {}",source_account.dot_account_id.as_deref().unwrap_or("default route"),source_account.proxy.as_deref().unwrap_or("none"))))
                    .child(div().text_xs().child(format!("File: {}",s.source.display())))
                    .child(div().text_xs().child(format!("Source SHA-256: {}",s.source_sha256)))
                    .child(div().text_xs().child(format!("Edited text SHA-256: {}",d.edited_sha256)))
                    .child(div().text_xs().text_color(muted).child("Local labels are not verified remote identity. Change source in the local editor."))))
            .child(GroupBox::new().outline().title("Choose a distinct destination")
                .child(v_flex().gap_1().min_w_0()
                    .child(div().text_xs().text_color(muted).child("Only an exact retained root-goal observation is eligible. Read it manually on the destination before opening this dialog. No automatic read."))
                    .when(candidates.is_empty(),|p|p.child(div().text_sm().child("No other local Dot accounts.")))
                    .child(picker)));
        if let Some((a, before)) = d.destination.as_ref() {
            let current_goal = d.goal_input.read(cx).value();
            let goal_summary = d
                .goal_review
                .as_ref()
                .map(|r| r.summary())
                .or_else(|| d.goal_plan.as_ref().map(|p| p.summary()))
                .or_else(|| d.goal_restore_review.as_ref().map(|r| r.summary()));
            let text_summary = d
                .text_review
                .as_ref()
                .map(|r| r.summary())
                .or_else(|| d.text_plan.as_ref().map(|p| p.summary()))
                .or_else(|| d.text_transfer_review.as_ref().map(|r| r.summary()));
            body=body
                .child(v_flex().gap_1().child(div().text_xs().child(format!("Destination: {} · {}",a.name,a.id)))
                    .child(div().text_xs().child(format!("Profile: {} · Room: {}",before.profile,before.room)))
                    .child(div().text_xs().child(format!("Root thread: {} · default workspace route, no proxy",before.thread)))
                    .child(div().text_xs().text_color(muted).child("Prior goal is a local observation, not proof of current remote state.")))
                .child(GroupBox::new().outline().title("1. Optional root-goal plan")
                    .child(v_flex().gap_2().min_w_0()
                        .child(div().text_xs().child(match before.goal.as_deref(){None=>"Prior observed goal: null",Some("")=>"Prior observed goal: empty string",Some(_)=>"Prior observed goal: exact text"}))
                        .when(before.goal.as_ref().is_some_and(|g|!g.is_empty()),|p|p.child(Textarea::new(&d.before_preview).readonly(true).h(px(92.)).aria_label("Observed prior root goal").accessibility_id("conclave.memory-migration.prior-goal")))
                        .child(Form::new().child(Field::new().label("Explicit desired goal").description("Independent manual text. No goal is extracted from the source draft.")
                            .child(div().id("memory-migration-goal-input").child(Textarea::new(&d.goal_input).h(px(86.)).aria_label("Explicit desired goal").accessibility_id("conclave.memory-migration.desired-goal")).test_support())))
                        .child(Button::new("memory-migration-review-goal").label("Review goal plan").disabled(current_goal.trim().is_empty()).on_click(cx.listener(move|this,_,_,cx|this.prepare_memory_goal_plan(dialog_id,cx))))
                        .when_some(goal_summary,|p,s|p.child(div().id("memory-migration-goal-summary").child(Self::migration_summary(s)).test_support()))
                        .when(d.goal_review.is_some(),|p|p.child(Button::new("memory-migration-confirm-goal").primary().label("Confirm offline goal plan")
                            .disabled(!d.goal_review.as_ref().is_some_and(|r|r.desired()==current_goal.as_ref()))
                            .on_click(cx.listener(move|this,_,_,cx|this.confirm_memory_goal_plan(dialog_id,cx)))))
                        .when(d.goal_plan.is_some(),|p|p.child(v_flex().gap_1()
                            .child(div().text_xs().text_color(muted).child(if self.credentials.generation(a.id).is_some() {
                                "A remote goal restore requires another independent review and Apply. No memory text will be sent."
                            } else {"Destination session credential unavailable. Unlock it explicitly on that account; no automatic credential loading."}))
                            .child(Button::new("memory-migration-review-remote-goal").label("Review remote goal restore")
                                .disabled(self.credentials.generation(a.id).is_none())
                                .on_click(cx.listener(move|this,_,_,cx|this.review_remote_memory_goal(dialog_id,cx))))))
                        .when_some(d.goal_restore_review.as_ref(),|p,review|{
                            let nonce = d.goal_restore_nonce;
                            let digest = review.approval_sha256().to_owned();
                            p.child(v_flex().id("memory-migration-remote-goal-summary").gap_1()
                                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Remote goal restore — separate approval"))
                                .child(div().text_xs().child(format!("Destination: {} · root {}",a.id,before.thread)))
                                .child(div().text_xs().child(format!("Remote approval SHA-256: {}",review.approval_sha256())))
                                .child(div().text_xs().text_color(muted).child("Exact session generation pinned. Re-read prior goal, then at most one set and exact read-back. Not an atomic compare-and-swap; external writers can race. No retry on uncertainty. No memory text sent."))
                                .test_support())
                            .child(Button::new("memory-migration-apply-remote-goal").primary().label("Apply reviewed goal restore")
                                .disabled(!review.credential_matches(&self.credentials)||review.desired()!=current_goal.as_ref())
                                .on_click(cx.listener(move|this,_,w,cx|this.apply_reviewed_memory_goal(dialog_id,nonce,&digest,w,cx))))
                        })
                        .when_some(d.goal_feedback.as_ref(),|p,(msg,error)|p.child(div().id("memory-migration-goal-feedback").text_sm().text_color(if *error{cx.theme().danger}else{muted}).child(msg.clone()).test_support()))))
                .child(GroupBox::new().outline().title("2. Memory text plan")
                    .child(v_flex().gap_2().min_w_0()
                        .child(div().text_xs().text_color(muted).child("Independent proposal of the exact text a future reviewed send might use. No goal change requested."))
                        .child(Button::new("memory-migration-review-text").label("Review memory text").on_click(cx.listener(move|this,_,w,cx|this.prepare_memory_text_plan(dialog_id,w,cx))))
                        .when_some(text_summary,|p,s|p
                            .child(div().id("memory-migration-text-summary").child(Self::migration_summary(s)).test_support())
                            .child(Form::new().child(Field::new().label("Exact proposed text (not sent)")
                                .child(div().id("memory-migration-text-preview").child(Textarea::new(&d.text_preview).readonly(true).h(px(156.)).aria_label("Exact proposed memory text, not sent").accessibility_id("conclave.memory-migration.text-preview")).test_support()))))
                        .when(d.text_review.is_some(),|p|p.child(Button::new("memory-migration-confirm-text").primary().label("Confirm offline text plan")
                            .disabled(!d.text_review.as_ref().is_some_and(|r|r.text()==d.text_preview.read(cx).value().as_ref()))
                            .on_click(cx.listener(move|this,_,w,cx|this.confirm_memory_text_plan(dialog_id,w,cx)))))
                        .when(d.text_plan.is_some(), |p| p.child(v_flex().gap_1()
                            .child(div().text_xs().text_color(muted).child(self.memory_text_transfer_reason(a,cx).unwrap_or("Optional local composer transfer; this closes the source editor without sending.")))
                            .child(Button::new("memory-migration-review-text-transfer").label("Review destination composer transfer")
                                .disabled(self.memory_text_transfer_reason(a,cx).is_some())
                                .on_click(cx.listener(move|this,_,_,cx|this.review_memory_text_transfer(dialog_id,cx))))))
                        .when_some(d.text_transfer_review.as_ref(), |p,review| p
                            .child(v_flex().id("memory-migration-text-transfer-summary").gap_1()
                                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Local composer transfer — separate approval"))
                                .child(div().text_xs().child(format!("Destination: {} · room {}",a.id,before.room)))
                                .child(div().text_xs().child(format!("Transfer approval SHA-256: {}",review.approval_sha256())))
                                .child(div().text_xs().text_color(muted).child("Leaves the source editor and opens the exact destination with this text as an unsent draft. No goal change, journal row, server request or automatic send. Any later explicit Dot Send uses the regular verified room route; no memory retention is asserted."))
                                .test_support())
                            .child(Button::new("memory-migration-open-text-draft").primary().label("Open reviewed destination draft")
                                .disabled(self.memory_text_transfer_reason(a,cx).is_some() || !review.credential_matches(&self.credentials) || review.text()!=d.text_preview.read(cx).value().as_ref())
                                .on_click(cx.listener(move|this,_,w,cx|this.open_reviewed_memory_text_draft(dialog_id,w,cx)))))
                        .when_some(d.text_feedback.as_ref(),|p,(msg,error)|p.child(div().id("memory-migration-text-feedback").text_sm().text_color(if *error{cx.theme().danger}else{muted}).child(msg.clone()).test_support()))));
        }
        body.test_support().into_any_element()
    }
}
