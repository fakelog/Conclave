//! Exact painted selected-profile runtime action. The core observation/review
//! still revalidates the selected remote target and prior state before mutation.
use super::*;
use conclave::{
    MemberEpoch,
    active_route::{RouteUse, SelectedRuntimeObservation, WorkerRoutePin},
    dot::RuntimeObservation,
    room_ownership::RoomOwner,
};
use gpui_kit::component::WindowExt as _;

#[derive(Clone, PartialEq, Eq)]
struct RuntimeScope {
    account: Account,
    owner: RoomOwner,
    epoch: Option<MemberEpoch>,
    credential_generation: Id,
    navigation: Id,
    settings: Id,
}
#[derive(Clone, PartialEq, Eq)]
struct ReadAction {
    scope: RuntimeScope,
    operation: Id,
}
#[derive(Clone, PartialEq, Eq)]
struct ObservationPin {
    scope: RuntimeScope,
    id: Id,
    prior: RuntimeObservation,
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct RuntimePreviewPin {
    observation: ObservationPin,
    generation: Id,
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct RuntimeReviewPin {
    id: Id,
    observation: ObservationPin,
    desired_paused: bool,
}
#[derive(Clone, Copy)]
enum RuntimeChallengeAction {
    Read,
    Change,
}
struct RuntimeChallengeScope {
    scope: RuntimeScope,
    operation: Id,
    action: RuntimeChallengeAction,
}
struct Pending {
    id: Id,
    scope: RuntimeScope,
    cancel: Arc<AtomicBool>,
}
pub(super) struct SelectedRuntimeEditor {
    operation: Id,
    pending: Option<Pending>,
    observation: Option<ObservationPin>,
    preview_generation: Id,
    review: Option<RuntimeReviewPin>,
}
impl SelectedRuntimeEditor {
    pub(super) fn lifecycle_work_pending(&self) -> bool {
        self.pending.is_some() || self.review.is_some()
    }
}
impl Default for SelectedRuntimeEditor {
    fn default() -> Self {
        Self {
            operation: Id::new_v4(),
            pending: None,
            observation: None,
            preview_generation: Id::new_v4(),
            review: None,
        }
    }
}
impl View {
    fn selected_runtime_scope(&self, id: Id) -> Option<RuntimeScope> {
        if self.selection != Selection::Account(id)
            || self.dot_pane != DotPane::Runtime
            || !self.inspector
            || self.workbench_page != WorkbenchPage::Chat
            || self.workbench_section_closed.is_some()
            || self.app_settings_open
            || self.adding
            || self.room_creating
            || self.workbench_tool.is_some()
            || self.command_palette.is_some()
            || self.saved_document.is_some()
            || self.direct_reader.is_some()
            || self.rename_dialog.is_some()
            || self.memory_migration_dialog.is_some()
            || self.vault_busy
        {
            return None;
        }
        let active = self.data.active_account(id, RouteUse::Management).ok()?;
        let account = active.account();
        if account.provider != Provider::Dot
            || !account
                .remote_profile
                .as_deref()
                .is_some_and(conclave::dot::valid_id)
            || !account
                .remote_room
                .as_deref()
                .is_some_and(conclave::dot::valid_id)
        {
            return None;
        }
        let epoch = match active.owner() {
            RoomOwner::Direct if !self.group_management => None,
            RoomOwner::Group(room) if self.group_management => Some(
                self.data
                    .rooms
                    .iter()
                    .find(|r| r.id == room)?
                    .member_epoch(id)
                    .ok()?,
            ),
            _ => return None,
        };
        Some(RuntimeScope {
            account: account.clone(),
            owner: active.owner(),
            epoch,
            credential_generation: self.credentials.generation(id)?,
            navigation: self.profile_switch_route_generation,
            settings: self.app_settings_scope_generation,
        })
    }
    fn clear_selected_runtime_review(&mut self) {
        self.selected_runtime_editor.preview_generation = Id::new_v4();
        self.selected_runtime_editor.review = None;
        self.dot_runtime_change = None;
    }
    pub(super) fn invalidate_selected_runtime_scope(&mut self) {
        self.selected_runtime_editor.operation = Id::new_v4();
        self.selected_runtime_editor.observation = None;
        self.dot_runtime_status = None;
        self.clear_selected_runtime_review();
        if let Some(pending) = &self.selected_runtime_editor.pending {
            pending.cancel.store(true, Ordering::Release);
        }
        // The exact in-flight lease remains until its background task returns.
    }
    fn runtime_observation_current(&self, id: Id) -> Option<&ObservationPin> {
        let pin = self.selected_runtime_editor.observation.as_ref()?;
        let observed = self.dot_runtime_status.as_ref()?;
        (self.selected_runtime_scope(id).as_ref() == Some(&pin.scope)
            && observed.account_id() == id
            && observed.observed() == &pin.prior
            && observed.is_current(&self.data, &self.credentials))
        .then_some(pin)
    }
    pub(super) fn reconcile_selected_runtime_scope(&mut self) {
        let stale_pending = self
            .selected_runtime_editor
            .pending
            .as_ref()
            .is_some_and(|p| {
                !p.cancel.load(Ordering::Acquire)
                    && self.selected_runtime_scope(p.scope.account.id).as_ref() != Some(&p.scope)
            });
        let stale_observation = self
            .selected_runtime_editor
            .observation
            .as_ref()
            .is_some_and(|p| {
                self.runtime_observation_current(p.scope.account.id)
                    .is_none()
            });
        if stale_pending || stale_observation {
            self.invalidate_selected_runtime_scope();
        } else if self
            .selected_runtime_editor
            .review
            .as_ref()
            .is_some_and(|p| !self.runtime_review_current(p))
        {
            self.clear_selected_runtime_review();
        }
    }
    fn runtime_action_busy(&self, id: Id) -> bool {
        self.outbound_session_busy(id, false) || self.selected_runtime_editor.pending.is_some()
    }
    fn runtime_read_action(&self, id: Id) -> Option<ReadAction> {
        if self.runtime_action_busy(id) {
            return None;
        }
        Some(ReadAction {
            scope: self.selected_runtime_scope(id)?,
            operation: self.selected_runtime_editor.operation,
        })
    }
    fn begin_runtime_operation(&mut self, scope: RuntimeScope, pin: &WorkerRoutePin) -> Id {
        self.invalidate_selected_runtime_scope();
        let id = self.selected_runtime_editor.operation;
        let cancel = pin.cancellation();
        self.busy.insert(scope.account.id, cancel.clone());
        self.selected_runtime_editor.pending = Some(Pending { id, scope, cancel });
        id
    }
    fn retire_runtime_operation(
        &mut self,
        scope: &RuntimeScope,
        operation: Id,
        pin: &WorkerRoutePin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let current = pin.retire_callback(&self.data, &self.credentials, &mut self.busy);
        if !self
            .selected_runtime_editor
            .pending
            .as_ref()
            .is_some_and(|p| {
                p.id == operation && p.scope == *scope && pin.owns_lease(Some(&p.cancel))
            })
        {
            return false;
        }
        self.selected_runtime_editor.pending = None;
        if !matches!(current, Some(Ok(())))
            || self.selected_runtime_editor.operation != operation
            || self.selected_runtime_scope(scope.account.id).as_ref() != Some(scope)
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
        {
            cx.notify();
            return false;
        }
        true
    }
    /// Typed first-party challenge from an actual originally admitted
    /// runtime operation. A change may have reached the provider before an
    /// interrupted read-back; never claim its desired state or retry it.
    fn handle_runtime_challenge(
        &mut self,
        pin: &WorkerRoutePin,
        worker: &RuntimeChallengeScope,
        result: &conclave::Result<RuntimeObservation>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Err(error @ Error::DotChallenge) = result else {
            return false;
        };
        let id = worker.scope.account.id;
        let lease = self.busy.get(&id).cloned();
        if !pin.owns_lease(lease.as_ref()) {
            return true;
        }
        let same = self
            .selected_runtime_editor
            .pending
            .as_ref()
            .is_some_and(|pending| {
                pending.id == worker.operation
                    && pending.scope == worker.scope
                    && pin.owns_lease(Some(&pending.cancel))
            });
        if same
            && self.selected_runtime_editor.operation == worker.operation
            && self.selected_runtime_scope(id).as_ref() == Some(&worker.scope)
            && !w.has_active_dialog(cx)
            && !w.has_active_sheet(cx)
            && !w.has_active_prompt()
            && self.record_dot_challenge(pin, lease.as_ref(), error)
        {
            let operation = match worker.action {
                RuntimeChallengeAction::Read => "Runtime read unconfirmed",
                RuntimeChallengeAction::Change => {
                    "Runtime change unconfirmed; re-read runtime before another manual change"
                }
            };
            self.status = if self.dot_challenge_holds.schedule_pause_pending(id) {
                format!(
                    "Dot challenge reported. {operation}; schedule pause not saved. Automatic scheduled work stays blocked this session. Explicitly pause all enabled schedules for this account before closing or restarting Conclave. Complete verification on the official ChatGPT site if requested. No retry."
                )
            } else {
                format!(
                    "Dot challenge reported. {operation}; automatic observation and schedules paused. Complete verification on the official ChatGPT site if requested. No retry."
                )
            };
        }
        // A newer operation or replacement lease is not this callback's
        // authority. Remove only the exact old pending operation and lease.
        if same {
            self.selected_runtime_editor.pending = None;
        }
        let _ = pin.retire_callback(&self.data, &self.credentials, &mut self.busy);
        cx.notify();
        true
    }
    fn install_runtime_observation(
        &mut self,
        scope: RuntimeScope,
        pin: WorkerRoutePin,
        value: RuntimeObservation,
    ) -> conclave::Result<bool> {
        let observation =
            SelectedRuntimeObservation::from_worker(pin, &self.data, &self.credentials, value)?;
        let paused = observation.observed().paused;
        self.selected_runtime_editor.observation = Some(ObservationPin {
            scope,
            id: Id::new_v4(),
            prior: observation.observed().clone(),
        });
        self.dot_runtime_status = Some(observation);
        Ok(paused)
    }
    fn read_dot_runtime(&mut self, expected: &ReadAction, w: &mut Window, cx: &mut Context<Self>) {
        let scope = expected.scope.clone();
        let id = scope.account.id;
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.runtime_read_action(id).as_ref() != Some(expected)
        {
            return;
        }
        let Ok(pin) =
            WorkerRoutePin::capture(&self.data, &self.credentials, id, RouteUse::Management)
        else {
            return;
        };
        let Ok(Some(secret)) = pin.credential(&self.data, &self.credentials) else {
            return;
        };
        let operation = self.begin_runtime_operation(scope.clone(), &pin);
        let challenge = RuntimeChallengeScope {
            scope: scope.clone(),
            operation,
            action: RuntimeChallengeAction::Read,
        };
        self.status = "Reading selected Dot runtime…".into();
        cx.notify();
        #[cfg(test)]
        let fixture = self.selected_runtime_fixture_read.clone();
        let task = cx.background_executor().spawn(async move {
            #[cfg(test)]
            let result = {
                drop(secret);
                fixture.ok_or(Error::Unsupported)
            };
            #[cfg(not(test))]
            let result = pin.adapter().and_then(|adapter| {
                adapter.dot_runtime_status(pin.account(), Some(secret.as_str()))
            });
            (pin, result)
        });
        cx.spawn_in(w, async move |weak, cx| {
            let (pin, result) = task.await;
            let _ = weak.update_in(cx, |this, w, cx| {
                if this.handle_runtime_challenge(&pin, &challenge, &result, w, cx) {
                    return;
                }
                if !this.retire_runtime_operation(&scope, operation, &pin, w, cx) {
                    return;
                }
                this.status = match result
                    .and_then(|prior| this.install_runtime_observation(scope, pin, prior))
                {
                    Ok(true) => "Dot runtime paused".into(),
                    Ok(false) => "Dot runtime not paused".into(),
                    Err(e) => e.to_string(),
                };
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn selected_runtime_preview_pin(&self, id: Id) -> Option<RuntimePreviewPin> {
        if self.runtime_action_busy(id) {
            return None;
        }
        Some(RuntimePreviewPin {
            observation: self.runtime_observation_current(id)?.clone(),
            generation: self.selected_runtime_editor.preview_generation,
        })
    }
    pub(super) fn preview_dot_runtime(
        &mut self,
        expected: &RuntimePreviewPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = expected.observation.scope.account.id;
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.selected_runtime_preview_pin(id).as_ref() != Some(expected)
        {
            return;
        }
        let desired_paused = !expected.observation.prior.paused;
        self.clear_selected_runtime_review();
        let Some(observed) = self.dot_runtime_status.as_ref() else {
            return;
        };
        self.status = match observed.review(&self.data, &self.credentials, desired_paused) {
            Ok(review) => {
                self.dot_runtime_change = Some(review);
                self.selected_runtime_editor.review = Some(RuntimeReviewPin {
                    id: Id::new_v4(),
                    observation: expected.observation.clone(),
                    desired_paused,
                });
                "Review selected profile runtime change. No request sent.".into()
            }
            Err(e) => e.to_string(),
        };
        cx.notify();
    }
    fn runtime_review_current(&self, expected: &RuntimeReviewPin) -> bool {
        self.selected_runtime_editor.review.as_ref() == Some(expected)
            && self.runtime_observation_current(expected.observation.scope.account.id)
                == Some(&expected.observation)
            && self.dot_runtime_change.as_ref().is_some_and(|review| {
                review.change().desired_paused() == expected.desired_paused
                    && self
                        .dot_runtime_status
                        .as_ref()
                        .is_some_and(|o| o.review_current(&self.data, &self.credentials, review))
            })
    }
    pub(super) fn selected_runtime_review_pin(&self) -> Option<RuntimeReviewPin> {
        self.selected_runtime_editor
            .review
            .as_ref()
            .filter(|p| self.runtime_review_current(p))
            .cloned()
    }
    pub(super) fn discard_runtime_review(
        &mut self,
        expected: &RuntimeReviewPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !w.has_active_dialog(cx)
            && !w.has_active_sheet(cx)
            && self.runtime_review_current(expected)
        {
            self.clear_selected_runtime_review();
            cx.notify();
        }
    }
    pub(super) fn apply_dot_runtime(
        &mut self,
        expected: &RuntimeReviewPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let scope = expected.observation.scope.clone();
        let id = scope.account.id;
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.runtime_action_busy(id)
            || !self.runtime_review_current(expected)
        {
            return;
        }
        let Some(review) = self.dot_runtime_change.take() else {
            return;
        };
        let Some(observed) = self.dot_runtime_status.as_ref() else {
            return;
        };
        let Ok((pin, change)) = observed.confirm(&self.data, &self.credentials, review) else {
            self.invalidate_selected_runtime_scope();
            self.status = "Runtime review expired; refresh state".into();
            cx.notify();
            return;
        };
        let Ok(Some(secret)) = pin.credential(&self.data, &self.credentials) else {
            self.invalidate_selected_runtime_scope();
            cx.notify();
            return;
        };
        let operation = self.begin_runtime_operation(scope.clone(), &pin);
        let challenge = RuntimeChallengeScope {
            scope: scope.clone(),
            operation,
            action: RuntimeChallengeAction::Change,
        };
        self.status = "Rechecking runtime, then one reviewed pause/resume operation…".into();
        cx.notify();
        #[cfg(test)]
        {
            self.selected_runtime_fixture_attempts += 1;
            self.selected_runtime_fixture_last =
                Some((change.before().clone(), change.desired_paused()));
        }
        let task = cx.background_executor().spawn(async move {
            #[cfg(test)]
            let result: conclave::Result<RuntimeObservation> = {
                drop(secret);
                drop(change);
                Err(Error::Cancelled)
            };
            #[cfg(not(test))]
            let result = pin.adapter().and_then(|adapter| {
                adapter.dot_change_runtime(
                    pin.account(),
                    Some(secret.as_str()),
                    change,
                    &pin.cancellation(),
                )
            });
            (pin, result)
        });
        cx.spawn_in(w, async move |weak, cx| {
            let (pin, result) = task.await;
            let _ = weak.update_in(cx, |this, w, cx| {
                if this.handle_runtime_challenge(&pin, &challenge, &result, w, cx) {
                    return;
                }
                if !this.retire_runtime_operation(&scope, operation, &pin, w, cx) {
                    return;
                }
                this.status = match result
                    .and_then(|value| this.install_runtime_observation(scope, pin, value))
                {
                    Ok(true) => "Pause confirmed by profile read-back".into(),
                    Ok(false) => "Resume confirmed by profile read-back".into(),
                    Err(e) => {
                        format!("Runtime change not confirmed: {e}. Re-read state; no retry.")
                    }
                };
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn selected_runtime_panel(
        &self,
        id: Id,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let read = self.runtime_read_action(id);
        let preview = self.selected_runtime_preview_pin(id);
        let review = self.selected_runtime_review_pin();
        v_flex().gap_1()
            .child(div().text_sm().child("Selected Dot runtime"))
            .child(Button::new("dot-runtime-read").small().label("Read pause state").disabled(read.is_none()).on_click(cx.listener(move |this, _, w, cx| {
                if let Some(pin) = &read { this.read_dot_runtime(pin, w, cx); }
            })))
            .when_some(self.runtime_observation_current(id), |p, o| p
                .child(div().text_xs().child(format!("Profile {} • {}", o.prior.profile, if o.prior.paused {"paused"} else {"not paused"})))
                .child(Button::new("dot-runtime-preview").label(if o.prior.paused {"Review resume"} else {"Review pause"}).disabled(preview.is_none()).on_click(cx.listener(move |this, _, w, cx| {
                    if let Some(pin) = &preview { this.preview_dot_runtime(pin, w, cx); }
                }))))
            .when_some(review, |p, review| {
                let discard = review.clone();
                p.child(div().text_xs().child(format!("{} runtime of {}. Local schedules are unchanged; this is not one-turn cancellation.", if review.desired_paused {"Pause"} else {"Resume"}, review.observation.prior.profile)))
                    .child(Button::new("dot-runtime-confirm").primary().label("Apply reviewed runtime change once").disabled(self.runtime_action_busy(id)).on_click(cx.listener(move |this, _, w, cx| this.apply_dot_runtime(&review, w, cx))))
                    .child(Button::new("dot-runtime-cancel").label("Discard runtime review").on_click(cx.listener(move |this, _, w, cx| this.discard_runtime_review(&discard, w, cx))))
            })
    }
}
