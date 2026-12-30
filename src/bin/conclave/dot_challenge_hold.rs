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

use super::{Selection, View, WorkbenchPage};
use gpui_kit::{
    base::Disableable as _,
    component::{ActiveTheme as _, Sizable, WindowExt as _, button::Button, h_flex, v_flex},
    prelude::FluentBuilder as _,
    *,
};
use std::sync::atomic::Ordering;

const HELD_STATUS: &str = "Dot challenge reported. Automatic observation is paused for this account. Complete verification on the official ChatGPT site if requested. No automatic retry.";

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
                    .when(schedule_pending, |row| row.child(div().text_xs().text_color(cx.theme().muted_foreground).child("Schedule pause not saved. Automatic scheduled work stays blocked this session. Explicitly pause all enabled schedules before reviewing a future run."))))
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
