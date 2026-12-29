//! Local archive/restore eligibility shared by lifecycle review and persisted
//! archive validation. This is a read-only dependency fence, not an archive
//! operation, and it never pauses, clears or retries any existing record.
use crate::{
    Account, Delivery, Error, Id, Provider, Result, Snapshot,
    room_dispatch_fence::{dot_alias, pending_account},
};
use std::collections::BTreeSet;

/// Require an exact, uniquely-owned idle local Dot account. Historical
/// owner lookup is deliberate: this same fence must work on an already
/// archived record during restore or persisted-state validation. Callers
/// separately enforce the desired archive/restore direction and activity
/// revision, and supply every current local worker/observer/draft lease.
pub(crate) fn require_archive_idle(
    state: &Snapshot,
    account: &Account,
    busy: &BTreeSet<Id>,
) -> Result<()> {
    let id = account.id;
    let mut records = state.accounts.iter().filter(|a| a.id == id);
    let current = records.next().ok_or(Error::NotFound)?;
    if id.is_nil() || records.next().is_some() || current != account {
        return Err(Error::Conflict);
    }
    if current.provider != Provider::Dot {
        return Err(Error::Unsupported);
    }
    current.validate()?;
    state.require_direct_owner(id)?;

    // Do not create a hidden direct/active alias for an archived local
    // identity. A profile OR room match is ambiguous regardless of the
    // other account's current workspace, endpoint, proxy or worker state.
    if busy.contains(&id)
        || state.accounts.iter().any(|other| dot_alias(current, other))
        || pending_account(state, id)
        || state.rooms.iter().any(|room| {
            room.members.contains(&id)
                || room.member_epochs.contains_key(&id)
                || room.member_deliveries.contains_key(&id)
                || room
                    .active
                    .iter()
                    .chain(room.queue.iter())
                    .any(|turn| turn.member == id)
                || room.messages.iter().any(|message| {
                    message.member == Some(id)
                        && matches!(message.delivery, Delivery::Pending | Delivery::Sending)
                })
        })
    {
        return Err(Error::Conflict);
    }

    // A schedule or unsent item can carry a historical Account snapshot
    // that no longer matches the current account on its own local UUID.
    // Compare both the local UUID and remote identity against those pins,
    // not just the currently configured aliases.
    let same_route = |target: &Account| target.id == id || dot_alias(current, target);
    if state.schedules.iter().any(|schedule| {
        same_route(&schedule.target) && (schedule.next_at_ms.is_some() || schedule.pending())
    }) || state
        .dot_unsent
        .items()
        .iter()
        .any(|item| same_route(item.target()))
    {
        return Err(Error::Conflict);
    }
    // Terminal direct/saved/Native Unknown, paused/consumed schedules,
    // previous group contributions and forward/projection provenance are
    // retained unchanged. Neither archive nor restore authorizes a retry.
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Conversation, Credentials, Message, Role, RoomMode, Store,
        dot_native_journal::{NativeMode, NativeState},
        schedule::Schedule,
    };

    fn dot(name: &str) -> Account {
        let mut account =
            Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        account.remote_profile = Some(format!("profile-{name}"));
        account.remote_room = Some(format!("room-{name}"));
        account
    }
    fn fixture() -> (Snapshot, Account, Account) {
        let mut state = Snapshot::default();
        let a = dot("Alpha");
        let b = dot("Beta");
        state.add_account(a.clone()).unwrap();
        state.add_account(b.clone()).unwrap();
        state
            .append(
                a.id,
                Message::new(
                    Role::Assistant,
                    "Retained private answer".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        (state, a, b)
    }
    fn allowed(state: &Snapshot, account: &Account) -> bool {
        require_archive_idle(state, account, &BTreeSet::new()).is_ok()
    }

    #[test]
    fn terminal_unknown_and_paused_history_and_former_group_author_are_retained() {
        let (mut state, a, b) = fixture();
        state
            .append(
                a.id,
                Message::new(
                    Role::User,
                    "Ambiguous direct".into(),
                    None,
                    Delivery::Unknown,
                )
                .unwrap(),
            )
            .unwrap();
        state.saved_sessions.insert(
            format!("{}:remote:old-room", a.id),
            Conversation {
                account: a.id,
                messages: vec![
                    Message::new(
                        Role::User,
                        "Ambiguous saved".into(),
                        None,
                        Delivery::Unknown,
                    )
                    .unwrap(),
                ],
            },
        );
        let group = state
            .create_owned_room("Previous group", vec![a.id, b.id], RoomMode::Manual)
            .unwrap();
        state.rooms[0].messages.push(
            Message::new(
                Role::Assistant,
                "Historical public contribution".into(),
                Some(a.id),
                Delivery::Accepted,
            )
            .unwrap(),
        );
        state.remove_owned_member(group, a.id).unwrap();
        let schedule = state
            .add_schedule(
                Schedule::new(a.clone(), "Recurring", "Historical prompt", 0, 1, Some(5)).unwrap(),
            )
            .unwrap();
        let claim = state
            .claim_schedule(schedule, 60_000, false, true)
            .unwrap()
            .unwrap();
        state
            .finish_schedule(schedule, claim.run, Err(Error::Protocol), 60_001)
            .unwrap();
        state.pause_schedule(schedule).unwrap();
        let native = state
            .native_journal
            .claim(
                &a,
                "native-thread",
                NativeMode::ExistingThread,
                "fixture-model",
                "medium",
                "Fixture prompt",
                10,
            )
            .unwrap();
        state.native_journal.recover_after_restart(20);
        assert_eq!(
            state.native_journal.get(native.id()).unwrap().state(),
            NativeState::Unknown
        );
        state.validate().unwrap();
        let before = serde_json::to_vec(&state).unwrap();
        assert!(allowed(&state, &a));
        assert_eq!(serde_json::to_vec(&state).unwrap(), before);
        assert!(state.schedules[0].next_at_ms.is_none());
        assert!(
            state
                .messages(a.id)
                .iter()
                .any(|m| m.delivery == Delivery::Unknown)
        );
        assert_eq!(state.rooms[0].members, vec![b.id]);
    }

    #[test]
    fn rejects_any_group_owner_or_pending_claim_or_enabled_schedule() {
        let (state, a, b) = fixture();
        let blocked = |s: &Snapshot| assert!(!allowed(s, &a));
        assert!(require_archive_idle(&state, &a, &BTreeSet::from([a.id])).is_err());
        let mut grouped = state.clone();
        grouped
            .create_owned_room("Current group", vec![a.id, b.id], RoomMode::Manual)
            .unwrap();
        blocked(&grouped);
        // Even malformed current queue references cannot be treated as
        // purely historical when the account no longer appears in members.
        let mut queued = state.clone();
        queued
            .create_owned_room("Other group", vec![b.id], RoomMode::Manual)
            .unwrap();
        queued.rooms[0].submit("Queued".into(), &[b.id]).unwrap();
        queued.rooms[0].queue[0].member = a.id;
        blocked(&queued);
        for delivery in [Delivery::Pending, Delivery::Sending] {
            let mut direct = state.clone();
            direct
                .append(
                    a.id,
                    Message::new(Role::User, "Pending direct".into(), None, delivery).unwrap(),
                )
                .unwrap();
            blocked(&direct);
            let mut saved = state.clone();
            saved.saved_sessions.insert(
                format!("{}:remote:old-room", a.id),
                Conversation {
                    account: a.id,
                    messages: vec![
                        Message::new(Role::User, "Pending saved".into(), None, delivery).unwrap(),
                    ],
                },
            );
            blocked(&saved);
        }
        let mut native = state.clone();
        native
            .native_journal
            .claim(
                &a,
                "native-thread",
                NativeMode::ExistingThread,
                "fixture-model",
                "medium",
                "Fixture prompt",
                10,
            )
            .unwrap();
        blocked(&native);
        let mut scheduled = state.clone();
        let sid = scheduled
            .add_schedule(
                Schedule::new(a.clone(), "Enabled", "Future prompt", 0, 1, Some(5)).unwrap(),
            )
            .unwrap();
        blocked(&scheduled);
        let _claim = scheduled
            .claim_schedule(sid, 60_000, false, true)
            .unwrap()
            .unwrap();
        scheduled.pause_schedule(sid).unwrap();
        blocked(&scheduled);
    }

    #[test]
    fn rejects_current_alias_and_stale_schedule_and_unsent_route_pins() {
        let (state, a, b) = fixture();
        for same_profile in [true, false] {
            let mut alias = state.clone();
            let old = alias.accounts.iter_mut().find(|v| v.id == b.id).unwrap();
            if same_profile {
                old.remote_profile = a.remote_profile.clone();
            } else {
                old.remote_room = a.remote_room.clone();
            }
            let route = old.clone();
            assert!(!allowed(&alias, &a));
            let sid = alias
                .add_schedule(
                    Schedule::new(route.clone(), "Old alias", "Future prompt", 0, 1, Some(5))
                        .unwrap(),
                )
                .unwrap();
            let tmp = tempfile::tempdir().unwrap();
            let store = Store::new(tmp.path().join("workspace.json"))
                .lock()
                .unwrap();
            store.save(&alias).unwrap();
            let queued = store
                .enqueue_dot_unsent(
                    &mut alias,
                    b.id,
                    &Credentials::default(),
                    "Unsent old alias".into(),
                )
                .unwrap();
            // Current route no longer aliases Alpha, but reviewed historical
            // schedule and unsent pins still refer to its remote identity.
            *alias.accounts.iter_mut().find(|v| v.id == b.id).unwrap() = b.clone();
            alias.reconcile_unsent_routes();
            assert!(alias.dot_unsent.items()[0].route_invalidated());
            assert!(!dot_alias(
                alias.account(a.id).unwrap(),
                alias.account(b.id).unwrap()
            ));
            assert!(!allowed(&alias, &a));
            // Isolate stale schedule rejection from stale queue rejection.
            let mut scheduled_only = alias.clone();
            store
                .cancel_dot_unsent(&mut scheduled_only, b.id, queued, true)
                .unwrap();
            assert!(!allowed(&scheduled_only, &a));
            scheduled_only.pause_schedule(sid).unwrap();
            assert!(allowed(&scheduled_only, &a));
            alias.pause_schedule(sid).unwrap();
            // Explicit discard elsewhere is required; this helper never
            // invalidates or deletes the queue itself.
            let before = serde_json::to_vec(&alias).unwrap();
            assert!(!allowed(&alias, &a));
            assert_eq!(serde_json::to_vec(&alias).unwrap(), before);
        }
    }
    #[test]
    fn exact_local_uuid_and_generation_independent_busy_witness() {
        let (mut state, a, b) = fixture();
        assert!(require_archive_idle(&state, &a, &BTreeSet::from([b.id])).is_ok());
        let mut stale = a.clone();
        stale.name.push_str(" stale");
        assert!(!allowed(&state, &stale));
        state.accounts.push(a.clone());
        assert!(!allowed(&state, &a));
        assert!(state.accounts.pop().is_some());
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::new(tmp.path().join("workspace.json"))
            .lock()
            .unwrap();
        let queued = store
            .enqueue_dot_unsent(
                &mut state,
                a.id,
                &Credentials::default(),
                "Local unsent".into(),
            )
            .unwrap();
        assert!(!allowed(&state, &a));
        store
            .cancel_dot_unsent(&mut state, a.id, queued, true)
            .unwrap();
        assert!(allowed(&state, &a));
    }
}
