//! Centralized active-route lookup for operations, distinct from historical
//! account lookup. This stage deliberately does NOT persist an archive flag:
//! GUI, detached worker leases, vault restoration and store-level admission
//! still require a complete audit before an actual deactivation is possible.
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
    /// The single future archive eligibility seam for account operations.
    /// Historical lookup via account() stays unchanged for validation,
    /// local search, provenance and read-only export.
    pub fn active_account(&self, id: Id, purpose: RouteUse) -> Result<ActiveAccount<'_>> {
        let mut records = self.accounts.iter().filter(|a| a.id == id);
        let account = records.next().ok_or(Error::NotFound)?;
        if records.next().is_some() {
            return Err(Error::Conflict);
        }
        account.validate()?;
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
            cancel: Arc::new(AtomicBool::new(false)),
        })
    }
    pub fn account(&self) -> &Account {
        &self.account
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
/// accidentally skip the gate. Local history/cleanup intentionally does
/// not imply an active route; existing scoped local checks still apply.
pub fn preflight_cli_route(state: &Snapshot, args: &[&str]) -> Result<()> {
    let Some(command) = args.first().copied() else {
        return Ok(());
    };
    enum Target {
        Local,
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
        | "dot-outbox-archive"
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
        | "schedule-pause"
        | "schedule-delete"
        | "dot-native-journal"
        | "dot-native-export-preview"
        | "dot-native-export"
        | "dot-native-forget" => Target::Local,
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
            "schedule-pause",
        ] {
            assert!(preflight_cli_route(&state, &[cmd, &id]).is_ok(), "{cmd}");
        }
        assert!(preflight_cli_route(&state, &["new-unknown-provider-command", &id]).is_err());
        assert_eq!(state.messages(a)[0].text, "history");
        assert_eq!(state.rooms[0].id, group);
    }
}
