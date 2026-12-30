//! Session-only account hold after a positively reported first-party challenge.
//! No credentials, challenge payload, persistence, transport or retry.
use conclave::{
    Account, Credentials, Error, Id, MemberEpoch, Provider, Snapshot,
    active_route::{RouteUse, WorkerRoutePin},
    room_ownership::RoomOwner,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, atomic::AtomicBool},
};

#[derive(Clone, PartialEq, Eq)]
pub(super) struct HoldScope {
    account: Account,
    owner: RoomOwner,
    member_epoch: Option<MemberEpoch>,
    lifecycle: Option<Id>,
    credential_generation: Id,
}
impl HoldScope {
    pub(super) fn capture(state: &Snapshot, credentials: &Credentials, id: Id) -> Option<Self> {
        let active = state.active_account(id, RouteUse::Management).ok()?;
        if active.account().provider != Provider::Dot {
            return None;
        }
        let owner = active.owner();
        let member_epoch = match owner {
            RoomOwner::Direct => None,
            RoomOwner::Group(group) => {
                let mut rooms = state.rooms.iter().filter(|room| room.id == group);
                let room = rooms.next()?;
                if rooms.next().is_some() {
                    return None;
                }
                Some(room.member_epoch(id).ok()?)
            }
        };
        Some(Self {
            account: active.account().clone(),
            owner,
            member_epoch,
            lifecycle: state.account_lifecycle_revision(id).ok()?,
            credential_generation: credentials.generation(id)?,
        })
    }
    pub(super) fn current(&self, state: &Snapshot, credentials: &Credentials) -> bool {
        Self::capture(state, credentials, self.account.id).as_ref() == Some(self)
    }
}

struct Hold {
    scope: HoldScope,
    nonce: Id,
}

/// The painted explicit Allow action is local-only. It cannot clear a newer
/// challenge, changed current route or credential, or another account.
#[derive(Clone)]
pub(super) struct AllowObservation {
    scope: HoldScope,
    nonce: Id,
}
impl AllowObservation {
    pub(super) fn account(&self) -> Id {
        self.scope.account.id
    }
}

#[derive(Default)]
pub(super) struct AccountChallengeHolds {
    held: BTreeMap<Id, Hold>,
    schedule_pending_pause: BTreeSet<Id>,
}
impl AccountChallengeHolds {
    /// Once established, a hold remains attached to the local UUID even if
    /// its route/key changes. Do not call old evidence a current challenge;
    /// the person explicitly reviews the current account before allowing it.
    pub(super) fn blocks_automatic(&self, account: Id) -> bool {
        self.held.contains_key(&account)
    }
    pub(super) fn blocks_schedule(&self, account: Id) -> bool {
        self.blocks_automatic(account) || self.schedule_pending_pause.contains(&account)
    }
    pub(super) fn schedule_pause_pending(&self, account: Id) -> bool {
        self.schedule_pending_pause.contains(&account)
    }
    pub(super) fn schedule_pause_committed(&mut self, account: Id) {
        self.schedule_pending_pause.remove(&account);
    }
    // Only an explicit successful Pause of all enabled same-account jobs
    // may release a prior unsuccessful durable-pause fence.
    pub(super) fn explicit_pause_saved(&mut self, state: &Snapshot, account: Id) {
        if !state
            .schedules
            .iter()
            .any(|job| job.target.id == account && job.next_at_ms.is_some())
        {
            self.schedule_pause_committed(account);
        }
    }
    pub(super) fn evidence_current(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        account: Id,
    ) -> bool {
        self.held
            .get(&account)
            .is_some_and(|hold| hold.scope.current(state, credentials))
    }
    /// A current worker must own its exact registered cancellation lease,
    /// exact current account, owner, membership, lifecycle and credential.
    /// Other HTTP statuses and stale/cancelled workers mint no hold.
    pub(super) fn observe_worker(
        &mut self,
        state: &Snapshot,
        credentials: &Credentials,
        worker: &WorkerRoutePin,
        current: Option<&Arc<AtomicBool>>,
        error: &Error,
    ) -> bool {
        if !matches!(error, Error::DotChallenge)
            || worker
                .require_current_callback(state, credentials, current)
                .is_err()
        {
            return false;
        }
        let Some(scope) = HoldScope::capture(state, credentials, worker.account().id) else {
            return false;
        };
        self.install_current(state, credentials, scope, error)
    }
    /// For an exact durable completion whose owning worker was already
    /// retired by its typed Store API, the caller must first have proved the
    /// current callback and exact challenge result. Revalidate its captured
    /// scope here; a caller cannot substitute a new route or credential.
    pub(super) fn install_current(
        &mut self,
        state: &Snapshot,
        credentials: &Credentials,
        scope: HoldScope,
        error: &Error,
    ) -> bool {
        if !matches!(error, Error::DotChallenge) || !scope.current(state, credentials) {
            return false;
        }
        self.schedule_pending_pause.insert(scope.account.id);
        self.held.insert(
            scope.account.id,
            Hold {
                scope,
                nonce: Id::new_v4(),
            },
        );
        true
    }
    pub(super) fn review_allow(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        account: Id,
    ) -> Option<AllowObservation> {
        let hold = self.held.get(&account)?;
        Some(AllowObservation {
            scope: HoldScope::capture(state, credentials, account)?,
            nonce: hold.nonce,
        })
    }
    /// User explicitly allows future regular observation; this does not start
    /// any observation, send, schedule resume or verification request.
    pub(super) fn allow(
        &mut self,
        state: &Snapshot,
        credentials: &Credentials,
        review: &AllowObservation,
        explicit: bool,
    ) -> bool {
        let id = review.scope.account.id;
        if !explicit
            || !review.scope.current(state, credentials)
            || self
                .held
                .get(&id)
                .is_none_or(|hold| hold.nonce != review.nonce)
        {
            return false;
        }
        self.held.remove(&id);
        true
    }
    /// Dropping a truly removed local account prevents unbounded orphaned
    /// session markers. Route/credential changes never clear an existing hold.
    pub(super) fn retain_accounts(&mut self, state: &Snapshot) {
        self.held
            .retain(|id, _| state.accounts.iter().any(|account| account.id == *id));
        self.schedule_pending_pause
            .retain(|id| state.accounts.iter().any(|account| account.id == *id));
    }
}

use super::{DotPane, Selection, View, WorkbenchPage};
use gpui_kit::{
    base::{Disableable as _, TestSupportExt as _, TestTextExt as _},
    component::{ActiveTheme as _, Sizable, WindowExt as _, button::Button, h_flex, v_flex},
    prelude::FluentBuilder as _,
    *,
};
use std::sync::atomic::Ordering;

const PENDING_PAUSE_STATUS: &str = "Schedule pause not saved. Automatic scheduled work stays blocked this session. Explicitly pause all enabled schedules for this account before closing or restarting Conclave, or reviewing a future run.";
const HELD_STATUS: &str = "Dot challenge reported. Automatic observation is paused for this account. Complete verification on the official ChatGPT site if requested. No automatic retry.";

/// Session-only painted management context. It is never a transport
/// capability; exact account/owner/credential proof is the worker pin.
pub(super) struct ManagementReadViewPin {
    selection: Selection,
    pane: DotPane,
    page: WorkbenchPage,
    group_management: bool,
    navigation: Id,
    settings: Id,
}
impl ManagementReadViewPin {
    pub(super) fn capture(view: &View) -> Self {
        Self {
            selection: view.selection,
            pane: view.dot_pane,
            page: view.workbench_page,
            group_management: view.group_management,
            navigation: view.profile_switch_route_generation,
            settings: view.app_settings_scope_generation,
        }
    }
    pub(super) fn visible(&self, view: &View, account: Id) -> bool {
        self.selection == Selection::Account(account)
            && view.selection == self.selection
            && view.dot_pane == self.pane
            && view.workbench_page == self.page
            && view.group_management == self.group_management
            && view.profile_switch_route_generation == self.navigation
            && view.app_settings_scope_generation == self.settings
            && !view.app_settings_open
            && !view.adding
            && !view.room_creating
            && !view.vault_busy
            && view.command_palette.is_none()
            && view.workbench_tool.is_none()
            && view.saved_document.is_none()
    }
}

/// Captured original presentation scope only. Ownership/credential/lease
/// evidence remains the actual observation worker, not this UI token.
pub(super) struct ObservationChallengeViewPin {
    view: ManagementReadViewPin,
    expected_selection: Selection,
    live_subscription: bool,
}
impl ObservationChallengeViewPin {
    pub(super) fn capture(view: &View, expected_selection: Selection) -> Self {
        Self {
            view: ManagementReadViewPin::capture(view),
            expected_selection,
            live_subscription: false,
        }
    }
    pub(super) fn capture_live(view: &View, account: Id) -> Self {
        Self {
            live_subscription: true,
            ..Self::capture(view, Selection::Account(account))
        }
    }
    fn visible(&self, view: &View) -> bool {
        let original = &self.view;
        original.selection == self.expected_selection
            && view.selection == original.selection
            && view.dot_pane == original.pane
            && view.workbench_page == original.page
            && view.workbench_page == WorkbenchPage::Chat
            && view.workbench_section_closed.is_none()
            && view.group_management == original.group_management
            && view.profile_switch_route_generation == original.navigation
            && view.app_settings_scope_generation == original.settings
            && !view.app_settings_open
            && !view.adding
            && !view.room_creating
            && !view.vault_busy
            && view.command_palette.is_none()
            && view.workbench_tool.is_none()
            && view.saved_document.is_none()
            && view.direct_reader.is_none()
            && view.memory_migration_dialog.is_none()
            && (!self.live_subscription
                || matches!(self.expected_selection, Selection::Account(id) if !view.busy.contains_key(&id)))
    }
}

impl View {
    /// Admission accepts only an actual typed challenge from the owning live
    /// worker. This session-only hold is independent of durable run history.
    pub(super) fn record_dot_challenge(
        &mut self,
        pin: &WorkerRoutePin,
        lease: Option<&Arc<AtomicBool>>,
        error: &Error,
    ) -> bool {
        if !self.dot_challenge_holds.observe_worker(
            &self.data,
            &self.credentials,
            pin,
            lease,
            error,
        ) {
            return false;
        }
        let account = pin.account().id;
        // Retire future schedules under the still-current original lease.
        // Failure retains an independent fail-closed session schedule gate.
        if self
            .store
            .pause_dot_challenge_schedules(&mut self.data, &self.credentials, pin, lease, error)
            .is_ok()
        {
            self.dot_challenge_holds.schedule_pause_committed(account);
        }
        self.stop_challenged_observations(account, lease);
        self.schedule_row_action_generation = Id::new_v4();
        self.invalidate_paused_schedule_run_review();
        self.status = HELD_STATUS.into();
        true
    }
    /// Existing automatic/manual observation callback owns its original
    /// lease and route. A hidden result may still hold that local account,
    /// but cannot replace another view's status. No claim that a failed
    /// durable pause survives restart.
    pub(super) fn record_observation_challenge(
        &mut self,
        pin: &WorkerRoutePin,
        lease: &Arc<AtomicBool>,
        error: &Error,
        view: &ObservationChallengeViewPin,
    ) {
        let prior_status = self.status.clone();
        let visible = view.visible(self);
        if !self.record_dot_challenge(pin, Some(lease), error) {
            return;
        }
        self.status = if !visible {
            prior_status
        } else if self
            .dot_challenge_holds
            .schedule_pause_pending(pin.account().id)
        {
            "Dot challenge reported. Observation stopped; schedule pause not saved. Automatic scheduled work stays blocked this session. Explicitly pause all enabled schedules for this account before closing or restarting Conclave. Complete verification on the official ChatGPT site if requested. No automatic retry.".into()
        } else {
            "Dot challenge reported. Automatic observation and schedules paused for this account only. Complete verification on the official ChatGPT site if requested. No automatic retry.".into()
        };
    }
    /// The caller has proved the exact current read operation and still owns
    /// its registered worker. Only a typed first-party challenge is evidence;
    /// no preview or destination mutation on this path.
    pub(super) fn file_read_challenge_status(
        &mut self,
        pin: &WorkerRoutePin,
        error: &Error,
    ) -> Option<String> {
        let account = pin.account().id;
        let lease = self.busy.get(&account).cloned();
        if !self.record_dot_challenge(pin, lease.as_ref(), error) {
            return None;
        }
        Some(
            if self.dot_challenge_holds.schedule_pause_pending(account) {
                "Dot challenge reported. File operation unconfirmed; nothing saved or displayed. Schedule pause not saved. Automatic scheduled work stays blocked this session. Explicitly pause all enabled schedules for this account before closing or restarting Conclave. Complete verification on the official ChatGPT site if requested. No retry.".into()
            } else {
                "Dot challenge reported. File operation unconfirmed; nothing saved or displayed. Automatic observation and schedules paused. Complete verification on the official ChatGPT site if requested. No retry.".into()
            },
        )
    }
    /// All explicitly requested account management reads share the original
    /// pin/lease boundary. A typed first-party challenge is handled before
    /// retiring that lease and never falls into a normal roster/status update.
    /// The hold belongs to the account, even if the user navigated away;
    /// only current painted context may replace the visible status.
    pub(super) fn handle_management_read_challenge<T>(
        &mut self,
        pin: &WorkerRoutePin,
        view_pin: &ManagementReadViewPin,
        result: &conclave::Result<T>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Err(error @ Error::DotChallenge) = result else {
            return false;
        };
        let id = pin.account().id;
        let lease = self.busy.get(&id).cloned();
        if !pin.owns_lease(lease.as_ref()) {
            return true;
        }
        let visible = view_pin.visible(self, id);
        let previous_status = self.status.clone();
        if self.record_dot_challenge(pin, lease.as_ref(), error) {
            if visible {
                self.status = if self.dot_challenge_holds.schedule_pause_pending(id) {
                    "Dot challenge reported. Account read unconfirmed; schedule pause not saved. Automatic scheduled work stays blocked this session. Explicitly pause all enabled schedules for this account before closing or restarting Conclave. Complete verification on the official ChatGPT site if requested. No retry.".into()
                } else {
                    "Dot challenge reported. Account read unconfirmed; automatic observation and schedules paused. Complete verification on the official ChatGPT site if requested. No retry.".into()
                };
            } else {
                self.status = previous_status;
            }
        }
        let _ = pin.retire_callback(&self.data, &self.credentials, &mut self.busy);
        cx.notify();
        true
    }
    pub(super) fn record_current_schedule_challenge(&mut self, scope: HoldScope) -> bool {
        let account = scope.account.id;
        if !self.dot_challenge_holds.install_current(
            &self.data,
            &self.credentials,
            scope,
            &Error::DotChallenge,
        ) {
            return false;
        }
        self.stop_challenged_observations(account, None);
        self.schedule_row_action_generation = Id::new_v4();
        self.invalidate_paused_schedule_run_review();
        true
    }
    /// Cancel only the held local account's existing observation(s). Never
    /// retire a busy lease here or cancel the callback currently completing.
    /// Keep the group watcher for its eligible other members.
    pub(super) fn stop_challenged_observations(
        &mut self,
        account: Id,
        completing: Option<&Arc<AtomicBool>>,
    ) {
        let cancel = |flag: &Arc<AtomicBool>| {
            if completing.is_none_or(|current| !Arc::ptr_eq(current, flag)) {
                flag.store(true, Ordering::Release);
            }
        };
        if self
            .dot_watch
            .as_ref()
            .is_some_and(|watch| watch.account() == account)
        {
            self.dot_watch = None;
        }
        if let Some(flag) = self.dot_watch_leases.get(&account) {
            cancel(flag);
        }
        if let Some((_, flag)) = self
            .dot_live
            .as_ref()
            .filter(|(target, _)| target.id == account)
        {
            cancel(flag);
            self.live_activity = None;
            self.clear_live_bell();
        }
        if let Some(lease) = self.group_observation_leases.get(&account) {
            cancel(&lease.flag);
        }
    }
    fn challenge_banner_scope_current(&self, selection: Selection) -> bool {
        self.selection == selection
            && self.workbench_page == WorkbenchPage::Chat
            && !self.app_settings_open
            && !self.adding
            && !self.room_creating
            && !self.group_management
            && self.workbench_tool.is_none()
            && self.command_palette.is_none()
            && self.saved_document.is_none()
            && !self.vault_busy
    }
    fn allow_challenge_observation(
        &mut self,
        selection: Selection,
        navigation: Id,
        settings: Id,
        review: &AllowObservation,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.challenge_banner_scope_current(selection)
            || self.profile_switch_route_generation != navigation
            || self.app_settings_scope_generation != settings
            || !w.is_window_active()
            || !self.shortcut_focus.contains_focused(w, cx)
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || w.has_active_prompt()
        {
            return false;
        }
        let account = review.account();
        let owner_current = match selection {
            Selection::Account(id) => {
                id == account && self.data.require_direct_owner(account).is_ok()
            }
            Selection::Room(room) => self.data.require_group_owner(room, account).is_ok(),
            _ => false,
        };
        if !owner_current
            || !self
                .dot_challenge_holds
                .allow(&self.data, &self.credentials, review, true)
        {
            return false;
        }
        self.status = "Automatic observation allowed for this account. No request was started here; paused schedules are not resumed and uncertain sends are not retried.".into();
        cx.notify();
        true
    }
    /// Show the local account explicitly even when an unrelated worker has
    /// replaced the inline status. No raw challenge or provider IDs displayed.
    pub(super) fn dot_challenge_banner(
        &self,
        id: Id,
        group: bool,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let selection = if group {
            Selection::Room(id)
        } else {
            Selection::Account(id)
        };
        let ids = if group {
            self.data.rooms.iter().find(|r| r.id == id)?.members.clone()
        } else {
            vec![id]
        };
        let held: Vec<_> = ids
            .into_iter()
            .filter(|id| {
                self.dot_challenge_holds.blocks_automatic(*id)
                    || self.dot_challenge_holds.schedule_pause_pending(*id)
            })
            .collect();
        if held.is_empty() {
            return None;
        }
        let navigation = self.profile_switch_route_generation;
        let settings = self.app_settings_scope_generation;
        let mut rows = v_flex().gap_2().min_w_0();
        for account in held {
            let name = self.data.account(account).ok()?.name.clone();
            let current =
                self.dot_challenge_holds
                    .evidence_current(&self.data, &self.credentials, account);
            let review =
                self.dot_challenge_holds
                    .review_allow(&self.data, &self.credentials, account);
            let observation_held = self.dot_challenge_holds.blocks_automatic(account);
            let schedule_pending = self.dot_challenge_holds.schedule_pause_pending(account);
            let disabled = review.is_none() || !self.challenge_banner_scope_current(selection);
            rows = rows.child(h_flex().gap_2().flex_wrap().min_w_0().flex_shrink_0().items_center()
                .child(v_flex().flex_1().min_w_0()
                    .child(div().text_sm().child(if observation_held { format!("{name}: automatic observation paused") } else { format!("{name}: schedule pause not saved") }))
                    .child(div().text_xs().text_color(cx.theme().muted_foreground).child(if current {
                        "A provider challenge was reported for this current account scope."
                    } else { "A previous account scope reported a challenge; verification of the current scope is not established." }))
                    .when(schedule_pending, |row| row.child(div().id(SharedString::from(format!("dot-challenge-pending-pause-{account}"))).text_xs().text_color(cx.theme().muted_foreground).child(PENDING_PAUSE_STATUS.test_text(PENDING_PAUSE_STATUS)).test_support())))
                .when(observation_held, |row| row.child(Button::new(SharedString::from(format!("dot-challenge-allow-{account}"))).small().outline()
                    .label("Allow automatic observation").disabled(disabled)
                    .tooltip("After manual verification, permit future regular observation; starts no request now")
                    .on_click(cx.listener(move |v, _, w, cx| {
                        if let Some(review) = &review { v.allow_challenge_observation(selection, navigation, settings, review, w, cx); }
                    })))));
        }
        Some(v_flex().id("dot-challenge-banner").gap_1().flex_shrink_0().min_w_0().px_4().py_2()
            .border_b_1().border_color(cx.theme().border)
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Complete any verification requested on the official ChatGPT site first. This local pause lasts for this app session. Allowing observation starts no request now; an already-running group watch may read on its next regular tick. Paused schedules remain paused; uncertain sends are not retried."))
            .child(div().id("dot-challenge-scroll").max_h(rems(7.)).overflow_y_scroll().child(rows)))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use conclave::RoomMode;
    use std::sync::atomic::Ordering;

    fn fixture() -> (Snapshot, Credentials, Id, Id) {
        let mut state = Snapshot::default();
        let mut credentials = Credentials::default();
        let mut ids = Vec::new();
        for suffix in ["one", "two"] {
            let mut a =
                Account::new(suffix, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("profile-{suffix}"));
            a.remote_room = Some(format!("room-{suffix}"));
            ids.push(a.id);
            credentials.set(a.id, "synthetic-only".into()).unwrap();
            state.add_account(a).unwrap();
        }
        (state, credentials, ids[0], ids[1])
    }

    #[::core::prelude::v1::test]
    fn exact_challenge_only_and_explicit_current_allow_no_state_mutation() {
        let (state, credentials, a, b) = fixture();
        let baseline = serde_json::to_vec(&state).unwrap();
        let pin = WorkerRoutePin::capture(&state, &credentials, a, RouteUse::Direct).unwrap();
        let lease = pin.cancellation();
        let mut holds = AccountChallengeHolds::default();
        for error in [
            Error::Http(401),
            Error::Http(403),
            Error::Http(429),
            Error::Protocol,
            Error::Transport,
        ] {
            assert!(!holds.observe_worker(&state, &credentials, &pin, Some(&lease), &error));
        }
        assert!(!holds.blocks_automatic(a));
        assert!(holds.observe_worker(
            &state,
            &credentials,
            &pin,
            Some(&lease),
            &Error::DotChallenge
        ));
        assert!(holds.blocks_automatic(a));
        assert!(holds.evidence_current(&state, &credentials, a));
        assert!(!holds.blocks_automatic(b));
        assert!(holds.review_allow(&state, &credentials, b).is_none());
        let old = holds.review_allow(&state, &credentials, a).unwrap();
        assert!(!holds.allow(&state, &credentials, &old, false));
        // Another positively reported current challenge invalidates an old
        // painted Allow even if all scope fields and credential are identical.
        assert!(holds.observe_worker(
            &state,
            &credentials,
            &pin,
            Some(&lease),
            &Error::DotChallenge
        ));
        assert!(!holds.allow(&state, &credentials, &old, true));
        let current = holds.review_allow(&state, &credentials, a).unwrap();
        assert_eq!(current.account(), a);
        assert!(holds.allow(&state, &credentials, &current, true));
        assert!(!holds.allow(&state, &credentials, &current, true));
        assert!(!holds.blocks_automatic(a) && !holds.blocks_automatic(b));
        assert_eq!(serde_json::to_vec(&state).unwrap(), baseline);
    }

    #[::core::prelude::v1::test]
    fn stale_replaced_cancelled_credential_or_owner_worker_cannot_create_hold() {
        let (mut state, mut credentials, a, b) = fixture();
        let mut holds = AccountChallengeHolds::default();
        let pin = WorkerRoutePin::capture(&state, &credentials, a, RouteUse::Direct).unwrap();
        let lease = pin.cancellation();
        let replaced = Arc::new(AtomicBool::new(false));
        assert!(!holds.observe_worker(&state, &credentials, &pin, None, &Error::DotChallenge));
        assert!(!holds.observe_worker(
            &state,
            &credentials,
            &pin,
            Some(&replaced),
            &Error::DotChallenge
        ));
        lease.store(true, Ordering::Release);
        assert!(!holds.observe_worker(
            &state,
            &credentials,
            &pin,
            Some(&lease),
            &Error::DotChallenge
        ));
        let pin = WorkerRoutePin::capture(&state, &credentials, a, RouteUse::Direct).unwrap();
        let lease = pin.cancellation();
        credentials.set(a, "rotated-synthetic".into()).unwrap();
        credentials.set(a, "synthetic-only".into()).unwrap();
        assert!(!holds.observe_worker(
            &state,
            &credentials,
            &pin,
            Some(&lease),
            &Error::DotChallenge
        ));
        let pin = WorkerRoutePin::capture(&state, &credentials, a, RouteUse::Direct).unwrap();
        let lease = pin.cancellation();
        let room = state
            .create_owned_room("Fixture", vec![a, b], RoomMode::Manual)
            .unwrap();
        assert!(!holds.observe_worker(
            &state,
            &credentials,
            &pin,
            Some(&lease),
            &Error::DotChallenge
        ));
        let group_pin =
            WorkerRoutePin::capture(&state, &credentials, a, RouteUse::Group(room)).unwrap();
        let group_lease = group_pin.cancellation();
        state.remove_owned_member(room, a).unwrap();
        state.add_owned_member(room, a).unwrap();
        assert!(!holds.observe_worker(
            &state,
            &credentials,
            &group_pin,
            Some(&group_lease),
            &Error::DotChallenge
        ));
        assert!(!holds.blocks_automatic(a) && !holds.blocks_automatic(b));
        let group_pin =
            WorkerRoutePin::capture(&state, &credentials, a, RouteUse::Group(room)).unwrap();
        assert!(holds.observe_worker(
            &state,
            &credentials,
            &group_pin,
            Some(&group_pin.cancellation()),
            &Error::DotChallenge
        ));
        assert!(holds.blocks_automatic(a) && !holds.blocks_automatic(b));
    }

    #[::core::prelude::v1::test]
    fn established_hold_stays_across_route_and_credential_change_until_new_explicit_review() {
        let (mut state, mut credentials, a, b) = fixture();
        let pin = WorkerRoutePin::capture(&state, &credentials, a, RouteUse::Direct).unwrap();
        let mut holds = AccountChallengeHolds::default();
        assert!(holds.observe_worker(
            &state,
            &credentials,
            &pin,
            Some(&pin.cancellation()),
            &Error::DotChallenge
        ));
        let old = holds.review_allow(&state, &credentials, a).unwrap();
        credentials.set(a, "rotated-synthetic".into()).unwrap();
        assert!(holds.blocks_automatic(a));
        assert!(!holds.evidence_current(&state, &credentials, a));
        assert!(!holds.allow(&state, &credentials, &old, true));
        let current = holds.review_allow(&state, &credentials, a).unwrap();
        state.account_mut(a).unwrap().remote_room = Some("changed-room".into());
        assert!(holds.blocks_automatic(a));
        assert!(!holds.allow(&state, &credentials, &current, true));
        let another = WorkerRoutePin::capture(&state, &credentials, b, RouteUse::Direct).unwrap();
        assert!(holds.observe_worker(
            &state,
            &credentials,
            &another,
            Some(&another.cancellation()),
            &Error::DotChallenge
        ));
        let current = holds.review_allow(&state, &credentials, a).unwrap();
        assert!(holds.allow(&state, &credentials, &current, true));
        assert!(!holds.blocks_automatic(a) && holds.blocks_automatic(b));
        holds.retain_accounts(&state);
        assert!(holds.blocks_automatic(b));
        // In-memory fixture models a truly removed local account only; no
        // production mutation or remote request is performed.
        state.accounts.retain(|account| account.id != b);
        holds.retain_accounts(&state);
        assert!(!holds.blocks_automatic(b));
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod native_tests {
    use super::*;
    use crate::{DirectWatch, NavigationMode, Store};
    use conclave::schedule::Schedule;
    use gpui_kit::{HeadlessAppContext, test::TestWindowExt as _};
    use std::{cell::RefCell, rc::Rc};

    #[::core::prelude::v1::test]
    fn native_current_challenge_pause_allow_and_failed_schedule_gate_are_account_local() {
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(exercise)
            .unwrap()
            .join()
            .unwrap();
    }
    #[::core::prelude::v1::test]
    fn native_management_read_challenge_exact_hold_and_visible_status() {
        for mode in 0..9u8 {
            std::thread::Builder::new()
                .name(format!("management-read-challenge-{mode}"))
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise_management_read(mode))
                .unwrap()
                .join()
                .unwrap();
        }
    }
    fn exercise_management_read(mode: u8) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let proxy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        proxy.set_nonblocking(true).unwrap();
        let make = |name: &str| {
            let mut account =
                Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            account.remote_profile = Some(format!("{name}-profile"));
            account.remote_room = Some(format!("{name}-room"));
            account.proxy = Some(format!("http://{}", proxy.local_addr().unwrap()));
            account
        };
        let a = make("management-fixture");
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
                v.navigate_inner_with_mode(
                    Selection::Account(aid),
                    false,
                    NavigationMode::LocalHistory,
                    w,
                    cx,
                );
                v.dot_pane = if mode == 0 {
                    DotPane::Profiles
                } else {
                    DotPane::Usage
                };
                v.stop_dot_watch();
                v.set_group_watch(None);
                v.credentials
                    .set(aid, "synthetic-management-token".into())
                    .unwrap();
                let pin =
                    WorkerRoutePin::capture(&v.data, &v.credentials, aid, RouteUse::Management)
                        .unwrap();
                let view_pin = ManagementReadViewPin::capture(v);
                let flag = pin.cancellation();
                v.busy.insert(aid, flag.clone());
                let replacement = Arc::new(AtomicBool::new(false));
                match mode {
                    3 => {
                        v.navigate_inner_with_mode(
                            Selection::Account(bid),
                            false,
                            NavigationMode::LocalHistory,
                            w,
                            cx,
                        );
                        assert!(v.selection == Selection::Account(bid));
                    }
                    4 => {
                        v.profile_switch_route_generation = Id::new_v4();
                    }
                    5 => {
                        v.busy.insert(aid, replacement.clone());
                    }
                    6 => {
                        v.credentials.set(aid, "synthetic-rekeyed".into()).unwrap();
                    }
                    7 => {
                        flag.store(true, Ordering::Release);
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
                // Same actual callback boundary used by all five read
                // operations. No Adapter or network in this fixture; REST
                // and WS exact marker classification tested in core.
                let result: conclave::Result<usize> = Err(if mode == 2 {
                    Error::Http(403)
                } else {
                    Error::DotChallenge
                });
                assert_eq!(
                    v.handle_management_read_challenge(&pin, &view_pin, &result, cx),
                    mode != 2
                );
                assert!(v.data.messages(aid).is_empty() && v.data.messages(bid).is_empty());
                assert!(
                    v.dots.is_empty()
                        && v.dot_library_observed.is_none()
                        && v.dot_threads_observed.is_none()
                );
                assert!(v.dot_usage_limits.is_none() && v.dot_usage_models.is_none());
                assert_eq!(
                    v.data.schedules.iter().find(|s| s.id == other),
                    schedules_before.iter().find(|s| s.id == other)
                );
                assert!(!v.dot_challenge_holds.blocks_automatic(bid));
                if matches!(mode, 0 | 1 | 3 | 4) {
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
                    if mode <= 1 {
                        assert!(v.status.contains("No retry"));
                    } else {
                        assert_eq!(v.status, "unchanged fixture status");
                    }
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
                    assert_eq!(v.status, "unchanged fixture status");
                }
                if mode == 2 {
                    // Ordinary callback is untouched: helper neither
                    // consumes nor retires a nonchallenge result.
                    assert!(pin.owns_lease(v.busy.get(&aid)));
                    assert!(
                        pin.retire_callback(&v.data, &v.credentials, &mut v.busy)
                            .unwrap()
                            .is_ok()
                    );
                } else if mode == 5 {
                    assert!(Arc::ptr_eq(v.busy.get(&aid).unwrap(), &replacement));
                    assert!(!replacement.load(Ordering::Acquire));
                } else {
                    assert!(v.busy.is_empty());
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
    fn exercise() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        // A regression cannot contact a provider; every account uses the
        // exact private unaccepted loopback proxy, no direct fallback.
        let proxy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        proxy.set_nonblocking(true).unwrap();
        let mut data = Snapshot::default();
        let dot = |name: &str| {
            let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("fixture-profile-{name}"));
            a.remote_room = Some(format!("fixture-room-{name}"));
            a.proxy = Some(format!("http://{}", proxy.local_addr().unwrap()));
            a
        };
        let a = dot("A");
        let b = dot("B");
        let aid = a.id;
        let bid = b.id;
        data.add_account(a.clone()).unwrap();
        data.add_account(b.clone()).unwrap();
        let now = conclave::now_ms();
        let sid = data
            .add_schedule(Schedule::new(a, "first", "saved prompt", now, 20, Some(20)).unwrap())
            .unwrap();
        let other = data
            .add_schedule(Schedule::new(b, "other", "other prompt", now, 120, Some(120)).unwrap())
            .unwrap();
        let other_before = data
            .schedules
            .iter()
            .find(|s| s.id == other)
            .unwrap()
            .clone();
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
                        size: size(px(1440.), px(900.)),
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
        app.update_window(handle, |_, w, _cx| {
            w.activate_window();
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.credentials.set(aid, "synthetic-only".into()).unwrap();
                v.credentials.set(bid, "synthetic-other".into()).unwrap();
                v.navigate_inner_with_mode(
                    Selection::Account(aid),
                    false,
                    NavigationMode::LocalHistory,
                    w,
                    cx,
                );
                v.stop_dot_watch();
                // Synthetic other-account observer lease must not be stopped
                // by account A's positively identified challenge.
                let other_flag = Arc::new(AtomicBool::new(false));
                v.dot_watch = Some(DirectWatch {
                    watch: conclave::dot::Watch::new(
                        v.data.account(bid).unwrap(),
                        conclave::now_ms(),
                    )
                    .unwrap(),
                    credential_generation: v.credentials.generation(bid).unwrap(),
                });
                v.dot_watch_leases.insert(bid, other_flag.clone());
                let pin = WorkerRoutePin::capture(&v.data, &v.credentials, aid, RouteUse::Direct)
                    .unwrap();
                let lease = pin.cancellation();
                v.busy.insert(aid, lease.clone());
                assert!(!v.record_dot_challenge(&pin, Some(&lease), &Error::Http(403)));
                assert!(v.record_dot_challenge(&pin, Some(&lease), &Error::DotChallenge));
                assert!(v.dot_challenge_holds.blocks_automatic(aid));
                assert!(v.dot_challenge_holds.blocks_schedule(aid));
                assert!(!v.dot_challenge_holds.schedule_pause_pending(aid));
                assert!(!v.dot_challenge_holds.blocks_automatic(bid));
                assert!(
                    v.dot_watch
                        .as_ref()
                        .is_some_and(|watch| watch.account() == bid)
                );
                assert!(!other_flag.load(Ordering::Acquire));
                assert!(
                    v.data
                        .schedules
                        .iter()
                        .find(|s| s.id == sid)
                        .unwrap()
                        .next_at_ms
                        .is_none()
                );
                assert_eq!(
                    v.data.schedules.iter().find(|s| s.id == other).unwrap(),
                    &other_before
                );
                v.busy.remove(&aid);
                v.dot_watch = None;
                v.dot_watch_leases.remove(&bid);
                v.toggle_dot_watch(aid, cx);
                v.refresh_dot_page(aid, None, true, cx);
                assert!(v.dot_watch.is_none() && v.busy.is_empty());
                v.shortcut_focus.focus(w, cx);
                cx.notify();
            });
            w.render_frame(cx);
            let key = SharedString::from(format!("dot-challenge-allow-{aid}"));
            assert!(w.find(key.clone()).visible());
            w.click(key, cx);
            w.render_frame(cx);
            let v = view.read(cx);
            assert!(!v.dot_challenge_holds.blocks_automatic(aid));
            assert!(!v.dot_challenge_holds.blocks_schedule(aid));
            assert!(v.dot_watch.is_none() && v.busy.is_empty());
            assert!(
                v.data
                    .schedules
                    .iter()
                    .find(|s| s.id == sid)
                    .unwrap()
                    .next_at_ms
                    .is_none()
            );
        })
        .unwrap();
        let after: Snapshot = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert!(
            after
                .schedules
                .iter()
                .find(|s| s.id == sid)
                .unwrap()
                .next_at_ms
                .is_none()
        );
        assert_eq!(
            after.schedules.iter().find(|s| s.id == other).unwrap(),
            &other_before
        );
        app.update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                // Explicit fixture setup: enable a future slot again, then
                // simulate stale/corrupt durable prior at challenge completion.
                v.data.resume_schedule(sid, conclave::now_ms()).unwrap();
                v.store.save(&v.data).unwrap();
                let raw = std::fs::read(&path).unwrap();
                std::fs::write(&path, b"invalid synthetic prior").unwrap();
                let pin = WorkerRoutePin::capture(&v.data, &v.credentials, aid, RouteUse::Direct)
                    .unwrap();
                let lease = pin.cancellation();
                v.busy.insert(aid, lease.clone());
                assert!(v.record_dot_challenge(&pin, Some(&lease), &Error::DotChallenge));
                assert!(v.dot_challenge_holds.schedule_pause_pending(aid));
                assert_eq!(std::fs::read(&path).unwrap(), b"invalid synthetic prior");
                std::fs::write(&path, raw).unwrap();
                v.busy.remove(&aid);
                v.shortcut_focus.focus(w, cx);
                cx.notify();
            });
            w.render_frame(cx);
            w.click(SharedString::from(format!("dot-challenge-allow-{aid}")), cx);
            w.render_frame(cx);
            assert!(
                gpui_kit::base::test_support::texts(w)
                    .iter()
                    .any(|text| text.visible() && text.text() == PENDING_PAUSE_STATUS)
            );
            view.update(cx, |v, cx| {
                assert!(!v.dot_challenge_holds.blocks_automatic(aid));
                assert!(v.dot_challenge_holds.blocks_schedule(aid));
                let raw = std::fs::read(&path).unwrap();
                // Simulate a separate fresh Store opening exact persisted bytes,
                // without closing the live fixture or starting any scheduler.
                let isolated = tempfile::tempdir().unwrap();
                let before_reopen = isolated.path().join("before.json");
                std::fs::write(&before_reopen, &raw).unwrap();
                let reopened = Store::new(before_reopen).lock().unwrap().load().unwrap();
                assert!(
                    reopened
                        .schedules
                        .iter()
                        .find(|s| s.id == sid)
                        .unwrap()
                        .next_at_ms
                        .is_some()
                );
                assert_eq!(
                    reopened.schedules.iter().find(|s| s.id == other).unwrap(),
                    &other_before
                );
                let due = v
                    .data
                    .schedules
                    .iter()
                    .find(|s| s.id == sid)
                    .unwrap()
                    .next_at_ms
                    .unwrap();
                assert!(
                    due < v
                        .data
                        .schedules
                        .iter()
                        .find(|s| s.id == other)
                        .unwrap()
                        .next_at_ms
                        .unwrap()
                );
                v.schedule_tick_with_clock(cx, || due);
                assert!(v.busy.is_empty() && v.data.messages(aid).is_empty());
                assert_eq!(std::fs::read(&path).unwrap(), raw);
                // Real explicit local Pause transaction through the existing
                // current row action; it alone can release the failure gate.
                v.navigate(Selection::Schedules, w, cx);
                let row = v
                    .data
                    .schedules
                    .iter()
                    .find(|s| s.id == sid)
                    .unwrap()
                    .clone();
                let action = v.schedule_toggle_pin(&row).unwrap();
                v.execute_schedule_row_action(&action, w, cx);
                assert!(!v.dot_challenge_holds.blocks_schedule(aid));
                assert!(
                    v.data
                        .schedules
                        .iter()
                        .find(|s| s.id == sid)
                        .unwrap()
                        .next_at_ms
                        .is_none()
                );
                assert!(v.data.messages(aid).is_empty());
                let after_reopen = isolated.path().join("after.json");
                std::fs::write(&after_reopen, std::fs::read(&path).unwrap()).unwrap();
                let reopened = Store::new(after_reopen).lock().unwrap().load().unwrap();
                assert!(
                    reopened
                        .schedules
                        .iter()
                        .find(|s| s.id == sid)
                        .unwrap()
                        .next_at_ms
                        .is_none()
                );
                assert_eq!(
                    reopened.schedules.iter().find(|s| s.id == other).unwrap(),
                    &other_before
                );
                assert!(reopened.messages(aid).is_empty());
            });
            w.render_frame(cx);
        })
        .unwrap();
        assert_eq!(
            proxy.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}
