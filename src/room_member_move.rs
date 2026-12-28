//! Explicit local group-to-group ownership transfer. Both edits happen on
//! one scratch snapshot; a direct route is never published between them.
use crate::{
    Account, Error, Id, MemberEpoch, Result, Snapshot, Store,
    active_route::RouteUse,
    group_address::group_alias,
    room_dispatch_fence::{prepare_acquisition, prepare_release},
};
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Roster {
    room: Id,
    name: String,
    members: Vec<(Account, MemberEpoch)>,
}
impl Roster {
    fn capture(state: &Snapshot, room: Id) -> Result<Self> {
        let mut groups = state.rooms.iter().filter(|r| r.id == room);
        let r = groups.next().ok_or(Error::NotFound)?;
        if groups.next().is_some() {
            return Err(Error::Conflict);
        }
        let members = r
            .members
            .iter()
            .map(|&member| {
                let a = state.active_account(member, RouteUse::Group(room))?;
                Ok((a.account().clone(), r.member_epoch(member)?))
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            room,
            name: r.name.clone(),
            members,
        })
    }
}

/// Review of exactly the displayed member and ordered rosters. Ephemeral;
/// no raw credential, network request or authorized dispatch is persisted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomMemberMoveReview {
    id: Id,
    source: Roster,
    destination: Roster,
    member: Id,
}
impl RoomMemberMoveReview {
    pub fn prepare(
        state: &Snapshot,
        source: Id,
        member: Id,
        destination: Id,
        busy: &BTreeSet<Id>,
    ) -> Result<Self> {
        if source == destination {
            return Err(Error::Invalid("same group"));
        }
        let review = Self {
            id: Id::new_v4(),
            source: Roster::capture(state, source)?,
            destination: Roster::capture(state, destination)?,
            member,
        };
        // Validate the complete transfer before presenting the review.
        // This scratch copy, including its temporary DM route, is never
        // saved, used for a request, or exposed to the application.
        let mut scratch = state.clone();
        review.apply(&mut scratch, busy)?;
        Ok(review)
    }

    pub fn id(&self) -> Id {
        self.id
    }
    pub fn source(&self) -> Id {
        self.source.room
    }
    pub fn source_name(&self) -> &str {
        &self.source.name
    }
    pub fn destination(&self) -> Id {
        self.destination.room
    }
    pub fn destination_name(&self) -> &str {
        &self.destination.name
    }
    pub fn member(&self) -> Id {
        self.member
    }
    pub fn member_name(&self) -> &str {
        self.source
            .members
            .iter()
            .find(|(a, _)| a.id == self.member)
            .map(|(a, _)| a.name.as_str())
            .unwrap_or_default()
    }

    fn apply(&self, scratch: &mut Snapshot, busy: &BTreeSet<Id>) -> Result<()> {
        if self.source == self.destination
            || Roster::capture(scratch, self.source())? != self.source
            || Roster::capture(scratch, self.destination())? != self.destination
        {
            return Err(Error::Conflict);
        }
        let moved = self
            .source
            .members
            .iter()
            .find(|(a, _)| a.id == self.member)
            .ok_or(Error::Conflict)?;
        let alias = group_alias(&moved.0.name).to_lowercase();
        if alias.is_empty()
            || self
                .destination
                .members
                .iter()
                .any(|(a, _)| a.id == self.member || group_alias(&a.name).to_lowercase() == alias)
        {
            return Err(Error::Conflict);
        }
        let members = [self.member];
        // All room/account/remote-alias in-flight and durable claim fences;
        // enabled legacy schedules stay paused even after this move.
        prepare_release(scratch, self.source(), &members, busy)?;
        scratch.remove_owned_member(self.source(), self.member)?;
        prepare_acquisition(scratch, Some(self.destination()), &members, busy)?;
        scratch.add_owned_member(self.destination(), self.member)?;
        scratch.require_group_owner(self.destination(), self.member)?;
        scratch.validate()
    }
}

impl Store {
    /// Save both ownership edits in one transaction before replacing the
    /// published snapshot. Caller includes all live/observation/worker
    /// leases (including cancelling operations) and verifies the GUI review.
    pub fn save_room_member_move(
        &self,
        state: &mut Snapshot,
        review: &RoomMemberMoveReview,
        busy: &BTreeSet<Id>,
    ) -> Result<()> {
        let mut next = state.clone();
        review.apply(&mut next, busy)?;
        self.save(&next)?;
        *state = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Delivery, Message, Provider, Role, RoomMode, room::PauseReason,
        room_projected_provenance::ProjectionProvenance, schedule::Schedule,
    };

    fn fixture() -> (Snapshot, Id, Id, Id, Id) {
        let mut state = Snapshot::default();
        let mut ids = Vec::new();
        for name in ["Alpha", "Beta"] {
            let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("profile-{name}"));
            a.remote_room = Some(format!("room-{name}"));
            ids.push(a.id);
            state.add_account(a).unwrap();
        }
        let source = state
            .create_owned_room("Source", vec![ids[0]], RoomMode::Manual)
            .unwrap();
        let target = state
            .create_owned_room("Target", vec![ids[1]], RoomMode::Manual)
            .unwrap();
        (state, source, target, ids[0], ids[1])
    }
    fn open(state: &Snapshot) -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(state).unwrap();
        (dir, store)
    }
    fn json(state: &Snapshot) -> serde_json::Value {
        serde_json::to_value(state).unwrap()
    }

    #[test]
    fn atomic_move_archives_source_preserves_provenance_and_keeps_dm_hidden() {
        let (mut state, source, target, member, other) = fixture();
        let old_epoch = state.rooms[0].member_epoch(member).unwrap();
        let account = state.account(member).unwrap().clone();
        let private = Message::new(
            Role::Assistant,
            "private local history".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        state.append(member, private.clone()).unwrap();
        let mut canonical = Message::new(
            Role::Assistant,
            "old public source".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        canonical.remote_id = Some("message-accepted".into());
        state.append(member, canonical.clone()).unwrap();
        let mut row = Message::new(
            Role::Assistant,
            canonical.text.clone(),
            Some(member),
            Delivery::Accepted,
        )
        .unwrap();
        row.remote_id = canonical.remote_id.clone();
        row.created_at_ms = canonical.created_at_ms;
        let stamp = ProjectionProvenance::new(&account, old_epoch, &canonical).unwrap();
        state.rooms[0].projection_provenance.insert(row.id, stamp);
        state.rooms[0].messages.push(row);
        let legacy_schedule =
            Schedule::new(account, "legacy enabled", "local fixture", 1000, 1, Some(1)).unwrap();
        state.schedules.push(legacy_schedule);
        state.set_room_pinned(source, false, true).unwrap();
        let (_dir, store) = open(&state);
        let before = json(&state);
        let idle = BTreeSet::new();
        let review = RoomMemberMoveReview::prepare(&state, source, member, target, &idle).unwrap();
        assert_eq!(review.source_name(), "Source");
        assert_eq!(review.destination_name(), "Target");
        assert_eq!(review.member_name(), "Alpha");
        assert_eq!(json(&state), before);
        assert!(
            Store::new(store.path().with_file_name("unlocked.json"))
                .save_room_member_move(&mut state, &review, &idle)
                .is_err()
        );
        assert_eq!(json(&state), before);
        store
            .save_room_member_move(&mut state, &review, &idle)
            .unwrap();
        let restored = store.load().unwrap();
        assert_eq!(json(&restored), json(&state));
        assert!(restored.require_direct_owner(member).is_err());
        assert!(restored.require_group_owner(source, member).is_err());
        assert!(restored.require_group_owner(target, member).is_ok());
        assert!(restored.rooms[0].members.is_empty());
        assert_eq!(restored.rooms[0].paused, Some(PauseReason::Stopped));
        assert!(restored.rooms[0].member_epoch(member).is_err());
        assert_eq!(restored.rooms[0].messages.len(), 1);
        assert_eq!(
            json(&restored)["rooms"][0]["projection_provenance"],
            before["rooms"][0]["projection_provenance"]
        );
        assert_eq!(
            json(&restored)["rooms"][0]["messages"],
            before["rooms"][0]["messages"]
        );
        assert_eq!(restored.rooms[1].members, vec![other, member]);
        assert_ne!(
            restored.rooms[1].member_epoch(member).unwrap().id,
            old_epoch.id
        );
        assert!(
            restored.rooms[1].messages.is_empty()
                && restored.rooms[1].projection_provenance.is_empty()
        );
        assert_eq!(json(&restored)["conversations"], before["conversations"]);
        let mut paused_schedule = before["schedules"].clone();
        paused_schedule[0]["next_at_ms"] = serde_json::Value::Null;
        assert_eq!(json(&restored)["schedules"], paused_schedule);
        assert!(restored.is_room_pinned(source));
        let committed = json(&state);
        assert!(
            store
                .save_room_member_move(&mut state, &review, &idle)
                .is_err()
        );
        assert_eq!(json(&state), committed);
    }

    #[test]
    fn stale_rosters_busy_and_queued_claims_reject_without_mutation() {
        let (state, source, target, member, other) = fixture();
        let idle = BTreeSet::new();
        let review = RoomMemberMoveReview::prepare(&state, source, member, target, &idle).unwrap();
        assert!(RoomMemberMoveReview::prepare(&state, source, member, source, &idle).is_err());
        for id in [source, target, member, other] {
            let mut changed = state.clone();
            let (_dir, store) = open(&changed);
            let before = json(&changed);
            assert!(
                store
                    .save_room_member_move(&mut changed, &review, &BTreeSet::from([id]))
                    .is_err()
            );
            assert_eq!(json(&changed), before);
            assert_eq!(json(&store.load().unwrap()), before);
        }
        for room in [0, 1] {
            let mut changed = state.clone();
            let target_member = changed.rooms[room].members[0];
            changed.rooms[room]
                .submit("queued".into(), &[target_member])
                .unwrap();
            let before = json(&changed);
            let (_dir, store) = open(&changed);
            assert!(
                store
                    .save_room_member_move(&mut changed, &review, &idle)
                    .is_err()
            );
            assert_eq!(json(&changed), before);
        }
        // Durable work can remain after a worker lease is gone.
        for id in [member, other] {
            let mut changed = state.clone();
            changed
                .append(
                    id,
                    Message::new(Role::User, "pending".into(), None, Delivery::Pending).unwrap(),
                )
                .unwrap();
            let before = json(&changed);
            let (_dir, store) = open(&changed);
            assert!(
                store
                    .save_room_member_move(&mut changed, &review, &idle)
                    .is_err()
            );
            assert_eq!(json(&changed), before);
        }
        let mut changed = state.clone();
        changed.remove_owned_member(target, other).unwrap();
        changed.add_owned_member(target, other).unwrap();
        let before = json(&changed);
        let (_dir, store) = open(&changed);
        assert!(
            store
                .save_room_member_move(&mut changed, &review, &idle)
                .is_err()
        );
        assert_eq!(json(&changed), before);
        let mut changed = state.clone();
        changed.remove_owned_member(source, member).unwrap();
        changed.add_owned_member(source, member).unwrap();
        let (_dir, store) = open(&changed);
        assert!(
            store
                .save_room_member_move(&mut changed, &review, &idle)
                .is_err()
        );
    }

    #[test]
    fn rejects_alias_and_full_destination_before_review() {
        let (mut state, source, target, member, other) = fixture();
        let idle = BTreeSet::new();
        state.account_mut(other).unwrap().name = "ALPHA".into();
        assert!(RoomMemberMoveReview::prepare(&state, source, member, target, &idle).is_err());
        state.account_mut(other).unwrap().name = "Beta".into();
        let mut alias = state.account(member).unwrap().clone();
        alias.id = Id::new_v4();
        alias.name = "alias".into();
        assert!(state.add_account(alias.clone()).is_err());
        // Legacy malformed state cannot be used as a transfer bypass.
        state.accounts.push(alias.clone());
        assert!(RoomMemberMoveReview::prepare(&state, source, member, target, &idle).is_err());
        state.accounts.retain(|a| a.id != alias.id);
        for i in 0..31 {
            let a = Account::new(
                &format!("Other {i}"),
                Provider::Dot,
                Provider::Dot.default_url(),
                "",
            )
            .unwrap();
            let id = a.id;
            state.add_account(a).unwrap();
            state.add_owned_member(target, id).unwrap();
        }
        assert_eq!(state.rooms[1].members.len(), 32);
        assert!(RoomMemberMoveReview::prepare(&state, source, member, target, &idle).is_err());
    }
}
