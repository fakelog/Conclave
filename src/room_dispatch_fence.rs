//! Pure route fences. Callers mutate a scratch Snapshot, persist it, and
//! only then publish ownership. Busy IDs include account and room leases.
use crate::{Account, Delivery, Error, Id, Provider, Result, Snapshot};
use std::collections::BTreeSet;

/// Conservative remote identity alias check. A matching opaque Dot profile
/// OR room ID cannot be hidden behind a different local UUID/workspace/proxy.
pub fn dot_alias(a: &Account, b: &Account) -> bool {
    a.id != b.id
        && a.provider == Provider::Dot
        && b.provider == Provider::Dot
        && (a
            .remote_profile
            .as_ref()
            .is_some_and(|id| b.remote_profile.as_ref() == Some(id))
            || a.remote_room
                .as_ref()
                .is_some_and(|id| b.remote_room.as_ref() == Some(id)))
}
fn owners(s: &Snapshot, member: Id) -> impl Iterator<Item = Id> + '_ {
    s.rooms
        .iter()
        .filter(move |r| r.members.contains(&member))
        .map(|r| r.id)
}
fn has_alias(s: &Snapshot, a: &Account) -> bool {
    s.accounts.iter().any(|b| dot_alias(a, b))
}

/// Include the direct live observer even while its cancellation is signalled.
/// Only actual worker completion removes this lease. Ownership edits must
/// not publish a new route while the old socket is unwinding.
pub fn include_live_lease(
    busy: impl IntoIterator<Item = Id>,
    live_member: Option<Id>,
) -> BTreeSet<Id> {
    let mut ids: BTreeSet<_> = busy.into_iter().collect();
    ids.extend(live_member);
    ids
}

/// Gate direct send, history, watch, live, profile/session switch, and
/// schedule admission **before** transport or transcript mutation.
pub fn require_direct(s: &Snapshot, member: Id) -> Result<()> {
    s.active_account(member, crate::active_route::RouteUse::Direct)
        .map(|_| ())
}
/// Gate group dispatch and observation application; never select first owner
/// from a conflicting legacy multi-group state.
pub fn require_group_member(s: &Snapshot, room: Id, member: Id) -> Result<()> {
    s.active_account(member, crate::active_route::RouteUse::Group(room))
        .map(|_| ())
}

/// Native turns and local native-option reservations are independent
/// durable wire locks, not transcript rows.
pub fn active_wire_claim(s: &Snapshot, id: Id) -> bool {
    s.native_journal.active_account(id) || s.option_send_journal.active_account(id)
}
/// A local option claim blocks route mutation even through an alias.
pub(crate) fn option_claim_on_route(s: &Snapshot, id: Id) -> bool {
    s.option_send_journal.active_account(id)
        || s.account(id).is_ok_and(|a| {
            s.accounts
                .iter()
                .any(|other| dot_alias(a, other) && s.option_send_journal.active_account(other.id))
        })
}
pub(crate) fn pending_account(s: &Snapshot, id: Id) -> bool {
    s.option_send_journal.active_account(id) || pending_account_without_option(s, id)
}
pub(crate) fn pending_account_without_option(s: &Snapshot, id: Id) -> bool {
    s.native_journal.active_account(id)
        || s.messages(id)
            .iter()
            .any(|m| matches!(m.delivery, Delivery::Pending | Delivery::Sending))
        || s.saved_sessions
            .values()
            .filter(|c| c.account == id)
            .any(|c| {
                c.messages
                    .iter()
                    .any(|m| matches!(m.delivery, Delivery::Pending | Delivery::Sending))
            })
        || s.schedules
            .iter()
            .any(|job| job.target.id == id && job.pending())
}
/// Exact direct owner plus the durable outbound lock for its remote Dot
/// aliases. Unknown/finished history is evidence, not an active claim.
/// In-memory observer/worker leases are checked separately by the owner.
pub fn require_direct_write_idle(s: &Snapshot, id: Id) -> Result<()> {
    let account = s
        .active_account(id, crate::active_route::RouteUse::Direct)?
        .account();
    if s.accounts
        .iter()
        .filter(|other| other.id == id || dot_alias(account, other))
        .any(|other| pending_account(s, other.id))
    {
        return Err(Error::Conflict);
    }
    Ok(())
}
fn room_idle(s: &Snapshot, room: Id, busy: &BTreeSet<Id>) -> Result<()> {
    let r = s
        .rooms
        .iter()
        .find(|r| r.id == room)
        .ok_or(Error::NotFound)?;
    if busy.contains(&room)
        || r.active.is_some()
        || !r.queue.is_empty()
        || r.messages
            .iter()
            .any(|m| matches!(m.delivery, Delivery::Pending | Delivery::Sending))
        || r.members
            .iter()
            .any(|member| busy.contains(member) || pending_account(s, *member))
    {
        Err(Error::Conflict)
    } else {
        Ok(())
    }
}
/// A group attachment read must not overlap durable group/member claims.
/// The UI separately owns the in-memory member and group worker leases.
pub(crate) fn require_group_attachment_idle(s: &Snapshot, room: Id, member: Id) -> Result<()> {
    require_group_member(s, room, member)?;
    room_idle(s, room, &BTreeSet::new())
}
fn pause_schedules(s: &mut Snapshot, members: &BTreeSet<Id>) -> usize {
    let mut paused = 0;
    for job in &mut s.schedules {
        if members.contains(&job.target.id) && job.next_at_ms.is_some() {
            job.pause();
            paused += 1;
        }
    }
    paused
}

/// Validate acquisition before adding a new room or adding new members to
/// an existing group. Pause their enabled direct schedules in the same
/// scratch snapshot, after every precondition passes. Existing group must
/// be idle; busy includes stopped-but-not-yet-completed account/room tasks.
/// A caller must fence watchers and reject active composer drafts too.
pub fn prepare_acquisition(
    s: &mut Snapshot,
    existing_room: Option<Id>,
    new_members: &[Id],
    busy: &BTreeSet<Id>,
) -> Result<usize> {
    let members: BTreeSet<_> = new_members.iter().copied().collect();
    if members.is_empty() || members.len() != new_members.len() || members.len() > 32 {
        return Err(Error::Conflict);
    }
    if let Some(room) = existing_room {
        room_idle(s, room, busy)?;
        let r = s
            .rooms
            .iter()
            .find(|r| r.id == room)
            .ok_or(Error::NotFound)?;
        if r.members.len().saturating_add(members.len()) > 32 {
            return Err(Error::Limit);
        }
        for id in &r.members {
            require_group_member(s, room, *id)?;
        }
    }
    for &id in &members {
        require_direct(s, id)?;
        let a = s.account(id)?;
        if busy.contains(&id) || pending_account(s, id) || has_alias(s, a) {
            return Err(Error::Conflict);
        }
    }
    Ok(pause_schedules(s, &members))
}

/// Explicit release/repair may remove a conflicted legacy membership but
/// cannot dispatch. Require all affected room workers to be idle, even if
/// Stop cleared active/queue before the worker actually completed.
pub fn require_release(s: &Snapshot, room: Id, members: &[Id], busy: &BTreeSet<Id>) -> Result<()> {
    let unique: BTreeSet<_> = members.iter().copied().collect();
    if unique.is_empty() || unique.len() != members.len() {
        return Err(Error::Conflict);
    }
    room_idle(s, room, busy)?;
    for id in unique {
        let a = s.account(id)?;
        if !owners(s, id).any(|owner| owner == room) {
            return Err(Error::Conflict);
        }
        for other in s.accounts.iter().filter(|b| b.id == id || dot_alias(a, b)) {
            if busy.contains(&other.id) || pending_account(s, other.id) {
                return Err(Error::Conflict);
            }
            for owner in owners(s, other.id) {
                room_idle(s, owner, busy)?;
            }
        }
    }
    Ok(())
}
/// Pause any legacy enabled schedules, never implicitly reauthorize them
/// when a direct route is restored. Persist with the actual membership edit.
pub fn prepare_release(
    s: &mut Snapshot,
    room: Id,
    members: &[Id],
    busy: &BTreeSet<Id>,
) -> Result<usize> {
    require_release(s, room, members, busy)?;
    let mut affected: BTreeSet<_> = members.iter().copied().collect();
    for member in members {
        let a = s.account(*member)?;
        affected.extend(s.accounts.iter().filter(|b| dot_alias(a, b)).map(|b| b.id));
    }
    Ok(pause_schedules(s, &affected))
}
/// Recovery helper: pause schedules with forbidden direct ownership. Normal
/// Store recovery still resolves pending claims as unknown; never replay.
pub fn pause_group_owned_schedules(s: &mut Snapshot) -> usize {
    let blocked = s
        .schedules
        .iter()
        .filter_map(|job| {
            require_direct(s, job.target.id)
                .is_err()
                .then_some(job.target.id)
        })
        .collect();
    pause_schedules(s, &blocked)
}

#[cfg(test)]
#[path = "direct_write_alias_tests.rs"]
mod direct_write_alias_tests;
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Message, Role, Room, RoomMode, Store, schedule::Schedule};
    fn add(s: &mut Snapshot, profile: &str, room: &str) -> Id {
        let mut a = Account::new(profile, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some(profile.into());
        a.remote_room = Some(room.into());
        let id = a.id;
        s.add_account(a).unwrap();
        id
    }
    fn group(s: &mut Snapshot, members: &[Id]) -> Id {
        let room = Room::new("group", members.to_vec(), RoomMode::Manual).unwrap();
        let id = room.id;
        s.rooms.push(room);
        id
    }
    fn job(s: &mut Snapshot, member: Id) -> Id {
        let target = s.account(member).unwrap().clone();
        s.add_schedule(
            Schedule::new(target, "job", "later", crate::now_ms(), 10, Some(10)).unwrap(),
        )
        .unwrap()
    }
    #[test]
    fn acquire_durably_pauses_only_owned_schedules_without_moving_history() {
        let mut original = Snapshot::default();
        let a = add(&mut original, "dot-a", "room-a");
        let b = add(&mut original, "dot-b", "room-b");
        let m = Message::new(
            Role::Assistant,
            "old direct".into(),
            Some(a),
            Delivery::Accepted,
        )
        .unwrap();
        let mid = original.append(a, m).unwrap();
        let sa = job(&mut original, a);
        let sb = job(&mut original, b);
        let mut candidate = original.clone();
        assert_eq!(
            prepare_acquisition(&mut candidate, None, &[a], &BTreeSet::new()).unwrap(),
            1
        );
        let owner = group(&mut candidate, &[a]);
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(&candidate).unwrap();
        let mut loaded = store.load().unwrap();
        assert!(require_direct(&loaded, a).is_err());
        assert!(require_direct(&loaded, b).is_ok());
        assert!(require_group_member(&loaded, owner, a).is_ok());
        assert!(require_group_member(&loaded, owner, b).is_err());
        assert_eq!(loaded.messages(a)[0].id, mid);
        assert!(
            loaded
                .schedules
                .iter()
                .find(|s| s.id == sa)
                .unwrap()
                .next_at_ms
                .is_none()
        );
        assert!(
            loaded
                .schedules
                .iter()
                .find(|s| s.id == sb)
                .unwrap()
                .next_at_ms
                .is_some()
        );
        assert!(
            original
                .schedules
                .iter()
                .find(|s| s.id == sa)
                .unwrap()
                .next_at_ms
                .is_some()
        );
        prepare_release(&mut loaded, owner, &[a], &BTreeSet::new()).unwrap();
        loaded.rooms.retain(|r| r.id != owner);
        assert!(require_direct(&loaded, a).is_ok());
        assert_eq!(loaded.messages(a)[0].id, mid);
        assert!(
            loaded
                .schedules
                .iter()
                .find(|s| s.id == sa)
                .unwrap()
                .next_at_ms
                .is_none()
        );
    }
    #[test]
    fn blocked_batch_leaves_all_schedules_unchanged() {
        let mut s = Snapshot::default();
        let a = add(&mut s, "dot-a", "room-a");
        let b = add(&mut s, "dot-b", "room-b");
        job(&mut s, a);
        job(&mut s, b);
        assert!(prepare_acquisition(&mut s, None, &[a, b], &BTreeSet::from([b])).is_err());
        assert!(s.schedules.iter().all(|job| job.next_at_ms.is_some()));
        let m = Message::new(Role::User, "sending".into(), None, Delivery::Sending).unwrap();
        s.append(b, m).unwrap();
        assert!(prepare_acquisition(&mut s, None, &[a, b], &BTreeSet::new()).is_err());
        assert!(s.schedules.iter().all(|job| job.next_at_ms.is_some()));
    }
    #[test]
    fn active_or_stopping_direct_live_lease_blocks_ownership_until_worker_gone() {
        let mut s = Snapshot::default();
        let a = add(&mut s, "dot-a", "room-a");
        job(&mut s, a);
        let initial = serde_json::to_vec(&s).unwrap();
        let held = include_live_lease([], Some(a));
        // Cancellation must still pass Some(a); the worker remains alive.
        assert!(prepare_acquisition(&mut s, None, &[a], &held).is_err());
        assert_eq!(serde_json::to_vec(&s).unwrap(), initial);
        let released = include_live_lease([], None);
        assert_eq!(
            prepare_acquisition(&mut s, None, &[a], &released).unwrap(),
            1
        );
    }
    #[test]
    fn grouped_alias_and_distinct_local_uuid_are_rejected() {
        let mut s = Snapshot::default();
        let a = add(&mut s, "dot-a", "room-a");
        let b = add(&mut s, "dot-b", "room-a");
        assert!(dot_alias(s.account(a).unwrap(), s.account(b).unwrap()));
        assert!(prepare_acquisition(&mut s, None, &[a], &BTreeSet::new()).is_err());
        let owner = group(&mut s, &[a]); // legacy imported alias
        assert!(require_direct(&s, a).is_err());
        assert!(require_direct(&s, b).is_err());
        assert!(require_group_member(&s, owner, a).is_err());
        assert!(prepare_acquisition(&mut s, None, &[b], &BTreeSet::new()).is_err());
        assert!(prepare_release(&mut s, owner, &[a], &BTreeSet::from([b])).is_err());
        prepare_release(&mut s, owner, &[a], &BTreeSet::new()).unwrap();
        s.rooms.clear();
        assert!(require_direct(&s, b).is_ok());
    }
    #[test]
    fn legacy_conflict_repair_only_when_all_workers_idle() {
        let mut s = Snapshot::default();
        let a = add(&mut s, "dot-a", "room-a");
        let first = group(&mut s, &[a]);
        let second = group(&mut s, &[a]);
        assert!(require_direct(&s, a).is_err());
        assert!(require_group_member(&s, first, a).is_err());
        assert!(require_group_member(&s, second, a).is_err());
        assert!(prepare_release(&mut s, first, &[a], &BTreeSet::from([second])).is_err());
        assert!(prepare_release(&mut s, first, &[a], &BTreeSet::from([a])).is_err());
        prepare_release(&mut s, first, &[a], &BTreeSet::new()).unwrap();
        s.rooms.retain(|r| r.id != first);
        assert!(require_group_member(&s, second, a).is_ok());
        assert!(require_direct(&s, a).is_err());
    }
    #[test]
    fn existing_group_checks_queue_room_worker_and_duplicate_member() {
        let mut s = Snapshot::default();
        let a = add(&mut s, "dot-a", "room-a");
        let b = add(&mut s, "dot-b", "room-b");
        let owner = group(&mut s, &[a]);
        assert!(prepare_acquisition(&mut s, Some(owner), &[a], &BTreeSet::new()).is_err());
        assert!(prepare_acquisition(&mut s, Some(owner), &[b], &BTreeSet::from([owner])).is_err());
        s.rooms[0].submit("pending room".into(), &[a]).unwrap();
        assert!(prepare_acquisition(&mut s, Some(owner), &[b], &BTreeSet::new()).is_err());
        assert!(prepare_release(&mut s, owner, &[a], &BTreeSet::new()).is_err());
        s.rooms[0].stop();
        let journal = Message::new(
            Role::User,
            "durable group sending".into(),
            Some(a),
            Delivery::Sending,
        )
        .unwrap();
        s.rooms[0].messages.push(journal);
        assert!(prepare_release(&mut s, owner, &[a], &BTreeSet::new()).is_err());
        s.rooms[0].messages.last_mut().unwrap().delivery = Delivery::Unknown;
        assert!(prepare_acquisition(&mut s, Some(owner), &[b], &BTreeSet::from([owner])).is_err());
        assert!(prepare_acquisition(&mut s, Some(owner), &[b], &BTreeSet::new()).is_ok());
    }
    #[test]
    fn recovery_pauses_legacy_owned_and_alias_jobs() {
        let mut s = Snapshot::default();
        let a = add(&mut s, "dot-a", "room-a");
        let b = add(&mut s, "dot-b", "room-a");
        let c = add(&mut s, "dot-c", "room-c");
        job(&mut s, a);
        job(&mut s, b);
        job(&mut s, c);
        group(&mut s, &[a]);
        assert_eq!(pause_group_owned_schedules(&mut s), 2);
        assert_eq!(pause_group_owned_schedules(&mut s), 0);
        assert!(
            s.schedules
                .iter()
                .find(|job| job.target.id == c)
                .unwrap()
                .next_at_ms
                .is_some()
        );
    }
}
