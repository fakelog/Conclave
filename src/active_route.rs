//! Centralized active-route lookup for operations, distinct from historical
//! account lookup. Local archival is independent of historical ownership.
//! A lifecycle revision also fences detached pins across Archive/Restore.
use crate::{
    Account, Adapter, Credentials, Error, Id, MemberEpoch, Result, Snapshot,
    room_ownership::RoomOwner,
};
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteUse {
    /// Account-level administration/read, not an alternative conversation
    /// route. A valid group owner is allowed, ambiguous ownership is not.
    Management,
    /// Private direct-chat operations, session/route selection or dispatch.
    Direct,
    /// Exactly one currently owning local group, never "first group found".
    Group(Id),
}
/// Borrowed current account and ownership proof. No serialization, Clone,
/// caller-supplied constructor or detached reusable authorization. A token
/// is not a worker lease: a later dispatch must reacquire it from current
/// state, comparing its expected Account if prepared previously.
pub struct ActiveAccount<'a> {
    account: &'a Account,
    owner: RoomOwner,
    purpose: RouteUse,
}
impl<'a> ActiveAccount<'a> {
    pub fn account(&self) -> &'a Account {
        self.account
    }
    pub fn owner(&self) -> RoomOwner {
        self.owner
    }
    pub fn purpose(&self) -> RouteUse {
        self.purpose
    }
    pub fn adapter(&self) -> Result<Adapter> {
        Adapter::for_account(self.account)
    }
    /// CLI-only environment credential lookup after the operation gate.
    /// Does not validate or expose the credential in diagnostics.
    pub fn cli_credential(&self) -> Option<zeroize::Zeroizing<String>> {
        crate::api_key_from_env()
    }
}
impl Snapshot {
    /// The central lifecycle eligibility seam for account operations.
    /// Historical lookup via account() stays unchanged for validation,
    /// local search, provenance and read-only export.
    pub fn active_account(&self, id: Id, purpose: RouteUse) -> Result<ActiveAccount<'_>> {
        let mut records = self.accounts.iter().filter(|a| a.id == id);
        let account = records.next().ok_or(Error::NotFound)?;
        if records.next().is_some() {
            return Err(Error::Conflict);
        }
        account.validate()?;
        self.require_active_lifecycle(id)?;
        self.require_no_archived_alias(account)?;
        let owner = self.room_owner(id)?;
        match purpose {
            RouteUse::Management => {}
            RouteUse::Direct if owner == RoomOwner::Direct => {}
            RouteUse::Group(room) if owner == RoomOwner::Group(room) => {}
            _ => return Err(Error::Conflict),
        }
        Ok(ActiveAccount {
            account,
            owner,
            purpose,
        })
    }
    /// Reacquire a route for an earlier pin before reading credentials,
    /// touching transport, or preparing a durable claim.
    pub fn active_account_for(
        &self,
        expected: &Account,
        purpose: RouteUse,
    ) -> Result<ActiveAccount<'_>> {
        let active = self.active_account(expected.id, purpose)?;
        if active.account() != expected {
            return Err(Error::Conflict);
        }
        Ok(active)
    }
    pub fn adapter_for_active(&self, expected: &Account, purpose: RouteUse) -> Result<Adapter> {
        self.active_account_for(expected, purpose)?.adapter()
    }
}

/// Owned, session-only worker snapshot. It is neither a persisted approval
/// nor a live authorization: the UI owner must register its exact cancellation
/// lease before spawning, freeze route edits until completion, and validate
/// the current route and credentials before accepting a callback. The worker
/// never reads mutable UI state or reselects a different account.
pub struct WorkerRoutePin {
    account: Account,
    purpose: RouteUse,
    owner: RoomOwner,
    epoch: Option<MemberEpoch>,
    credential_generation: Option<Id>,
    lifecycle_revision: Option<Id>,
    cancel: Arc<AtomicBool>,
}
impl WorkerRoutePin {
    pub fn capture(
        state: &Snapshot,
        credentials: &Credentials,
        id: Id,
        purpose: RouteUse,
    ) -> Result<Self> {
        let active = state.active_account(id, purpose)?;
        let epoch = worker_member_epoch(state, id, active.owner())?;
        Ok(Self {
            account: active.account().clone(),
            purpose,
            owner: active.owner(),
            epoch,
            credential_generation: credentials.generation(id),
            lifecycle_revision: state.account_lifecycle_revision(id)?,
            cancel: Arc::new(AtomicBool::new(false)),
        })
    }
    pub fn account(&self) -> &Account {
        &self.account
    }
    pub(crate) fn purpose(&self) -> RouteUse {
        self.purpose
    }
    /// Unique cancellation/ownership witness for the UI's in-flight map.
    pub fn cancellation(&self) -> Arc<AtomicBool> {
        self.cancel.clone()
    }
    pub fn owns_lease(&self, current: Option<&Arc<AtomicBool>>) -> bool {
        current.is_some_and(|current| Arc::ptr_eq(current, &self.cancel))
    }
    fn require_current(&self, state: &Snapshot, credentials: &Credentials) -> Result<()> {
        if self.cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let current = state.active_account_for(&self.account, self.purpose)?;
        if current.owner() != self.owner
            || worker_member_epoch(state, self.account.id, current.owner())? != self.epoch
            || credentials.generation(self.account.id) != self.credential_generation
            || state.account_lifecycle_revision(self.account.id)? != self.lifecycle_revision
        {
            return Err(Error::Conflict);
        }
        Ok(())
    }
    /// Read a credential only after rechecking the exact live admission. The
    /// secret is not retained in this pin or emitted by diagnostics.
    pub fn credential(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
    ) -> Result<Option<zeroize::Zeroizing<String>>> {
        self.require_current(state, credentials)?;
        Ok(credentials.get(self.account.id))
    }
    /// Construct transport only for the captured account. Cancellation still
    /// has to be passed into the actual transport call. This detached method
    /// cannot observe future UI mutations, so callers must hold the lease.
    pub fn adapter(&self) -> Result<Adapter> {
        if self.cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        Adapter::for_account(&self.account)
    }
    /// A replacement worker must never be cleared by an old callback. The
    /// UI first checks owns_lease, then evaluates this exact current witness
    /// before removing its own lease and applying any result. Callers keep
    /// operation-specific proofs/selection/durable journal checks as well.
    pub fn require_current_callback(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        current: Option<&Arc<AtomicBool>>,
    ) -> Result<()> {
        if !self.owns_lease(current) {
            return Err(Error::Conflict);
        }
        self.require_current(state, credentials)
    }
    /// Retire only this worker's registered account lease on the UI owner.
    /// None means a replacement/missing lease: do not modify it or any
    /// cached observation. Some(Err) means the original lease is retired
    /// but the callback is stale/cancelled and must not apply its result.
    /// Operation-specific result/proof checks still follow Some(Ok).
    pub fn retire_callback(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        leases: &mut BTreeMap<Id, Arc<AtomicBool>>,
    ) -> Option<Result<()>> {
        let id = self.account.id;
        if !self.owns_lease(leases.get(&id)) {
            return None;
        }
        let result = self.require_current(state, credentials);
        leases.remove(&id);
        Some(result)
    }
}
/// Session-only selected runtime readback tied to the exact completed
/// management worker and one unique local observation. A second identical
/// read cannot resurrect an earlier review; credentials are never retained.
pub struct SelectedRuntimeObservation {
    route: WorkerRoutePin,
    observation_id: Id,
    observed: crate::dot::RuntimeObservation,
}
/// Exact explicit review of one observed state. Neither serializable nor
/// Clone. Consuming it prepares a fresh worker, not permission to skip the
/// provider's before-state check or readback.
pub struct SelectedRuntimeReview {
    observation_id: Id,
    change: crate::dot::RuntimeChange,
}
impl SelectedRuntimeReview {
    pub fn account_id(&self) -> Id {
        self.change.account_id()
    }
    pub fn change(&self) -> &crate::dot::RuntimeChange {
        &self.change
    }
}
impl SelectedRuntimeObservation {
    /// Called only after the owner retires the exact worker lease and
    /// verifies the result. The actual transport validates profile+room.
    pub fn from_worker(
        route: WorkerRoutePin,
        state: &Snapshot,
        credentials: &Credentials,
        observed: crate::dot::RuntimeObservation,
    ) -> Result<Self> {
        if route.purpose != RouteUse::Management || route.credential_generation.is_none() {
            return Err(Error::Conflict);
        }
        route.require_current(state, credentials)?;
        // Independently bind the exact selected profile and room.
        crate::dot::RuntimeChange::new(route.account(), observed.clone(), !observed.paused)?;
        Ok(Self {
            route,
            observation_id: Id::new_v4(),
            observed,
        })
    }
    pub fn account_id(&self) -> Id {
        self.route.account.id
    }
    pub fn observed(&self) -> &crate::dot::RuntimeObservation {
        &self.observed
    }
    pub fn is_current(&self, state: &Snapshot, credentials: &Credentials) -> bool {
        self.route.require_current(state, credentials).is_ok()
    }
    pub fn review(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        desired_paused: bool,
    ) -> Result<SelectedRuntimeReview> {
        self.route.require_current(state, credentials)?;
        Ok(SelectedRuntimeReview {
            observation_id: self.observation_id,
            change: crate::dot::RuntimeChange::new(
                self.route.account(),
                self.observed.clone(),
                desired_paused,
            )?,
        })
    }
    pub fn review_current(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        review: &SelectedRuntimeReview,
    ) -> bool {
        self.observation_id == review.observation_id
            && review.change.matches(self.route.account())
            && review.change.before() == &self.observed
            && self.is_current(state, credentials)
    }
    pub fn confirm(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        review: SelectedRuntimeReview,
    ) -> Result<(WorkerRoutePin, crate::dot::RuntimeChange)> {
        if !self.review_current(state, credentials, &review) {
            return Err(Error::Conflict);
        }
        let worker =
            WorkerRoutePin::capture(state, credentials, self.account_id(), RouteUse::Management)?;
        Ok((worker, review.change))
    }
}

fn worker_member_epoch(state: &Snapshot, id: Id, owner: RoomOwner) -> Result<Option<MemberEpoch>> {
    match owner {
        RoomOwner::Direct => Ok(None),
        RoomOwner::Group(group) => {
            let mut rooms = state.rooms.iter().filter(|room| room.id == group);
            let room = rooms.next().ok_or(Error::Conflict)?;
            if rooms.next().is_some() {
                return Err(Error::Conflict);
            }
            Ok(Some(room.member_epoch(id)?))
        }
    }
}

/// Central command inventory for the synchronous, locked workspace CLI.
/// Every command is classified explicitly. Unknown commands fail closed
/// before the command dispatcher, so a newly added provider branch cannot
/// accidentally skip the gate. Local history is readable while archived;
/// explicit local cleanup does not require an exact active route, but may
/// not modify records belonging to the archived account or historical pin.
pub fn preflight_cli_route(state: &Snapshot, args: &[&str]) -> Result<()> {
    let Some(command) = args.first().copied() else {
        return Ok(());
    };
    enum Target {
        Local,
        LocalAccountWrite,
        LocalScheduleWrite,
        Account(RouteUse),
        Schedule(RouteUse),
    }
    use RouteUse::{Direct, Management};
    let target = match command {
        "--help"
        | "help"
        | "status"
        | "providers"
        | "add"
        | "image-preview"
        | "transcript-html-preview"
        | "transcript-html-export"
        | "transcript-json-preview"
        | "transcript-json-export"
        | "dot-outbox"
        | "chats"
        | "search"
        | "prompts"
        | "prompt-add"
        | "prompt-edit"
        | "prompt-show"
        | "prompt-pin"
        | "prompt-delete"
        | "schedules"
        | "schedule-history"
        | "dot-native-journal"
        | "dot-native-export-preview"
        | "dot-native-export" => Target::Local,
        "dot-outbox-archive" | "dot-native-forget" => Target::LocalAccountWrite,
        "schedule-pause" | "schedule-delete" => Target::LocalScheduleWrite,
        "dot-auth-status"
        | "dot-workspace"
        | "dots"
        | "dot-profile-create"
        | "dot-rate-limits"
        | "dot-model-roster"
        | "dot-delete"
        | "dot-library-download"
        | "dot-memory-snapshot"
        | "dot-memory-export"
        | "dot-runtime-status"
        | "dot-runtime-change"
        | "dot-library"
        | "dot-page-create"
        | "dot-threads"
        | "dot-goal"
        | "dot-goal-set"
        | "dot-goal-clear"
        | "gemweb-list"
        | "gemweb-history"
        | "agy-list"
        | "agy-history"
        | "orca-bots"
        | "orca-history"
        | "orca-chats"
        | "cue-agents"
        | "cue-history"
        | "cue-stop"
        | "ds-targets"
        | "ds-history"
        | "settings"
        | "models"
        | "proxy"
        | "schedule-tick" => Target::Account(Management),
        "dot-download"
        | "dot-memory-snapshot-verified"
        | "dot-select"
        | "dot-celsius"
        | "dot-live"
        | "dot-history"
        | "chat-new"
        | "chat-select"
        | "schedule-add"
        | "schedule-calendar"
        | "gemweb-select"
        | "agy-select"
        | "orca-select"
        | "cue-select"
        | "ds-select"
        | "dot-files-preview"
        | "dot-send-files"
        | "send-files"
        | "send-image"
        | "send"
        | "dot-native-thread-read"
        | "dot-native-thread-start"
        | "dot-native-thread-resume"
        | "dot-native-turn" => Target::Account(Direct),
        "schedule-run-now" | "schedule-resume" | "schedule-rearm-once" => Target::Schedule(Direct),
        "schedule-edit" => Target::Schedule(Management),
        _ if command.starts_with("dot-native-") => {
            return Err(Error::Invalid("native CLI command; see usage"));
        }
        _ => return Err(Error::Invalid("arguments; use --help")),
    };
    match target {
        Target::Local => Ok(()),
        Target::LocalAccountWrite => {
            let raw = args.get(1).ok_or(Error::Invalid("account id"))?;
            let id = Id::parse_str(raw).map_err(|_| Error::Invalid("account id"))?;
            state.require_active_lifecycle(id)?;
            if let Ok(account) = state.account(id) {
                state.require_no_archived_alias(account)?;
            }
            Ok(())
        }
        Target::LocalScheduleWrite => {
            let raw = args.get(1).ok_or(Error::Invalid("schedule id"))?;
            let id = Id::parse_str(raw).map_err(|_| Error::Invalid("schedule id"))?;
            let schedule = state
                .schedules
                .iter()
                .find(|s| s.id == id)
                .ok_or(Error::NotFound)?;
            state.require_schedule_history_writable(&schedule.target)
        }
        Target::Account(purpose) => {
            let raw = args.get(1).ok_or(Error::Invalid("account id"))?;
            let id = Id::parse_str(raw).map_err(|_| Error::Invalid("account id"))?;
            state.active_account(id, purpose)?;
            Ok(())
        }
        Target::Schedule(purpose) => {
            let raw = args.get(1).ok_or(Error::Invalid("schedule id"))?;
            let id = Id::parse_str(raw).map_err(|_| Error::Invalid("schedule id"))?;
            let schedule = state
                .schedules
                .iter()
                .find(|s| s.id == id)
                .ok_or(Error::NotFound)?;
            state.active_account_for(&schedule.target, purpose)?;
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Delivery, Message, Provider, Role, Room, RoomMode};
    fn account(state: &mut Snapshot, name: &str) -> Id {
        let mut account =
            Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        account.remote_profile = Some(format!("fixture-{name}"));
        account.remote_room = Some(format!("fixture-room-{name}"));
        let id = account.id;
        state.add_account(account).unwrap();
        id
    }
    #[test]
    fn exact_route_use_and_detached_pins_are_rechecked() {
        let mut state = Snapshot::default();
        let a = account(&mut state, "one");
        let b = account(&mut state, "two");
        let previous = state.account(a).unwrap().clone();
        let active = state.active_account(a, RouteUse::Direct).unwrap();
        assert_eq!(active.account(), &previous);
        assert_eq!(active.owner(), RoomOwner::Direct);
        assert_eq!(active.purpose(), RouteUse::Direct);
        assert!(active.adapter().is_ok());
        assert!(
            state
                .active_account(a, RouteUse::Group(Id::new_v4()))
                .is_err()
        );
        assert!(matches!(
            state.active_account(Id::new_v4(), RouteUse::Management),
            Err(Error::NotFound)
        ));
        let memory_plan = crate::dot_memory_snapshot::FastMemoryPlan::new(&state, a).unwrap();
        state.account_mut(a).unwrap().remote_room = Some("new-room".into());
        assert!(matches!(
            memory_plan.collect_active(&state, None, &std::sync::atomic::AtomicBool::new(false)),
            Err(Error::Conflict)
        ));

        assert!(matches!(
            state.active_account_for(&previous, RouteUse::Direct),
            Err(Error::Conflict)
        ));
        assert!(matches!(
            state.adapter_for_active(&previous, RouteUse::Direct),
            Err(Error::Conflict)
        ));
        let group = state
            .create_owned_room("group", vec![a], RoomMode::Manual)
            .unwrap();
        assert!(state.active_account(a, RouteUse::Direct).is_err());
        assert_eq!(
            state
                .active_account(a, RouteUse::Management)
                .unwrap()
                .owner(),
            RoomOwner::Group(group)
        );
        assert!(state.active_account(a, RouteUse::Group(group)).is_ok());
        assert!(state.active_account(b, RouteUse::Group(group)).is_err());
        // Historical lookup remains available even though direct route is not.
        assert_eq!(state.account(a).unwrap().name, "one");
        state
            .rooms
            .push(Room::new("legacy duplicate", vec![a], RoomMode::Manual).unwrap());
        assert!(matches!(
            state.active_account(a, RouteUse::Management),
            Err(Error::Conflict)
        ));
        assert!(state.account(a).is_ok());
    }
    #[test]
    fn configuration_mutation_uses_active_management_not_historical_lookup() {
        let mut state = Snapshot::default();
        let a = account(&mut state, "one");
        let b = account(&mut state, "two");
        let missing = Id::new_v4();
        assert!(matches!(state.account_mut(missing), Err(Error::NotFound)));
        state.account_mut(a).unwrap().name = "Direct edit".into();
        let room = state
            .create_owned_room("group", vec![a], RoomMode::Manual)
            .unwrap();
        // A valid group owner has an account-level Management route, but
        // still no independently active direct chat.
        state.account_mut(a).unwrap().name = "Group edit".into();
        assert_eq!(state.account(a).unwrap().name, "Group edit");
        assert!(state.active_account(a, RouteUse::Direct).is_err());
        assert!(state.active_account(a, RouteUse::Group(room)).is_ok());
        state.validate().unwrap();

        let before_conflict = state.clone();
        state
            .rooms
            .push(Room::new("legacy duplicate", vec![a], RoomMode::Manual).unwrap());
        let conflicted = serde_json::to_vec(&state).unwrap();
        assert!(matches!(state.account_mut(a), Err(Error::Conflict)));
        assert_eq!(state.account(a).unwrap().name, "Group edit");
        assert_eq!(serde_json::to_vec(&state).unwrap(), conflicted);

        state = before_conflict.clone();
        let profile = state.account(a).unwrap().remote_profile.clone();
        state.account_mut(b).unwrap().remote_profile = profile;
        let conflicted = serde_json::to_vec(&state).unwrap();
        for id in [a, b] {
            assert!(matches!(state.account_mut(id), Err(Error::Conflict)));
            assert!(state.account(id).is_ok());
        }
        assert_eq!(serde_json::to_vec(&state).unwrap(), conflicted);

        state = before_conflict;
        let duplicate = state.account(a).unwrap().clone();
        state.accounts.push(duplicate);
        let conflicted = serde_json::to_vec(&state).unwrap();
        assert!(matches!(state.account_mut(a), Err(Error::Conflict)));
        assert!(state.account(a).is_ok());
        assert_eq!(serde_json::to_vec(&state).unwrap(), conflicted);
    }

    #[test]
    fn worker_pin_checks_exact_lease_cancel_route_and_credential_generation() {
        let mut state = Snapshot::default();
        let id = account(&mut state, "worker");
        let mut credentials = Credentials::default();
        credentials.set(id, "synthetic-old".into()).unwrap();
        let pin = WorkerRoutePin::capture(&state, &credentials, id, RouteUse::Direct).unwrap();
        let lease = pin.cancellation();
        assert!(pin.owns_lease(Some(&lease)));
        assert!(pin.adapter().is_ok());
        assert!(pin.credential(&state, &credentials).unwrap().is_some());
        assert!(
            pin.require_current_callback(&state, &credentials, Some(&lease))
                .is_ok()
        );
        let replacement = WorkerRoutePin::capture(&state, &credentials, id, RouteUse::Direct)
            .unwrap()
            .cancellation();
        assert!(!pin.owns_lease(Some(&replacement)));
        assert!(matches!(
            pin.require_current_callback(&state, &credentials, Some(&replacement)),
            Err(Error::Conflict)
        ));
        assert!(
            pin.require_current_callback(&state, &credentials, None)
                .is_err()
        );
        // Setting identical material keeps the same opaque generation.
        credentials.set(id, "synthetic-old".into()).unwrap();
        assert!(
            pin.require_current_callback(&state, &credentials, Some(&lease))
                .is_ok()
        );
        // Even restoring the old bytes after a rotation must not reauthorize
        // the detached worker or allow its result to populate the new session.
        credentials.set(id, "synthetic-new".into()).unwrap();
        credentials.set(id, "synthetic-old".into()).unwrap();
        assert!(matches!(
            pin.credential(&state, &credentials),
            Err(Error::Conflict)
        ));
        assert!(
            pin.require_current_callback(&state, &credentials, Some(&lease))
                .is_err()
        );
        let pin = WorkerRoutePin::capture(&state, &credentials, id, RouteUse::Direct).unwrap();
        let lease = pin.cancellation();
        state.account_mut(id).unwrap().name = "edited".into();
        assert!(
            pin.require_current_callback(&state, &credentials, Some(&lease))
                .is_err()
        );
        let pin = WorkerRoutePin::capture(&state, &credentials, id, RouteUse::Direct).unwrap();
        let lease = pin.cancellation();
        lease.store(true, Ordering::Release);
        assert!(matches!(pin.adapter(), Err(Error::Cancelled)));
        assert!(matches!(
            pin.require_current_callback(&state, &credentials, Some(&lease)),
            Err(Error::Cancelled)
        ));
    }

    #[test]
    fn profile_worker_retirement_never_consumes_replacement_or_stale_projection() {
        let mut state = Snapshot::default();
        let id = account(&mut state, "profile-worker");
        let mut credentials = Credentials::default();
        credentials.set(id, "fixture-one".into()).unwrap();
        let pin = WorkerRoutePin::capture(&state, &credentials, id, RouteUse::Management).unwrap();
        let replacement =
            WorkerRoutePin::capture(&state, &credentials, id, RouteUse::Management).unwrap();
        let mut leases = BTreeMap::from([(id, replacement.cancellation())]);
        assert!(
            pin.retire_callback(&state, &credentials, &mut leases)
                .is_none()
        );
        assert!(replacement.owns_lease(leases.get(&id)));
        credentials.set(id, "fixture-two".into()).unwrap();
        assert!(matches!(
            replacement.retire_callback(&state, &credentials, &mut leases),
            Some(Err(Error::Conflict))
        ));
        assert!(leases.is_empty());
        let valid =
            WorkerRoutePin::capture(&state, &credentials, id, RouteUse::Management).unwrap();
        leases.insert(id, valid.cancellation());
        assert!(matches!(
            valid.retire_callback(&state, &credentials, &mut leases),
            Some(Ok(()))
        ));
        assert!(leases.is_empty());
        // A cancelled read still retires its own lease but never publishes.
        let cancelled =
            WorkerRoutePin::capture(&state, &credentials, id, RouteUse::Direct).unwrap();
        let flag = cancelled.cancellation();
        flag.store(true, Ordering::Release);
        leases.insert(id, flag);
        assert!(matches!(
            cancelled.retire_callback(&state, &credentials, &mut leases),
            Some(Err(Error::Cancelled))
        ));
        assert!(leases.is_empty());
    }

    fn runtime_fixture_observation(
        state: &Snapshot,
        credentials: &Credentials,
        id: Id,
    ) -> SelectedRuntimeObservation {
        let worker = WorkerRoutePin::capture(state, credentials, id, RouteUse::Management).unwrap();
        let observed = crate::dot::RuntimeObservation {
            profile: worker.account().remote_profile.clone().unwrap(),
            room: worker.account().remote_room.clone().unwrap(),
            paused: false,
        };
        let mut leases = BTreeMap::from([(id, worker.cancellation())]);
        assert!(matches!(
            worker.retire_callback(state, credentials, &mut leases),
            Some(Ok(()))
        ));
        assert!(leases.is_empty());
        SelectedRuntimeObservation::from_worker(worker, state, credentials, observed).unwrap()
    }

    #[test]
    fn runtime_review_exact_observation_and_credential_generation() {
        let mut state = Snapshot::default();
        let id = account(&mut state, "runtime");
        let mut credentials = Credentials::default();
        credentials.set(id, "fixture-one".into()).unwrap();
        let observed = runtime_fixture_observation(&state, &credentials, id);
        let review = observed.review(&state, &credentials, true).unwrap();
        assert_eq!(review.account_id(), id);
        assert!(review.change().desired_paused());
        assert!(observed.review_current(&state, &credentials, &review));
        assert!(observed.review(&state, &credentials, false).is_err());
        let identical = runtime_fixture_observation(&state, &credentials, id);
        assert_eq!(identical.observed(), observed.observed());
        assert!(!identical.review_current(&state, &credentials, &review));
        assert!(identical.confirm(&state, &credentials, review).is_err());
        let review = observed.review(&state, &credentials, true).unwrap();
        let (worker, change) = observed.confirm(&state, &credentials, review).unwrap();
        assert!(change.matches(worker.account()));
        assert_eq!(worker.purpose, RouteUse::Management);
        assert!(!observed.route.owns_lease(Some(&worker.cancellation())));

        let reviewed = observed.review(&state, &credentials, true).unwrap();
        credentials.set(id, "fixture-two".into()).unwrap();
        credentials.set(id, "fixture-one".into()).unwrap();
        assert!(!observed.is_current(&state, &credentials));
        assert!(!observed.review_current(&state, &credentials, &reviewed));
        assert!(observed.confirm(&state, &credentials, reviewed).is_err());
        let mut leases = BTreeMap::from([(id, worker.cancellation())]);
        assert!(matches!(
            worker.retire_callback(&state, &credentials, &mut leases),
            Some(Err(Error::Conflict))
        ));
        assert!(leases.is_empty());
    }

    #[test]
    fn runtime_management_review_requires_exact_profile_and_continuous_group_epoch() {
        let mut state = Snapshot::default();
        let id = account(&mut state, "runtime");
        let other = account(&mut state, "other");
        let mut credentials = Credentials::default();
        let route =
            WorkerRoutePin::capture(&state, &credentials, id, RouteUse::Management).unwrap();
        let valid = crate::dot::RuntimeObservation {
            profile: route.account().remote_profile.clone().unwrap(),
            room: route.account().remote_room.clone().unwrap(),
            paused: false,
        };
        assert!(
            SelectedRuntimeObservation::from_worker(route, &state, &credentials, valid.clone())
                .is_err()
        );
        credentials.set(id, "fixture".into()).unwrap();
        let wrong = crate::dot::RuntimeObservation {
            room: "wrong".into(),
            ..valid.clone()
        };
        let worker =
            WorkerRoutePin::capture(&state, &credentials, id, RouteUse::Management).unwrap();
        assert!(
            SelectedRuntimeObservation::from_worker(worker, &state, &credentials, wrong).is_err()
        );
        let direct = WorkerRoutePin::capture(&state, &credentials, id, RouteUse::Direct).unwrap();
        assert!(
            SelectedRuntimeObservation::from_worker(direct, &state, &credentials, valid).is_err()
        );
        let group = state
            .create_owned_room("group", vec![id, other], RoomMode::Manual)
            .unwrap();
        let observed = runtime_fixture_observation(&state, &credentials, id);
        let review = observed.review(&state, &credentials, true).unwrap();
        assert!(observed.review_current(&state, &credentials, &review));
        state.remove_owned_member(group, id).unwrap();
        state.add_owned_member(group, id).unwrap();
        assert!(!observed.is_current(&state, &credentials));
        assert!(observed.confirm(&state, &credentials, review).is_err());
    }

    #[test]
    fn worker_management_group_epoch_does_not_survive_leave_rejoin_or_alias() {
        let mut state = Snapshot::default();
        let a = account(&mut state, "one");
        let b = account(&mut state, "two");
        let credentials = Credentials::default();
        let direct = WorkerRoutePin::capture(&state, &credentials, a, RouteUse::Direct).unwrap();
        let room = state
            .create_owned_room("group", vec![a, b], RoomMode::Manual)
            .unwrap();
        assert!(
            direct
                .require_current_callback(&state, &credentials, Some(&direct.cancellation()))
                .is_err()
        );
        assert!(WorkerRoutePin::capture(&state, &credentials, a, RouteUse::Direct).is_err());
        let group =
            WorkerRoutePin::capture(&state, &credentials, a, RouteUse::Group(room)).unwrap();
        let management =
            WorkerRoutePin::capture(&state, &credentials, a, RouteUse::Management).unwrap();
        assert!(
            management
                .require_current_callback(&state, &credentials, Some(&management.cancellation()))
                .is_ok()
        );
        assert!(
            management
                .credential(&state, &credentials)
                .unwrap()
                .is_none()
        );
        state.remove_owned_member(room, a).unwrap();
        state.add_owned_member(room, a).unwrap();
        for pin in [group, management] {
            assert!(matches!(
                pin.require_current_callback(&state, &credentials, Some(&pin.cancellation())),
                Err(Error::Conflict)
            ));
        }
        let profile = state.account(a).unwrap().remote_profile.clone();
        state.account_mut(b).unwrap().remote_profile = profile;
        assert!(WorkerRoutePin::capture(&state, &credentials, a, RouteUse::Management).is_err());
        assert!(state.account(a).is_ok()); // historical lookup unaffected
    }

    #[test]
    fn exhaustive_cli_inventory_distinguishes_local_cleanup_from_active_operations() {
        let mut state = Snapshot::default();
        let a = account(&mut state, "one");
        let id = a.to_string();
        state
            .append(
                a,
                Message::new(Role::Assistant, "history".into(), None, Delivery::Accepted).unwrap(),
            )
            .unwrap();
        let schedule_id = state
            .add_schedule(
                crate::schedule::Schedule::new(
                    state.account(a).unwrap().clone(),
                    "Fixture",
                    "Paused local history",
                    0,
                    1,
                    Some(5),
                )
                .unwrap(),
            )
            .unwrap();
        let schedule_arg = schedule_id.to_string();
        let group = state
            .create_owned_room("group", vec![a], RoomMode::Manual)
            .unwrap();
        for cmd in [
            "send",
            "dot-history",
            "dot-download",
            "dot-native-turn",
            "chat-select",
            "schedule-add",
        ] {
            assert!(
                matches!(
                    preflight_cli_route(&state, &[cmd, &id]),
                    Err(Error::Conflict)
                ),
                "{cmd}"
            );
        }
        for cmd in [
            "dots",
            "dot-library",
            "dot-goal",
            "dot-auth-status",
            "models",
            "schedule-tick",
            "dot-workspace",
            "settings",
            "proxy",
        ] {
            assert!(preflight_cli_route(&state, &[cmd, &id]).is_ok(), "{cmd}");
        }
        state
            .rooms
            .push(Room::new("legacy duplicate", vec![a], RoomMode::Manual).unwrap());
        for cmd in [
            "dots",
            "dot-library",
            "dot-goal",
            "dot-auth-status",
            "models",
            "schedule-tick",
            "dot-workspace",
            "settings",
            "proxy",
        ] {
            assert!(
                matches!(
                    preflight_cli_route(&state, &[cmd, &id]),
                    Err(Error::Conflict)
                ),
                "{cmd}"
            );
        }
        for cmd in [
            "dot-outbox",
            "dot-outbox-archive",
            "dot-native-journal",
            "dot-native-export",
            "chats",
            "search",
            "transcript-json-preview",
            "schedule-history",
        ] {
            assert!(preflight_cli_route(&state, &[cmd, &id]).is_ok(), "{cmd}");
        }
        for cmd in ["schedule-pause", "schedule-delete"] {
            assert!(
                preflight_cli_route(&state, &[cmd, &schedule_arg]).is_ok(),
                "{cmd}"
            );
        }
        assert!(preflight_cli_route(&state, &["new-unknown-provider-command", &id]).is_err());
        assert_eq!(state.messages(a)[0].text, "history");
        assert_eq!(state.rooms[0].id, group);
    }
}
