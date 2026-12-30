//! One local conversation owner per configured bot account. Ownership affects
//! routing only; private history and former group history are never moved,
//! copied into prompts, erased or silently reassigned.
use crate::{Account, Delivery, Error, Id, Message, Provider, Result, Room, RoomMode, Snapshot};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// The only permitted active conversation route for an unambiguous account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum RoomOwner {
    Direct,
    Group(Id),
}

/// Legacy duplicates remain readable and repairable, not silently migrated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OwnershipConflict {
    pub account: Id,
    /// Groups implicated by duplicate membership or a Dot alias.
    pub groups: Vec<Id>,
    /// Distinct local accounts pinned to the same exact Dot profile or room.
    pub aliases: Vec<Id>,
}

fn groups_by_account(s: &Snapshot) -> BTreeMap<Id, Vec<Id>> {
    let mut groups = BTreeMap::<Id, Vec<Id>>::new();
    for room in &s.rooms {
        for &member in &room.members {
            // Count every membership, including malformed same-group duplicate.
            groups.entry(member).or_default().push(room.id);
        }
    }
    groups
}

fn dot_alias(a: &Account, b: &Account) -> bool {
    a.id != b.id
        && a.provider == Provider::Dot
        && b.provider == Provider::Dot
        && (a
            .remote_profile
            .as_ref()
            .is_some_and(|p| b.remote_profile.as_ref() == Some(p))
            || a.remote_room
                .as_ref()
                .is_some_and(|p| b.remote_room.as_ref() == Some(p)))
}

fn idle_room(r: &Room) -> Result<()> {
    if r.active.is_some() || !r.queue.is_empty() {
        Err(Error::Conflict)
    } else {
        Ok(())
    }
}

impl Snapshot {
    /// Detect ambiguous persisted memberships without modifying any records.
    /// No global uniqueness requirement is added to snapshot loading.
    pub fn room_ownership_conflicts(&self) -> Vec<OwnershipConflict> {
        let groups = groups_by_account(self);
        let mut out = Vec::new();
        for a in &self.accounts {
            let own = groups.get(&a.id).map_or(&[][..], Vec::as_slice);
            let mut implicated = own.iter().copied().collect::<BTreeSet<_>>();
            let mut aliases = BTreeSet::new();
            for other in self.accounts.iter().filter(|other| dot_alias(a, other)) {
                let theirs = groups.get(&other.id).map_or(&[][..], Vec::as_slice);
                if !own.is_empty() || !theirs.is_empty() {
                    aliases.insert(other.id);
                    implicated.extend(theirs.iter().copied());
                }
            }
            if own.len() > 1 || !aliases.is_empty() {
                out.push(OwnershipConflict {
                    account: a.id,
                    groups: implicated.into_iter().collect(),
                    aliases: aliases.into_iter().collect(),
                });
            }
        }
        out
    }

    /// Fail closed if there is no single owner. A separately configured Dot
    /// alias also cannot bypass a grouped account's ownership.
    pub fn room_owner(&self, account: Id) -> Result<RoomOwner> {
        let a = self.account(account)?;
        let groups = groups_by_account(self);
        let own = groups.get(&account).map_or(&[][..], Vec::as_slice);
        if own.len() > 1
            || self
                .accounts
                .iter()
                .any(|b| dot_alias(a, b) && (!own.is_empty() || groups.contains_key(&b.id)))
        {
            return Err(Error::Conflict);
        }
        Ok(own
            .first()
            .map_or(RoomOwner::Direct, |id| RoomOwner::Group(*id)))
    }

    /// Apply to every direct-send/remote-selection/schedule-dispatch path.
    pub fn require_direct_owner(&self, account: Id) -> Result<()> {
        if self.room_owner(account)? == RoomOwner::Direct {
            Ok(())
        } else {
            Err(Error::Conflict)
        }
    }

    /// Apply at room submit/dispatch and again before projecting async replies.
    pub fn require_group_owner(&self, room: Id, account: Id) -> Result<()> {
        if self.room_owner(account)? == RoomOwner::Group(room) {
            Ok(())
        } else {
            Err(Error::Conflict)
        }
    }

    /// Read only the current local private timeline as a UI-only archive
    /// while a group owns the account. Do not include this in room.messages,
    /// prompts, relays, export to another bot, or remote calls.
    pub fn group_private_history(&self, room: Id, account: Id) -> Result<&[Message]> {
        self.require_group_owner(room, account)?;
        Ok(self.messages(account))
    }

    fn require_owner_idle(&self, account: Id) -> Result<()> {
        self.account(account)?;
        if crate::room_dispatch_fence::active_wire_claim(self, account) {
            return Err(Error::Conflict);
        }
        let active_message =
            |m: &Message| matches!(m.delivery, Delivery::Pending | Delivery::Sending);
        if self.messages(account).iter().any(active_message)
            || self
                .saved_sessions
                .values()
                .any(|c| c.account == account && c.messages.iter().any(active_message))
            || self
                .schedules
                .iter()
                .any(|s| s.target.id == account && s.pending())
            || self
                .rooms
                .iter()
                .any(|r| r.members.contains(&account) && idle_room(r).is_err())
        {
            return Err(Error::Conflict);
        }
        Ok(())
    }

    fn require_joinable(&self, account: Id) -> Result<()> {
        self.active_account(account, crate::active_route::RouteUse::Direct)?;
        self.require_owner_idle(account)?;
        // Joining would make *any* pre-existing Dot alias a conflicting
        // direct/group or group/group route. Never silently merge identities.
        let a = self.account(account)?;
        if self.accounts.iter().any(|b| dot_alias(a, b)) {
            return Err(Error::Conflict);
        }
        Ok(())
    }

    fn known_accounts(&self) -> BTreeSet<Id> {
        self.accounts.iter().map(|a| a.id).collect()
    }

    /// Atomically validate all members before creating any room. No private
    /// history is inserted into the new group. Caller persists this operation
    /// together with membership cutoff and schedule adjustments.
    pub fn create_owned_room(
        &mut self,
        name: &str,
        members: Vec<Id>,
        mode: RoomMode,
    ) -> Result<Id> {
        if self.rooms.len() >= 512 {
            return Err(Error::Limit);
        }
        if members.is_empty()
            || members.len() > 32
            || members.iter().copied().collect::<BTreeSet<_>>().len() != members.len()
        {
            return Err(Error::Invalid("group members"));
        }
        for &member in &members {
            self.require_joinable(member)?;
        }
        let room = Room::new(name, members, mode)?;
        room.validate(&self.known_accounts())?;
        if self.rooms.iter().any(|r| r.id == room.id) {
            return Err(Error::Conflict);
        }
        let id = room.id;
        self.rooms.push(room);
        self.reconcile_unsent_routes();
        Ok(id)
    }

    /// Explicit join of one currently-direct account. A second membership,
    /// even with a different room name, is never a transfer.
    pub fn add_owned_member(&mut self, room: Id, account: Id) -> Result<()> {
        let i = self
            .rooms
            .iter()
            .position(|r| r.id == room)
            .ok_or(Error::NotFound)?;
        idle_room(&self.rooms[i])?;
        self.require_joinable(account)?;
        if self.rooms[i].members.len() >= 32 {
            return Err(Error::Limit);
        }
        let mut next = self.rooms[i].clone();
        next.members.push(account);
        next.reconcile_member_epochs(crate::now_ms());
        next.validate(&self.known_accounts())?;
        let mut staged = self.clone();
        staged.rooms[i] = next;
        staged.reconcile_group_observations()?;
        staged.reconcile_unsent_routes();
        staged.validate()?;
        *self = staged;
        Ok(())
    }

    /// Explicit, scoped exit. This can repair an otherwise ambiguous legacy
    /// account because it does not require the target group to be its unique
    /// owner. Other rooms and all message histories remain intact.
    pub fn remove_owned_member(&mut self, room: Id, account: Id) -> Result<()> {
        self.account(account)?;
        let i = self
            .rooms
            .iter()
            .position(|r| r.id == room)
            .ok_or(Error::NotFound)?;
        if !self.rooms[i].members.contains(&account) {
            return Err(Error::NotFound);
        }
        idle_room(&self.rooms[i])?;
        self.require_owner_idle(account)?;
        let mut next = self.rooms[i].clone();
        next.members.retain(|id| *id != account);
        next.reconcile_member_epochs(crate::now_ms());
        next.visits.remove(&account);
        if next.members.is_empty() {
            // An empty group is archived, not deleted. Its messages are still
            // validated against known accounts (including former members).
            next.visits.clear();
            next.paused = Some(crate::room::PauseReason::Stopped);
        }
        next.validate(&self.known_accounts())?;
        let mut staged = self.clone();
        staged.rooms[i] = next;
        staged.reconcile_group_observations()?;
        staged.reconcile_unsent_routes();
        staged.validate()?;
        *self = staged;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Conversation, Role};

    fn add(s: &mut Snapshot, name: &str) -> Id {
        let a = Account::new(
            name,
            Provider::Hermes,
            Provider::Hermes.default_url(),
            "hermes",
        )
        .unwrap();
        let id = a.id;
        s.add_account(a).unwrap();
        id
    }
    fn dot(s: &mut Snapshot, name: &str, profile: &str, room: &str) -> Id {
        let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some(profile.into());
        a.remote_room = Some(room.into());
        let id = a.id;
        s.add_account(a).unwrap();
        id
    }
    fn message(text: &str, delivery: Delivery) -> Message {
        Message::new(Role::User, text.into(), None, delivery).unwrap()
    }
    fn serialized(s: &Snapshot) -> Vec<u8> {
        serde_json::to_vec(s).unwrap()
    }

    #[test]
    fn create_join_leave_keeps_private_and_group_history_separate() {
        let mut s = Snapshot::default();
        let a = add(&mut s, "a");
        let b = add(&mut s, "b");
        s.append(a, message("private", Delivery::Accepted)).unwrap();
        let private = s.messages(a).to_vec();
        let group = s
            .create_owned_room("group", vec![a], RoomMode::Manual)
            .unwrap();
        assert_eq!(s.room_owner(a).unwrap(), RoomOwner::Group(group));
        assert_eq!(s.room_owner(b).unwrap(), RoomOwner::Direct);
        assert!(s.require_direct_owner(a).is_err());
        assert!(s.require_group_owner(group, b).is_err());
        assert_eq!(s.group_private_history(group, a).unwrap(), private);
        assert!(s.rooms[0].messages.is_empty());
        s.add_owned_member(group, b).unwrap();
        s.rooms[0].submit("group prompt only".into(), &[a]).unwrap();
        let t = s.rooms[0].next_turn().unwrap().unwrap();
        assert_eq!(t.prompt, "group prompt only");
        s.rooms[0].finish(t.id, "reply".into(), &[]).unwrap();
        let group_history = s.rooms[0].messages.clone();
        s.remove_owned_member(group, a).unwrap();
        assert_eq!(s.room_owner(a).unwrap(), RoomOwner::Direct);
        assert!(s.group_private_history(group, a).is_err());
        assert_eq!(s.messages(a), private);
        s.remove_owned_member(group, b).unwrap();
        assert_eq!(s.room_owner(b).unwrap(), RoomOwner::Direct);
        assert!(s.rooms[0].members.is_empty());
        assert_eq!(s.rooms[0].messages, group_history);
        s.validate().unwrap();
        s.add_owned_member(group, a).unwrap();
        assert_eq!(s.rooms[0].messages, group_history);
        assert_eq!(s.messages(a), private);
    }

    #[test]
    fn atomic_second_group_refusal_preserves_all_data() {
        let mut s = Snapshot::default();
        let a = add(&mut s, "a");
        let b = add(&mut s, "b");
        let c = add(&mut s, "c");
        let g1 = s
            .create_owned_room("one", vec![a], RoomMode::Manual)
            .unwrap();
        let g2 = s
            .create_owned_room("two", vec![b], RoomMode::Manual)
            .unwrap();
        let before = serialized(&s);
        assert!(
            s.create_owned_room("three", vec![c, a], RoomMode::Manual)
                .is_err()
        );
        assert!(s.add_owned_member(g2, a).is_err());
        assert!(s.add_owned_member(g1, a).is_err());
        assert!(
            s.create_owned_room("duplicate", vec![c, c], RoomMode::Manual)
                .is_err()
        );
        assert!(
            s.create_owned_room("missing", vec![Id::new_v4()], RoomMode::Manual)
                .is_err()
        );
        assert_eq!(serialized(&s), before);
        assert_eq!(s.room_owner(c).unwrap(), RoomOwner::Direct);
    }

    #[test]
    fn legacy_duplicate_is_readable_and_explicit_exit_repairs() {
        let mut s = Snapshot::default();
        let a = add(&mut s, "a");
        let b = add(&mut s, "b");
        let c = add(&mut s, "c");
        let mut one = Room::new("old one", vec![a, b], RoomMode::Manual).unwrap();
        let mut two = Room::new("old two", vec![a, c], RoomMode::Manual).unwrap();
        one.messages
            .push(message("history one", Delivery::Accepted));
        two.messages
            .push(message("history two", Delivery::Accepted));
        let (g1, g2) = (one.id, two.id);
        s.rooms = vec![one, two];
        s.validate().unwrap();
        assert!(matches!(s.room_owner(a), Err(Error::Conflict)));
        assert!(s.require_direct_owner(a).is_err());
        assert!(s.require_group_owner(g1, a).is_err());
        assert!(s.require_group_owner(g2, a).is_err());
        assert_eq!(s.room_ownership_conflicts().len(), 1);
        let before = s
            .rooms
            .iter()
            .map(|r| r.messages.clone())
            .collect::<Vec<_>>();
        s.remove_owned_member(g2, a).unwrap();
        assert!(s.room_ownership_conflicts().is_empty());
        assert_eq!(s.room_owner(a).unwrap(), RoomOwner::Group(g1));
        assert_eq!(
            s.rooms
                .iter()
                .map(|r| r.messages.clone())
                .collect::<Vec<_>>(),
            before
        );
        s.validate().unwrap();
    }

    #[test]
    fn dot_alias_profile_or_room_refuses_mutations_and_legacy_routes() {
        for same_profile in [true, false] {
            let mut s = Snapshot::default();
            let a = dot(&mut s, "a", "p", "r");
            let b = if same_profile {
                dot(&mut s, "b", "p", "r-other")
            } else {
                dot(&mut s, "b", "p-other", "r")
            };
            let c = add(&mut s, "safe");
            let group = s
                .create_owned_room("existing", vec![c], RoomMode::Manual)
                .unwrap();
            let before = serialized(&s);
            assert!(
                s.create_owned_room("bad", vec![a], RoomMode::Manual)
                    .is_err()
            );
            assert!(
                s.create_owned_room("bad", vec![a, b], RoomMode::Manual)
                    .is_err()
            );
            assert!(s.add_owned_member(group, b).is_err());
            assert_eq!(serialized(&s), before);
            // Legacy state: configured alias is direct but real remote route
            // belongs to a grouped local UUID. Both must fail closed.
            s.rooms[0].members.push(a);
            s.validate().unwrap();
            assert!(s.room_owner(a).is_err());
            assert!(s.room_owner(b).is_err());
            assert!(s.require_direct_owner(b).is_err());
            assert!(s.require_group_owner(group, a).is_err());
            let conflicts = s.room_ownership_conflicts();
            assert_eq!(conflicts.len(), 2);
            assert!(
                conflicts
                    .iter()
                    .all(|x| x.groups == [group] && x.aliases.len() == 1)
            );
            s.remove_owned_member(group, a).unwrap();
            assert_eq!(s.room_owner(a).unwrap(), RoomOwner::Direct);
            assert_eq!(s.room_owner(b).unwrap(), RoomOwner::Direct);
            assert!(s.room_ownership_conflicts().is_empty());
        }
    }

    #[test]
    fn claimed_schedule_blocks_join_until_resolved() {
        let mut s = Snapshot::default();
        let a = add(&mut s, "a");
        let schedule = crate::schedule::Schedule::new(
            s.account(a).unwrap().clone(),
            "timer",
            "private scheduled prompt",
            0,
            1,
            Some(1),
        )
        .unwrap();
        let id = schedule.id;
        s.schedules.push(schedule);
        let dispatch = s.claim_schedule(id, 60_000, false, true).unwrap().unwrap();
        let before = serialized(&s);
        assert!(
            s.create_owned_room("blocked", vec![a], RoomMode::Manual)
                .is_err()
        );
        assert_eq!(serialized(&s), before);
        s.finish_schedule(
            id,
            dispatch.run,
            Ok(crate::SendOutcome::Reply("private reply".into())),
            60_001,
        )
        .unwrap();
        let history = s.messages(a).to_vec();
        let group = s
            .create_owned_room("joined", vec![a], RoomMode::Manual)
            .unwrap();
        assert_eq!(s.group_private_history(group, a).unwrap(), history);
        assert!(s.rooms[0].messages.is_empty());
        assert_eq!(s.schedules[0].history.len(), 1);
    }

    #[test]
    fn ownership_changes_refuse_active_or_queued_room_and_inflight_dm() {
        let mut s = Snapshot::default();
        let a = add(&mut s, "a");
        let b = add(&mut s, "b");
        let c = add(&mut s, "c");
        let group = s
            .create_owned_room("group", vec![a], RoomMode::Manual)
            .unwrap();
        let m = s.append(b, message("pending", Delivery::Pending)).unwrap();
        assert!(s.add_owned_member(group, b).is_err());
        s.transition(b, m, Delivery::Cancelled).unwrap();
        s.saved_sessions.insert(
            format!("{c}:local"),
            Conversation {
                account: c,
                messages: vec![message("saved pending", Delivery::Sending)],
            },
        );
        assert!(s.add_owned_member(group, c).is_err());
        let a_prompt = "queued".to_string();
        s.rooms[0].submit(a_prompt, &[a]).unwrap();
        assert!(s.add_owned_member(group, b).is_err());
        assert!(s.remove_owned_member(group, a).is_err());
        s.rooms[0].next_turn().unwrap();
        assert!(s.remove_owned_member(group, a).is_err());
        s.rooms[0].stop();
        s.add_owned_member(group, b).unwrap();
        s.remove_owned_member(group, a).unwrap();
    }
}
