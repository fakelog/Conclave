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

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod challenge_tests {
    use super::*;
    use conclave::schedule::Schedule;
    use gpui_kit::{HeadlessAppContext, test::TestWindowExt as _};
    use std::{cell::RefCell, rc::Rc};

    #[::core::prelude::v1::test]
    fn native_selected_runtime_read_and_reviewed_change_challenge_exact_current_only() {
        for action in [RuntimeChallengeAction::Read, RuntimeChallengeAction::Change] {
            for mode in 0..8u8 {
                std::thread::Builder::new()
                    .stack_size(64 * 1024 * 1024)
                    .spawn(move || exercise(action, mode))
                    .unwrap()
                    .join()
                    .unwrap();
            }
        }
    }
    fn exercise(action: RuntimeChallengeAction, mode: u8) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let proxy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        proxy.set_nonblocking(true).unwrap();
        let make = |name: &str| {
            let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("{name}-profile"));
            a.remote_room = Some(format!("{name}-room"));
            a.proxy = Some(format!("http://{}", proxy.local_addr().unwrap()));
            a
        };
        let a = make("runtime-challenge-fixture");
        let b = make("other-fixture");
        let (aid, bid) = (a.id, b.id);
        let before = RuntimeObservation {
            profile: a.remote_profile.clone().unwrap(),
            room: a.remote_room.clone().unwrap(),
            paused: false,
        };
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
        let schedules = data.schedules.clone();
        store.save(&data).unwrap();
        let cell = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = cell.clone();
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
                        size: if matches!(action, RuntimeChallengeAction::Read) {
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
                    let v = cx.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        app.run_until_parked();
        let handle = app.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = cell.borrow_mut().take().unwrap();
        app.update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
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
                assert!(v.open_inspector_pane(aid, DotPane::Runtime, w, cx));
                v.credentials
                    .set(aid, "synthetic-runtime-challenge".into())
                    .unwrap();
                let scope = v.selected_runtime_scope(aid).unwrap();
                let read_pin =
                    WorkerRoutePin::capture(&v.data, &v.credentials, aid, RouteUse::Management)
                        .unwrap();
                let pin = match action {
                    RuntimeChallengeAction::Read => read_pin,
                    RuntimeChallengeAction::Change => {
                        // Exact original observed state and the same consuming
                        // review/confirm used by the production mutation. This
                        // fixture never constructs a transport for the claim.
                        let observation = SelectedRuntimeObservation::from_worker(
                            read_pin,
                            &v.data,
                            &v.credentials,
                            before.clone(),
                        )
                        .unwrap();
                        let review = observation.review(&v.data, &v.credentials, true).unwrap();
                        let (pin, change) = observation
                            .confirm(&v.data, &v.credentials, review)
                            .unwrap();
                        assert_eq!(change.before(), &before);
                        assert!(change.desired_paused());
                        pin
                    }
                };
                let operation = v.begin_runtime_operation(scope.clone(), &pin);
                let worker = RuntimeChallengeScope {
                    scope,
                    operation,
                    action,
                };
                let flag = pin.cancellation();
                let replacement = Arc::new(AtomicBool::new(false));
                let mut cover = None;
                match mode {
                    2 => {
                        cover = Some(w.open_dialog(cx, |d, _, _| d.title("fixture cover")));
                    }
                    3 => {
                        v.busy.insert(aid, replacement.clone());
                    }
                    4 => {
                        v.credentials.set(aid, "synthetic-rekey".into()).unwrap();
                    }
                    5 => {
                        flag.store(true, Ordering::Release);
                    }
                    6 => {
                        v.navigate_inner_with_mode(
                            Selection::Account(bid),
                            false,
                            NavigationMode::LocalHistory,
                            w,
                            cx,
                        );
                        assert!(v.selection == Selection::Account(bid));
                    }
                    7 => {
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
                let raw = std::fs::read(&path).unwrap();
                v.status = "unchanged fixture status".into();
                let result = Err(if mode == 1 {
                    Error::Http(403)
                } else {
                    Error::DotChallenge
                });
                assert_eq!(
                    v.handle_runtime_challenge(&pin, &worker, &result, w, cx),
                    mode != 1
                );
                assert!(
                    v.dot_runtime_status.is_none()
                        && v.selected_runtime_editor.observation.is_none()
                        && v.selected_runtime_editor.review.is_none()
                        && v.dot_runtime_change.is_none()
                );
                assert!(v.data.messages(aid).is_empty() && v.data.messages(bid).is_empty());
                assert!(!v.dot_challenge_holds.blocks_schedule(bid));
                assert_eq!(
                    v.data.schedules.iter().find(|s| s.id == other),
                    schedules.iter().find(|s| s.id == other)
                );
                if mode == 0 {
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
                    if matches!(action, RuntimeChallengeAction::Change) {
                        assert!(
                            v.status.contains("Runtime change unconfirmed")
                                && v.status.contains("re-read runtime")
                        );
                    } else {
                        assert!(v.status.contains("Runtime read unconfirmed"));
                    }
                } else if mode == 7 {
                    assert!(
                        v.dot_challenge_holds.blocks_automatic(aid)
                            && v.dot_challenge_holds.schedule_pause_pending(aid)
                    );
                    assert_eq!(v.data.schedules, schedules);
                    assert_eq!(std::fs::read(&path).unwrap(), raw);
                    assert!(v.status.contains("before closing or restarting Conclave"));
                } else {
                    assert!(!v.dot_challenge_holds.blocks_schedule(aid));
                    assert_eq!(v.data.schedules, schedules);
                    assert_eq!(std::fs::read(&path).unwrap(), raw);
                    assert_eq!(v.status, "unchanged fixture status");
                }
                if mode == 1 {
                    assert!(pin.owns_lease(v.busy.get(&aid)));
                    assert!(v.selected_runtime_editor.pending.is_some());
                    assert!(v.retire_runtime_operation(&worker.scope, operation, &pin, w, cx));
                } else if mode == 3 {
                    assert!(Arc::ptr_eq(v.busy.get(&aid).unwrap(), &replacement));
                    assert!(!replacement.load(Ordering::Acquire));
                    assert!(
                        v.selected_runtime_editor
                            .pending
                            .as_ref()
                            .is_some_and(|p| p.id == operation && Arc::ptr_eq(&p.cancel, &flag))
                    );
                } else {
                    assert!(v.busy.is_empty() && v.selected_runtime_editor.pending.is_none());
                }
                if let Some(h) = cover {
                    w.close_dialog_by_id(h, cx);
                }
                v.credentials.remove(aid);
                v.stop_dot_watch();
                v.set_group_watch(None);
                cx.notify();
            });
            w.render_frame(cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update(|cx| cx.quit());
        app.run_until_parked();
        assert_eq!(
            proxy.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}
