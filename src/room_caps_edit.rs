//! Explicit reviewed local coordination limits. Adapted from BotArk's
//! RoomInspectorPanel NumberStepper/Switch controls; never resumes or dispatches.
use crate::{
    Account, Error, Id, Result, RoomMode, Snapshot, Store,
    active_route::RouteUse,
    room::{MemberEpoch, PauseReason, RelayCaps},
    room_dispatch_fence::{dot_alias, require_release},
};
use std::collections::{BTreeMap, BTreeSet};

/// Ephemeral exact idle group baseline. No provider access, no credential or
/// mutable authorization persisted. A later membership epoch cannot reuse it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomCapsScope {
    room: Id,
    name: String,
    members: Vec<(Account, MemberEpoch)>,
    mode: RoomMode,
    caps: RelayCaps,
    paused: Option<PauseReason>,
    turns: u16,
    visits: BTreeMap<Id, u8>,
    max_depth: u8,
    messages: usize,
    last_message: Option<Id>,
}
impl RoomCapsScope {
    pub fn capture(state: &Snapshot, room: Id, busy: &BTreeSet<Id>) -> Result<Self> {
        let mut groups = state.rooms.iter().filter(|r| r.id == room);
        let r = groups.next().ok_or(Error::NotFound)?;
        if groups.next().is_some() || r.members.is_empty() {
            return Err(Error::Conflict);
        }
        // Read-only, established exclusive-route/alias/live/room/account claim
        // and scheduled claimed-run fence. Does NOT release or pause anything.
        require_release(state, room, &r.members, busy)?;
        let mut members = Vec::new();
        for &member in &r.members {
            let a = state
                .active_account(member, RouteUse::Group(room))?
                .account();
            // A legacy enabled schedule is an outstanding execution policy,
            // even if not yet claimed. This editor does not pause or repin it.
            if state.schedules.iter().any(|s| {
                (s.target.id == member || dot_alias(a, &s.target))
                    && (s.next_at_ms.is_some() || s.pending())
            }) {
                return Err(Error::Conflict);
            }
            members.push((a.clone(), r.member_epoch(member)?));
        }
        Ok(Self {
            room,
            name: r.name.clone(),
            members,
            mode: r.mode,
            caps: r.caps,
            paused: r.paused,
            turns: r.turns,
            visits: r.visits.clone(),
            max_depth: r.max_depth,
            messages: r.messages.len(),
            last_message: r.messages.last().map(|m| m.id),
        })
    }
    pub fn room(&self) -> Id {
        self.room
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn mode(&self) -> RoomMode {
        self.mode
    }
    pub fn caps(&self) -> RelayCaps {
        self.caps
    }
    pub fn paused(&self) -> Option<PauseReason> {
        self.paused
    }
    pub fn matches(&self, state: &Snapshot, busy: &BTreeSet<Id>) -> bool {
        Self::capture(state, self.room, busy).is_ok_and(|current| current == *self)
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomCapsReview {
    scope: RoomCapsScope,
    candidate: RelayCaps,
}
impl RoomCapsReview {
    pub fn prepare(
        state: &Snapshot,
        scope: &RoomCapsScope,
        candidate: RelayCaps,
        busy: &BTreeSet<Id>,
    ) -> Result<Self> {
        candidate.validate()?;
        if candidate == scope.caps {
            return Err(Error::Invalid("unchanged relay limits"));
        }
        if !scope.matches(state, busy) {
            return Err(Error::Conflict);
        }
        Ok(Self {
            scope: scope.clone(),
            candidate,
        })
    }
    pub fn previous(&self) -> RelayCaps {
        self.scope.caps
    }
    pub fn candidate(&self) -> RelayCaps {
        self.candidate
    }
    fn apply(&self, state: &mut Snapshot, busy: &BTreeSet<Id>) -> Result<()> {
        // Recheck at explicit commit; current owner, epochs, previous limits,
        // counters, and all work/schedule leases must still agree.
        if !self.scope.matches(state, busy) {
            return Err(Error::Conflict);
        }
        let r = state
            .rooms
            .iter_mut()
            .find(|r| r.id == self.scope.room)
            .ok_or(Error::NotFound)?;
        r.caps = self.candidate;
        Ok(())
    }
}
impl Store {
    pub fn save_room_caps(
        &self,
        state: &mut Snapshot,
        review: &RoomCapsReview,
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
    use crate::{Delivery, Message, Provider, Role, schedule::Schedule};
    fn fixture() -> (Snapshot, Id, Id, Id) {
        let mut s = Snapshot::default();
        let mut members = vec![];
        for name in ["A", "B"] {
            let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("profile-{name}"));
            a.remote_room = Some(format!("room-{name}"));
            members.push(a.id);
            s.add_account(a).unwrap();
        }
        let room = s
            .create_owned_room("Fixture group", members.clone(), RoomMode::Manual)
            .unwrap();
        let r = &mut s.rooms[0];
        r.messages.push(
            Message::new(
                Role::Assistant,
                "Existing group reply".into(),
                Some(members[0]),
                Delivery::Accepted,
            )
            .unwrap(),
        );
        r.turns = 7;
        r.visits.insert(members[0], 4);
        r.max_depth = 3;
        r.paused = Some(PauseReason::TurnLimit);
        (s, room, members[0], members[1])
    }
    fn proposal() -> RelayCaps {
        RelayCaps {
            max_hops: 2,
            max_revisits: 1,
            max_turns: 5,
            allow_return: false,
        }
    }
    #[test]
    fn caps_exact_atomic_commit_preserves_pause_history_and_all_counters() {
        let (mut s, room, a, _) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("caps.json");
        let st = Store::new(path.clone()).lock().unwrap();
        // A previously paused schedule is preserved, not rearmed.
        let mut schedule = Schedule::new(
            s.account(a).unwrap().clone(),
            "paused legacy schedule",
            "text",
            1000,
            60,
            None,
        )
        .unwrap();
        schedule.pause();
        s.schedules.push(schedule);
        // A retained durable deletion marker is a history fence and not
        // a message to resurrect. Exact caps-only commit leaves it intact.
        let account = s.account(a).unwrap().clone();
        let tombstone = crate::dot_tombstone::RemoteTombstone::from_wire(&account,
            &serde_json::json!({"id":"deleted-before-review","room_id":"room-A","deleted_at":"2026-01-01T00:00:05Z"}))
            .unwrap().unwrap();
        s.dot_tombstones.insert(&account, tombstone).unwrap();
        st.save(&s).unwrap();
        let before = serde_json::to_value(&s).unwrap();
        let busy = BTreeSet::new();
        let scope = RoomCapsScope::capture(&s, room, &busy).unwrap();
        let review = RoomCapsReview::prepare(&s, &scope, proposal(), &busy).unwrap();
        assert!(
            Store::new(dir.path().join("unlocked.json"))
                .save_room_caps(&mut s, &review, &busy)
                .is_err()
        );
        assert_eq!(serde_json::to_value(&s).unwrap(), before);
        st.save_room_caps(&mut s, &review, &busy).unwrap();
        let mut expected = before;
        expected["rooms"][0]["caps"] = serde_json::to_value(proposal()).unwrap();
        assert_eq!(serde_json::to_value(&s).unwrap(), expected);
        let raw: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(raw, expected);
        assert!(st.save_room_caps(&mut s, &review, &busy).is_err());
        assert_eq!(serde_json::to_value(&s).unwrap(), expected);
    }
    #[test]
    fn caps_review_rejects_stale_owner_epoch_busy_active_queue_claim_schedule_and_bounds() {
        let (s, room, a, b) = fixture();
        let idle = BTreeSet::new();
        let scope = RoomCapsScope::capture(&s, room, &idle).unwrap();
        let review = RoomCapsReview::prepare(&s, &scope, proposal(), &idle).unwrap();
        for busy in [room, a, b] {
            assert!(RoomCapsScope::capture(&s, room, &BTreeSet::from([busy])).is_err());
            assert!(!scope.matches(&s, &BTreeSet::from([busy])));
        }
        for candidate in [
            RelayCaps {
                max_hops: 0,
                ..proposal()
            },
            RelayCaps {
                max_revisits: 11,
                ..proposal()
            },
            RelayCaps {
                max_turns: 101,
                ..proposal()
            },
            scope.caps(),
        ] {
            assert!(RoomCapsReview::prepare(&s, &scope, candidate, &idle).is_err());
        }
        let mut changed = s.clone();
        changed.remove_owned_member(room, b).unwrap();
        changed.add_owned_member(room, b).unwrap();
        assert!(!scope.matches(&changed, &idle));
        assert!(review.apply(&mut changed, &idle).is_err());
        let mut changed = s.clone();
        changed.rooms[0].paused = None;
        assert!(!scope.matches(&changed, &idle));
        let mut changed = s.clone();
        changed.rooms[0].mode = RoomMode::Autonomous;
        assert!(!scope.matches(&changed, &idle));
        let mut changed = s.clone();
        changed.rooms[0]
            .submit("new explicit prompt".into(), &[a])
            .unwrap();
        assert!(RoomCapsScope::capture(&changed, room, &idle).is_err());
        changed.rooms[0].next_turn().unwrap();
        assert!(RoomCapsScope::capture(&changed, room, &idle).is_err());
        let mut changed = s.clone();
        changed
            .append(
                a,
                Message::new(Role::User, "Pending direct".into(), None, Delivery::Sending).unwrap(),
            )
            .unwrap();
        assert!(RoomCapsScope::capture(&changed, room, &idle).is_err());
        let mut changed = s.clone();
        changed.schedules.push(
            Schedule::new(
                s.account(a).unwrap().clone(),
                "active legacy",
                "text",
                1000,
                60,
                None,
            )
            .unwrap(),
        );
        assert!(RoomCapsScope::capture(&changed, room, &idle).is_err());
    }
}
