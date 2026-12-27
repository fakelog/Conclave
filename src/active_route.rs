//! Centralized active-route lookup for operations, distinct from historical
//! account lookup. This stage deliberately does NOT persist an archive flag:
//! GUI, detached worker leases, vault restoration and store-level admission
//! still require a complete audit before an actual deactivation is possible.
use crate::{Account, Adapter, Error, Id, Result, Snapshot, room_ownership::RoomOwner};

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
