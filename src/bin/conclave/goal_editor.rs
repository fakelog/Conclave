//! Exact one-shot Goal editor admission. Existing account goal observations
//! used by memory migration are not interchangeable with an editor read.
use super::*;
use conclave::{
    MemberEpoch,
    active_route::{RouteUse, WorkerRoutePin},
    dot_goal::{GoalChange, GoalObservation},
    room_ownership::RoomOwner,
};
use gpui_kit::component::WindowExt as _;

#[derive(Clone, PartialEq, Eq)]
struct GoalScope {
    account: Account,
    owner: RoomOwner,
    epoch: Option<MemberEpoch>,
    credential_generation: Id,
    navigation: Id,
    settings: Id,
}

#[derive(Clone, PartialEq, Eq)]
struct GoalReadActionPin {
    scope: GoalScope,
    operation: Id,
}

#[derive(Clone, PartialEq, Eq)]
struct GoalReadPin {
    scope: GoalScope,
    observation: Id,
    prior: GoalObservation,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct GoalPreviewPin {
    observed: GoalReadPin,
    preview_generation: Id,
    form_revision: Id,
    literal: String,
    clear: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct GoalReviewUiPin {
    id: Id,
    preview: GoalPreviewPin,
    desired: Option<String>,
}

struct GoalReadWorker {
    scope: GoalScope,
    operation: Id,
    view: dot_challenge_hold::ManagementReadViewPin,
}

struct GoalApplyWorker {
    review: GoalReviewUiPin,
    operation: Id,
}

struct GoalOperation {
    scope: GoalScope,
    id: Id,
    cancel: Arc<AtomicBool>,
}

pub(super) struct GoalEditor {
    operation: Id,
    pending: Option<GoalOperation>,
    observation: Option<GoalReadPin>,
    review: Option<GoalReviewUiPin>,
    preview_generation: Id,
    form_revision: Id,
    form_literal: String,
}
impl GoalEditor {
    pub(super) fn lifecycle_work_pending(&self) -> bool {
        self.pending.is_some() || self.review.is_some()
    }
}
impl Default for GoalEditor {
    fn default() -> Self {
        Self {
            operation: Id::new_v4(),
            pending: None,
            observation: None,
            review: None,
            preview_generation: Id::new_v4(),
            form_revision: Id::new_v4(),
            form_literal: String::new(),
        }
    }
}

impl View {
    fn goal_scope(&self, id: Id) -> Option<GoalScope> {
        if self.selection != Selection::Account(id)
            || self.dot_pane != DotPane::Goals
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
            || self.memory_migration_dialog.is_some()
            || self.vault_busy
        {
            return None;
        }
        let active = self.data.active_account(id, RouteUse::Management).ok()?;
        let a = active.account();
        if a.provider != Provider::Dot
            || a.proxy.is_some()
            || a.dot_account_id.is_some()
            || !a
                .remote_profile
                .as_deref()
                .is_some_and(conclave::dot::valid_id)
            || !a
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
        Some(GoalScope {
            account: a.clone(),
            owner: active.owner(),
            epoch,
            credential_generation: self.credentials.generation(id)?,
            navigation: self.profile_switch_route_generation,
            settings: self.app_settings_scope_generation,
        })
    }

    /// Drop editor authority on actual route transitions, but preserve the
    /// existing separate memory migration observation cache. Cancel only our
    /// own pending worker, retaining its busy lease until actual return.
    pub(super) fn invalidate_goal_editor_registration(&mut self) {
        self.goal_editor.operation = Id::new_v4();
        if let Some(pending) = self.goal_editor.pending.take() {
            pending.cancel.store(true, Ordering::Release);
        }
        self.goal_editor.observation = None;
        self.clear_goal_review();
    }

    fn clear_goal_review(&mut self) {
        self.goal_editor.preview_generation = Id::new_v4();
        self.goal_editor.review = None;
        self.dot_goal_change = None;
    }

    pub(super) fn goal_editor_form_changed(&mut self, cx: &App) {
        let literal = self.dot_goal_draft.read(cx).value().to_string();
        if self.goal_editor.form_literal != literal {
            self.goal_editor.form_literal = literal;
            self.goal_editor.form_revision = Id::new_v4();
            self.clear_goal_review();
        }
    }

    fn goal_observation_current(&self, id: Id) -> Option<&GoalReadPin> {
        let observed = self.goal_editor.observation.as_ref()?;
        (self.goal_scope(id).as_ref() == Some(&observed.scope)
            && self
                .dot_goal_observed
                .as_ref()
                .is_some_and(|(account, prior)| {
                    account == &observed.scope.account && prior == &observed.prior
                }))
        .then_some(observed)
    }

    pub(super) fn reconcile_goal_editor_scope(&mut self) {
        let stale_pending = self
            .goal_editor
            .pending
            .as_ref()
            .is_some_and(|p| self.goal_scope(p.scope.account.id).as_ref() != Some(&p.scope));
        let stale_observation = self
            .goal_editor
            .observation
            .as_ref()
            .is_some_and(|p| self.goal_observation_current(p.scope.account.id).is_none());
        if stale_pending || stale_observation {
            self.invalidate_goal_editor_registration();
        } else if self.goal_editor.review.as_ref().is_some_and(|p| {
            !self
                .dot_goal_change
                .as_ref()
                .is_some_and(|(account, change)| {
                    account == &p.preview.observed.scope.account
                        && change.before() == &p.preview.observed.prior
                        && change.desired() == p.desired.as_deref()
                })
        }) {
            self.clear_goal_review();
        }
    }

    fn goal_read_action_pin(&self, id: Id) -> Option<GoalReadActionPin> {
        if self.outbound_session_busy(id, false) || self.goal_editor.pending.is_some() {
            return None;
        }
        Some(GoalReadActionPin {
            scope: self.goal_scope(id)?,
            operation: self.goal_editor.operation,
        })
    }

    fn goal_install_observation(
        &mut self,
        scope: GoalScope,
        prior: GoalObservation,
    ) -> conclave::Result<()> {
        if self.goal_scope(scope.account.id).as_ref() != Some(&scope)
            || scope.account.remote_profile.as_deref() != Some(prior.profile.as_str())
            || scope.account.remote_room.as_deref() != Some(prior.room.as_str())
            || !conclave::dot::valid_id(&prior.thread)
            || prior.goal.as_ref().is_some_and(|g| g.len() > 64 * 1024)
        {
            return Err(Error::Conflict);
        }
        self.dot_goal_observed = Some((scope.account.clone(), prior.clone()));
        self.goal_editor.observation = Some(GoalReadPin {
            scope,
            observation: Id::new_v4(),
            prior,
        });
        Ok(())
    }

    fn begin_goal_operation(&mut self, scope: GoalScope, pin: &WorkerRoutePin) -> Id {
        self.invalidate_goal_editor_registration();
        self.dot_goal_observed = None;
        let id = self.goal_editor.operation;
        let cancel = pin.cancellation();
        self.busy.insert(scope.account.id, cancel.clone());
        self.goal_editor.pending = Some(GoalOperation { scope, id, cancel });
        id
    }
    fn retire_goal_operation(
        &mut self,
        pin: &WorkerRoutePin,
        scope: &GoalScope,
        operation: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(current) = pin.retire_callback(&self.data, &self.credentials, &mut self.busy)
        else {
            return false;
        };
        if !self.goal_editor.pending.as_ref().is_some_and(|p| {
            p.id == operation && p.scope == *scope && pin.owns_lease(Some(&p.cancel))
        }) {
            cx.notify();
            return false;
        }
        self.goal_editor.pending = None;
        if current.is_err()
            || self.goal_editor.operation != operation
            || self.goal_scope(scope.account.id).as_ref() != Some(scope)
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
        {
            self.invalidate_goal_editor_registration();
            self.status="Goal operation ended outside its approved scope. Read the exact goal before any further change; no retry.".into();
            cx.notify();
            return false;
        }
        true
    }

    fn read_dot_goal(
        &mut self,
        expected: &GoalReadActionPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let scope = expected.scope.clone();
        let id = scope.account.id;
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.goal_read_action_pin(id).as_ref() != Some(expected)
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
        let operation = self.begin_goal_operation(scope.clone(), &pin);
        let worker = GoalReadWorker {
            scope,
            operation,
            view: dot_challenge_hold::ManagementReadViewPin::capture(self),
        };
        self.status = "Reading goal of freshly verified root thread…".into();
        cx.notify();
        let cancel = pin.cancellation();
        #[cfg(test)]
        let fixture = self.goal_editor_fixture_read.clone();
        let task = cx.background_executor().spawn(async move {
            #[cfg(test)]
            let result = {
                drop(secret);
                if cancel.load(Ordering::Acquire) {
                    Err(Error::Cancelled)
                } else {
                    fixture.ok_or(Error::Unsupported)
                }
            };
            #[cfg(not(test))]
            let result = pin.adapter().and_then(|adapter| {
                adapter.dot_goal(pin.account(), Some(secret.as_str()), &cancel)
            });
            (pin, result)
        });
        cx.spawn_in(w, async move |weak, cx| {
            let (pin, result) = task.await;
            let _ = weak.update_in(cx, |this, w, cx| {
                this.finish_goal_read(&pin, worker, result, w, cx);
            });
        })
        .detach();
    }

    fn finish_goal_read(
        &mut self,
        pin: &WorkerRoutePin,
        worker: GoalReadWorker,
        result: conclave::Result<GoalObservation>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(&result, Err(Error::DotChallenge)) {
            let id = worker.scope.account.id;
            if !pin.owns_lease(self.busy.get(&id)) {
                return;
            }
            let same_operation = self.goal_editor.pending.as_ref().is_some_and(|pending| {
                pending.id == worker.operation
                    && pending.scope == worker.scope
                    && pin.owns_lease(Some(&pending.cancel))
            });
            let current = same_operation
                && self.goal_editor.operation == worker.operation
                && self.goal_scope(id).as_ref() == Some(&worker.scope)
                && !w.has_active_dialog(cx)
                && !w.has_active_sheet(cx)
                && !w.has_active_prompt();
            if current {
                self.handle_management_read_challenge(pin, &worker.view, &result, cx);
            } else {
                // Covered or stale read evidence cannot mint a hold or
                // replace another scope's status. Retire only our old worker.
                let _ = pin.retire_callback(&self.data, &self.credentials, &mut self.busy);
            }
            if same_operation {
                self.goal_editor.pending = None;
            }
            cx.notify();
            return;
        }
        if !self.retire_goal_operation(pin, &worker.scope, worker.operation, w, cx) {
            return;
        }
        self.status =
            match result.and_then(|prior| self.goal_install_observation(worker.scope, prior)) {
                Ok(()) => "Goal read from exact root thread".into(),
                Err(e) => format!("Goal not observed: {e}. Read again before changing."),
            };
        cx.notify();
    }

    pub(super) fn goal_preview_pin(&self, id: Id, clear: bool, cx: &App) -> Option<GoalPreviewPin> {
        Some(GoalPreviewPin {
            observed: self.goal_observation_current(id)?.clone(),
            preview_generation: self.goal_editor.preview_generation,
            form_revision: self.goal_editor.form_revision,
            literal: self.dot_goal_draft.read(cx).value().to_string(),
            clear,
        })
    }
    pub(super) fn preview_dot_goal(
        &mut self,
        expected: &GoalPreviewPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = expected.observed.scope.account.id;
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.outbound_session_busy(id, false)
            || self.goal_preview_pin(id, expected.clear, cx).as_ref() != Some(expected)
        {
            return;
        }
        let before = expected.observed.prior.clone();
        let change = if expected.clear {
            GoalChange::clear(before)
        } else {
            GoalChange::set(before, &expected.literal)
        };
        // A new explicit review replaces the old one only after validating the
        // exact observed source and literal input. A failed attempt expires it.
        self.clear_goal_review();
        self.status = match change {
            Ok(change) => {
                self.goal_editor.review = Some(GoalReviewUiPin {
                    id: Id::new_v4(),
                    preview: expected.clone(),
                    desired: change.desired().map(str::to_owned),
                });
                self.dot_goal_change = Some((expected.observed.scope.account.clone(), change));
                "Goal change prepared locally. Review old and new value; no write yet.".into()
            }
            Err(e) => e.to_string(),
        };
        cx.notify();
    }
    fn goal_review_current(&self, expected: &GoalReviewUiPin, cx: &App) -> bool {
        self.goal_editor.review.as_ref() == Some(expected)
            && self.goal_observation_current(expected.preview.observed.scope.account.id)
                == Some(&expected.preview.observed)
            && self.goal_editor.form_revision == expected.preview.form_revision
            && self.dot_goal_draft.read(cx).value().as_ref() == expected.preview.literal.as_str()
            && self
                .dot_goal_change
                .as_ref()
                .is_some_and(|(account, change)| {
                    account == &expected.preview.observed.scope.account
                        && change.before() == &expected.preview.observed.prior
                        && change.desired() == expected.desired.as_deref()
                })
    }
    pub(super) fn goal_review_pin(&self, cx: &App) -> Option<GoalReviewUiPin> {
        self.goal_editor
            .review
            .as_ref()
            .filter(|p| self.goal_review_current(p, cx))
            .cloned()
    }
    pub(super) fn discard_dot_goal_review(
        &mut self,
        expected: &GoalReviewUiPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !w.has_active_dialog(cx)
            && !w.has_active_sheet(cx)
            && self.goal_review_current(expected, cx)
        {
            self.clear_goal_review();
            cx.notify();
        }
    }
    pub(super) fn apply_dot_goal(
        &mut self,
        expected: &GoalReviewUiPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let scope = expected.preview.observed.scope.clone();
        let id = scope.account.id;
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.outbound_session_busy(id, false)
            || !self.goal_review_current(expected, cx)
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
        let Some((_, change)) = self.dot_goal_change.take() else {
            return;
        };
        let worker = GoalApplyWorker {
            review: expected.clone(),
            operation: self.begin_goal_operation(scope, &pin),
        };
        self.dot_goal_draft
            .update(cx, |i, cx| i.set_value("", w, cx));
        self.goal_editor_form_changed(cx);
        self.status =
            "Rechecking exact thread and prior value, then one approved goal change…".into();
        cx.notify();
        let cancel = pin.cancellation();
        #[cfg(test)]
        {
            self.goal_editor_fixture_attempts += 1;
            self.goal_editor_fixture_last = Some((
                worker.review.preview.observed.prior.clone(),
                worker.review.desired.clone(),
            ));
        }
        let task = cx.background_executor().spawn(async move {
            #[cfg(test)]
            let result: conclave::Result<GoalObservation> = {
                drop(secret);
                drop(change);
                // All native test builds stop before constructing an Adapter.
                // Core loopback tests exercise actual goal RPCs separately.
                cancel.store(true, Ordering::Release);
                Err(Error::Cancelled)
            };
            #[cfg(not(test))]
            let result = pin.adapter().and_then(|adapter| {
                adapter.dot_change_goal(pin.account(), Some(secret.as_str()), &change, &cancel)
            });
            (pin, result)
        });
        cx.spawn_in(w, async move |weak, cx| {
            let (pin, result) = task.await;
            let _ = weak.update_in(cx, |this, w, cx| {
                this.finish_goal_apply(&pin, worker, result, w, cx);
            });
        })
        .detach();
    }

    fn finish_goal_apply(
        &mut self,
        pin: &WorkerRoutePin,
        worker: GoalApplyWorker,
        result: conclave::Result<GoalObservation>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let scope = &worker.review.preview.observed.scope;
        let id = scope.account.id;
        if let Err(error @ Error::DotChallenge) = &result {
            let lease = self.busy.get(&id).cloned();
            if !pin.owns_lease(lease.as_ref()) {
                return;
            }
            let same_operation = self.goal_editor.pending.as_ref().is_some_and(|pending| {
                pending.id == worker.operation
                    && pending.scope == *scope
                    && pin.owns_lease(Some(&pending.cancel))
            });
            let current = same_operation
                && self.goal_editor.operation == worker.operation
                && self.goal_scope(id).as_ref() == Some(scope)
                && !w.has_active_dialog(cx)
                && !w.has_active_sheet(cx)
                && !w.has_active_prompt();
            if current && self.record_dot_challenge(pin, lease.as_ref(), error) {
                // The write may already have happened before read-back
                // challenged. Never claim the old or desired goal is current.
                self.status = if self.dot_challenge_holds.schedule_pause_pending(id) {
                    "Dot challenge reported. Goal change unconfirmed; read goal before another manual change. Schedule pause not saved. Automatic scheduled work stays blocked this session. Explicitly pause all enabled schedules for this account before closing or restarting Conclave. Complete verification on the official ChatGPT site if requested. No retry.".into()
                } else {
                    "Dot challenge reported. Goal change unconfirmed; read goal before another manual change. Automatic observation and schedules paused. Complete verification on the official ChatGPT site if requested. No retry.".into()
                };
            }
            let _ = pin.retire_callback(&self.data, &self.credentials, &mut self.busy);
            if same_operation {
                self.goal_editor.pending = None;
            }
            cx.notify();
            return;
        }
        if !self.retire_goal_operation(pin, scope, worker.operation, w, cx) {
            return;
        }
        let before = &worker.review.preview.observed.prior;
        let desired = worker.review.desired;
        self.status = match result {
            Ok(observed)
                if observed.profile == before.profile
                    && observed.room == before.room
                    && observed.thread == before.thread
                    && observed.goal == desired =>
            {
                match self.goal_install_observation(scope.clone(), observed) {
                    Ok(()) => "Goal change confirmed by exact read-back".into(),
                    Err(e) => format!("Goal read-back not adopted: {e}. Read again; no retry."),
                }
            }
            Ok(_) => "Goal change not confirmed by exact read-back. Read again; no retry.".into(),
            Err(e) => format!(
                "Goal change not confirmed: {e}. Read goal before another change; no automatic retry."
            ),
        };
        cx.notify();
    }

    pub(super) fn goal_editor_panel(&self, id: Id, cx: &mut Context<Self>) -> impl IntoElement {
        let read_pin = self.goal_read_action_pin(id);
        let set_pin = self.goal_preview_pin(id, false, cx);
        let clear_pin = self.goal_preview_pin(id, true, cx);
        let apply_pin = self.goal_review_pin(cx);
        let cancel_pin = apply_pin.clone();
        let busy = self.outbound_session_busy(id, false);
        v_flex()
            .gap_1()
            .child(
                Button::new("dot-goal-read")
                    .label("Read active root goal")
                    .disabled(read_pin.is_none())
                    .on_click(cx.listener(move |this, _, w, cx| {
                        if let Some(pin) = read_pin.as_ref() {
                            this.read_dot_goal(pin, w, cx)
                        }
                    })),
            )
            .when(
                self.data
                    .account(id)
                    .is_ok_and(|a| a.proxy.is_some() || a.dot_account_id.is_some()),
                |panel| {
                    panel.child(div().text_xs().child(
                        "Goal WS workspace/proxy routing is not yet supported; no direct fallback.",
                    ))
                },
            )
            .when_some(self.goal_observation_current(id), |panel, observed| {
                panel
                    .child(
                        div()
                            .text_xs()
                            .child(format!("Thread: {}", observed.prior.thread)),
                    )
                    .child(
                        div()
                            .id("dot-goal-observation")
                            .max_h(px(140.))
                            .overflow_y_scroll()
                            .child(
                                div().text_sm().child(
                                    observed
                                        .prior
                                        .goal
                                        .as_deref()
                                        .unwrap_or("No goal")
                                        .to_string(),
                                ),
                            ),
                    )
                    .child(Textarea::new(&self.dot_goal_draft).max_h(px(100.)))
                    .child(
                        Button::new("preview-dot-goal-set")
                            .label("Review new goal")
                            .disabled(busy || set_pin.is_none())
                            .on_click(cx.listener(move |this, _, w, cx| {
                                if let Some(pin) = set_pin.as_ref() {
                                    this.preview_dot_goal(pin, w, cx)
                                }
                            })),
                    )
                    .child(
                        Button::new("preview-dot-goal-clear")
                            .label("Review clearing goal")
                            .disabled(busy || clear_pin.is_none())
                            .on_click(cx.listener(move |this, _, w, cx| {
                                if let Some(pin) = clear_pin.as_ref() {
                                    this.preview_dot_goal(pin, w, cx)
                                }
                            })),
                    )
            })
            .when_some(
                self.goal_editor
                    .review
                    .as_ref()
                    .filter(|pin| self.goal_review_current(pin, cx)),
                |panel, pin| {
                    panel
                        .child(div().text_sm().child(format!(
                            "Review exact thread: {}",
                            pin.preview.observed.prior.thread
                        )))
                        .child(
                            div()
                                .id("goal-review-before")
                                .max_h(px(90.))
                                .overflow_y_scroll()
                                .child(div().text_xs().child(format!(
                                        "Before: {}",
                                        pin.preview
                                            .observed
                                            .prior
                                            .goal
                                            .as_deref()
                                            .unwrap_or("(no goal)")
                                    ))),
                        )
                        .child(
                            div()
                                .id("goal-review-after")
                                .max_h(px(90.))
                                .overflow_y_scroll()
                                .child(div().text_xs().child(format!(
                                    "After: {}",
                                    pin.desired.as_deref().unwrap_or("(clear goal)")
                                ))),
                        )
                        .child(
                            Button::new("confirm-dot-goal")
                                .primary()
                                .label("Apply reviewed goal change once")
                                .disabled(busy || apply_pin.is_none())
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    if let Some(pin) = apply_pin.as_ref() {
                                        this.apply_dot_goal(pin, w, cx)
                                    }
                                })),
                        )
                        .child(
                            Button::new("cancel-dot-goal")
                                .label("Discard goal preview")
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    if let Some(pin) = cancel_pin.as_ref() {
                                        this.discard_dot_goal_review(pin, w, cx)
                                    }
                                })),
                        )
                },
            )
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod challenge_tests {
    use super::*;
    use conclave::schedule::Schedule;
    use gpui_kit::{HeadlessAppContext, test::TestWindowExt as _};
    use std::{cell::RefCell, rc::Rc};

    #[::core::prelude::v1::test]
    fn native_goal_read_exact_current_challenge_or_stale_no_hold() {
        for mode in 0..9u8 {
            std::thread::Builder::new()
                .name(format!("goal-read-challenge-{mode}"))
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise(mode, false))
                .unwrap()
                .join()
                .unwrap();
        }
    }
    #[::core::prelude::v1::test]
    fn native_goal_apply_exact_current_challenge_unconfirmed_or_stale_no_hold() {
        for mode in 0..9u8 {
            std::thread::Builder::new()
                .name(format!("goal-apply-challenge-{mode}"))
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise(mode, true))
                .unwrap()
                .join()
                .unwrap();
        }
    }

    fn exercise(mode: u8, applying: bool) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let make = |name: &str| {
            let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("{name}-profile"));
            a.remote_room = Some(format!("{name}-room"));
            a
        };
        // Goal's fixed App-Server route does not support a proxy. No real
        // transport is invoked in this local fixture: the exact GUI callback
        // consumes a synthetic typed result after the actual local admission.
        let a = make("goal-challenge-fixture");
        let b = make("other-fixture");
        let (aid, bid) = (a.id, b.id);
        let mut data = Snapshot::default();
        data.add_account(a.clone()).unwrap();
        data.add_account(b.clone()).unwrap();
        let now = conclave::now_ms();
        let sid = data
            .add_schedule(Schedule::new(a, "future", "literal", now, 120, Some(120)).unwrap())
            .unwrap();
        let other = data
            .add_schedule(Schedule::new(b, "other", "literal", now, 120, Some(120)).unwrap())
            .unwrap();
        let schedules_before = data.schedules.clone();
        store.save(&data).unwrap();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
        let mut app = HeadlessAppContext::with_platform(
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
                        size: if mode == 0 {
                            size(px(1440.), px(900.))
                        } else {
                            size(px(1024.), px(768.))
                        },
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                move |w, cx| {
                    let view = cx.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(view.clone());
                    view
                },
            )
        });
        app.run_until_parked();
        let handle = app.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        app.update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                // No credential before initial navigation; no scheduler/real
                // provider operation in this synchronous local fixture.
                v.reply_test_forbid_dispatch = true;
                v.navigate_inner_with_mode(
                    Selection::Account(aid),
                    false,
                    NavigationMode::LocalHistory,
                    w,
                    cx,
                );
                v.stop_dot_watch();
                v.set_group_watch(None);
                v.inspector = true;
                assert!(v.open_inspector_pane(aid, DotPane::Goals, w, cx));
                v.credentials
                    .set(aid, "synthetic-goal-challenge".into())
                    .unwrap();
                let scope = v.goal_scope(aid).unwrap();
                let pin =
                    WorkerRoutePin::capture(&v.data, &v.credentials, aid, RouteUse::Management)
                        .unwrap();
                let flag = pin.cancellation();
                let approved = if applying {
                    // Use the real local editor's source, preview and exact
                    // single-use review for both Set and Clear. Its actual
                    // background transport is never started in this fixture.
                    let before = GoalObservation {
                        profile: scope.account.remote_profile.clone().unwrap(),
                        room: scope.account.remote_room.clone().unwrap(),
                        thread: "fixture-thread".into(),
                        goal: Some("prior goal".into()),
                    };
                    v.goal_install_observation(scope.clone(), before).unwrap();
                    v.dot_goal_draft
                        .update(cx, |i, cx| i.set_value("new goal", w, cx));
                    v.goal_editor_form_changed(cx);
                    let preview = v.goal_preview_pin(aid, mode.is_multiple_of(2), cx).unwrap();
                    v.preview_dot_goal(&preview, w, cx);
                    let approved = v.goal_review_pin(cx).unwrap();
                    assert!(v.goal_review_current(&approved, cx));
                    assert_eq!(
                        approved.desired.as_deref(),
                        if mode.is_multiple_of(2) {
                            None
                        } else {
                            Some("new goal")
                        }
                    );
                    let (_, change) = v.dot_goal_change.take().unwrap();
                    assert_eq!(change.before(), &approved.preview.observed.prior);
                    assert_eq!(change.desired(), approved.desired.as_deref());
                    Some(approved)
                } else {
                    None
                };
                let operation = v.begin_goal_operation(scope.clone(), &pin);
                if applying {
                    v.dot_goal_draft.update(cx, |i, cx| i.set_value("", w, cx));
                    v.goal_editor_form_changed(cx);
                    assert!(v.goal_review_pin(cx).is_none());
                }
                let worker = GoalReadWorker {
                    scope,
                    operation,
                    view: dot_challenge_hold::ManagementReadViewPin::capture(v),
                };
                let replacement = Arc::new(AtomicBool::new(false));
                let mut covering = None;
                match mode {
                    3 => {
                        covering = Some(w.open_dialog(cx, |d, _, _| d.title("fixture cover")));
                    }
                    4 => {
                        v.busy.insert(aid, replacement.clone());
                    }
                    5 => {
                        v.credentials
                            .set(aid, "synthetic-rekeyed-goal".into())
                            .unwrap();
                    }
                    6 => {
                        flag.store(true, Ordering::Release);
                    }
                    7 => {
                        v.navigate_inner_with_mode(
                            Selection::Account(bid),
                            false,
                            NavigationMode::LocalHistory,
                            w,
                            cx,
                        );
                        assert!(v.selection == Selection::Account(bid));
                    }
                    8 => {
                        let mut newer = v.data.clone();
                        newer
                            .accounts
                            .iter_mut()
                            .find(|a| a.id == bid)
                            .unwrap()
                            .name = "newer fixture".into();
                        v.store.save(&newer).unwrap();
                    }
                    _ => {}
                }
                v.status = "unchanged fixture status".into();
                let raw = std::fs::read(&path).unwrap();
                let result = Err(if mode == 2 {
                    Error::Http(403)
                } else {
                    Error::DotChallenge
                });
                if let Some(review) = approved {
                    assert!(v.goal_editor.review.is_none());
                    v.finish_goal_apply(&pin, GoalApplyWorker { review, operation }, result, w, cx);
                } else {
                    v.finish_goal_read(&pin, worker, result, w, cx);
                }
                assert!(
                    v.goal_editor.observation.is_none()
                        && v.goal_editor.review.is_none()
                        && v.dot_goal_observed.is_none()
                );
                assert!(v.data.messages(aid).is_empty() && v.data.messages(bid).is_empty());
                assert!(!v.dot_challenge_holds.blocks_automatic(bid));
                assert_eq!(
                    v.data.schedules.iter().find(|s| s.id == other),
                    schedules_before.iter().find(|s| s.id == other)
                );
                if mode <= 1 {
                    assert!(v.dot_challenge_holds.blocks_automatic(aid));
                    assert!(!v.dot_challenge_holds.schedule_pause_pending(aid));
                    assert!(
                        v.data
                            .schedules
                            .iter()
                            .find(|s| s.id == sid)
                            .unwrap()
                            .next_at_ms
                            .is_none()
                    );
                    let disk: Snapshot =
                        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
                    assert_eq!(disk.schedules, v.data.schedules);
                    assert!(v.status.contains("No retry"));
                } else if mode == 8 {
                    assert!(
                        v.dot_challenge_holds.blocks_automatic(aid)
                            && v.dot_challenge_holds.schedule_pause_pending(aid)
                    );
                    assert_eq!(v.data.schedules, schedules_before);
                    assert_eq!(std::fs::read(&path).unwrap(), raw);
                    assert!(v.status.contains("before closing or restarting Conclave"));
                } else {
                    assert!(!v.dot_challenge_holds.blocks_schedule(aid));
                    assert_eq!(v.data.schedules, schedules_before);
                    assert_eq!(std::fs::read(&path).unwrap(), raw);
                    if mode == 2 {
                        assert!(v.status.contains(if applying {
                            "Goal change not confirmed"
                        } else {
                            "Goal not observed"
                        }));
                    } else {
                        assert_eq!(v.status, "unchanged fixture status");
                    }
                }
                if applying && matches!(mode, 0 | 1 | 8) {
                    assert!(v.status.contains("Goal change unconfirmed"));
                    assert!(v.status.contains("read goal before another manual change"));
                    assert!(!v.status.contains("Goal change confirmed"));
                    assert!(v.dot_goal_change.is_none());
                    assert!(v.dot_goal_draft.read(cx).value().is_empty());
                    assert_eq!(v.goal_editor_fixture_attempts, 0);
                }
                if mode == 4 {
                    assert!(Arc::ptr_eq(v.busy.get(&aid).unwrap(), &replacement));
                    assert!(!replacement.load(Ordering::Acquire));
                    assert!(
                        v.goal_editor
                            .pending
                            .as_ref()
                            .is_some_and(|p| p.id == operation && Arc::ptr_eq(&p.cancel, &flag))
                    );
                } else {
                    assert!(v.busy.is_empty() && v.goal_editor.pending.is_none());
                }
                if let Some(handle) = covering {
                    w.close_dialog_by_id(handle, cx);
                }
                v.credentials.remove(aid);
                v.stop_dot_watch();
                v.set_group_watch(None);
                v.invalidate_goal_editor_registration();
                cx.notify();
            });
            w.render_frame(cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update(|cx| cx.quit());
        app.run_until_parked();
    }
}
