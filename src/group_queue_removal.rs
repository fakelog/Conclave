//! Explicit removal of one unclaimed local Dot group turn. Adapted from
//! BotArk's non-sending room outbox Delete action. No dispatch, remote Stop,
//! history rewrite, credential lookup, or automatic advancement.
use crate::{
    Account, Credentials, Delivery, Error, Id, MemberEpoch, Provider, Result, RoomTurn, Snapshot,
    Store,
    active_route::RouteUse,
    group_dispatch_checklist::DispatchChecklist,
    room_dispatch_fence::{dot_alias, pending_account},
};
use ring::digest::{SHA256, digest};
use std::collections::BTreeSet;

/// Paint-time exact queue identity. No Debug of prompts or route details.
#[derive(Clone, PartialEq, Eq)]
pub struct GroupQueueRemovalPin {
    room: Id,
    room_name: String,
    members: Vec<(Account, MemberEpoch, Option<Id>)>,
    queue_sha: [u8; 32],
    turn: RoomTurn,
    position: usize,
    count: usize,
}

impl GroupQueueRemovalPin {
    pub fn capture(
        state: &Snapshot,
        credentials: &Credentials,
        room: Id,
        turn: Id,
        busy: &BTreeSet<Id>,
    ) -> Result<Self> {
        let mut groups = state.rooms.iter().filter(|r| r.id == room);
        let r = groups.next().ok_or(Error::NotFound)?;
        if room.is_nil()
            || turn.is_nil()
            || groups.next().is_some()
            || r.members.is_empty()
            || r.members.len() > 32
            || r.active.is_some()
            || r.queue.is_empty()
            || r.queue.len() > 100
            || busy.contains(&room)
            || r.messages
                .iter()
                .any(|m| matches!(m.delivery, Delivery::Pending | Delivery::Sending))
        {
            return Err(Error::Conflict);
        }
        // Bound and verify every queue ID, prompt, owner and member epoch
        // before hashing. A queued UUID cannot be a recorded delivery.
        if r.queue
            .iter()
            .any(|t| t.prompt.trim().is_empty() || t.prompt.len() > crate::MAX_TEXT || t.depth > 15)
        {
            return Err(Error::Conflict);
        }
        DispatchChecklist::capture(state, room)?;
        let queue_ids: BTreeSet<_> = r.queue.iter().map(|t| t.id).collect();
        if r.messages.iter().any(|m| queue_ids.contains(&m.id))
            || r.member_deliveries
                .values()
                .any(|delivery| queue_ids.contains(&delivery.turn))
        {
            return Err(Error::Conflict);
        }
        let mut members = Vec::new();
        for &member in &r.members {
            let account = state
                .active_account(member, RouteUse::Group(room))?
                .account();
            if account.provider != Provider::Dot
                || state.accounts.iter().any(|other| {
                    dot_alias(account, other)
                        || (other.id == member
                            && (busy.contains(&other.id) || pending_account(state, other.id)))
                })
                || state
                    .messages(member)
                    .iter()
                    .any(|m| queue_ids.contains(&m.id))
                || state
                    .saved_sessions
                    .values()
                    .filter(|s| s.account == member)
                    .any(|s| s.messages.iter().any(|m| queue_ids.contains(&m.id)))
                || state.schedules.iter().any(|s| {
                    (s.target.id == member || dot_alias(account, &s.target)) && s.pending()
                })
            {
                return Err(Error::Conflict);
            }
            members.push((
                account.clone(),
                r.member_epoch(member)?,
                credentials.generation(member),
            ));
        }
        let (position, selected) = r
            .queue
            .iter()
            .enumerate()
            .find(|(_, t)| t.id == turn)
            .ok_or(Error::NotFound)?;
        // Include ordering, pause, relay policy, counters and handoff
        // provenance. History itself is preserved from the current state.
        let bytes = serde_json::to_vec(&(
            &r.queue,
            r.paused,
            r.mode,
            r.caps,
            r.turns,
            &r.visits,
            r.max_depth,
            &r.member_deliveries,
            &r.forward_provenance,
            r.messages.len(),
            r.messages.last().map(|m| m.id),
        ))
        .map_err(|_| Error::Local)?;
        let queue_sha = digest(&SHA256, &bytes)
            .as_ref()
            .try_into()
            .map_err(|_| Error::Local)?;
        Ok(Self {
            room,
            room_name: r.name.clone(),
            members,
            queue_sha,
            turn: selected.clone(),
            position,
            count: r.queue.len(),
        })
    }
    pub fn room(&self) -> Id {
        self.room
    }
    pub fn room_name(&self) -> &str {
        &self.room_name
    }
    pub fn turn(&self) -> Id {
        self.turn.id
    }
    pub fn account(&self) -> &Account {
        // capture validated every queued target's membership.
        &self
            .members
            .iter()
            .find(|(a, _, _)| a.id == self.turn.member)
            .expect("verified member")
            .0
    }
    pub fn prompt(&self) -> &str {
        &self.turn.prompt
    }
    pub fn position(&self) -> usize {
        self.position + 1
    }
    pub fn count(&self) -> usize {
        self.count
    }
    pub fn current(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        busy: &BTreeSet<Id>,
    ) -> bool {
        Self::capture(state, credentials, self.room, self.turn.id, busy)
            .is_ok_and(|now| now == *self)
    }
}

/// A fresh explicit local removal confirmation, not a send authorization.
pub struct GroupQueueRemovalReview {
    id: Id,
    pin: GroupQueueRemovalPin,
}
impl GroupQueueRemovalReview {
    pub fn prepare(
        pin: GroupQueueRemovalPin,
        state: &Snapshot,
        credentials: &Credentials,
        busy: &BTreeSet<Id>,
    ) -> Result<Self> {
        if !pin.current(state, credentials, busy) {
            return Err(Error::Conflict);
        }
        Ok(Self {
            id: Id::new_v4(),
            pin,
        })
    }
    pub fn id(&self) -> Id {
        self.id
    }
    pub fn pin(&self) -> &GroupQueueRemovalPin {
        &self.pin
    }
}
impl Store {
    /// Remove exactly the approved unclaimed row. Leave all accepted/private
    /// messages, relay counters, pause, and reviewed handoff records intact.
    /// Only publish the cloned state after the ordinary durable Store save.
    pub fn confirm_group_queue_removal(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        review: &GroupQueueRemovalReview,
        expected_review: Id,
        busy: &BTreeSet<Id>,
    ) -> Result<()> {
        let pin = &review.pin;
        if expected_review != review.id || !pin.current(state, credentials, busy) {
            return Err(Error::Conflict);
        }
        let mut next = state.clone();
        let r = next
            .rooms
            .iter_mut()
            .find(|r| r.id == pin.room)
            .ok_or(Error::NotFound)?;
        if r.queue.remove(pin.position).as_ref() != Some(&pin.turn) {
            return Err(Error::Conflict);
        }
        self.save(&next)?;
        *state = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Message, PauseReason, Role, RoomMode, room_forward::ForwardDraft};

    fn account(name: &str) -> Account {
        let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some(format!("profile-{name}"));
        a.remote_room = Some(format!("room-{name}"));
        a
    }
    fn fixture() -> (tempfile::TempDir, Store, Snapshot, Id, Id, Id, Id) {
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::new(tmp.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut s = Snapshot::default();
        let a = account("Alpha");
        let b = account("Beta");
        let (a_id, b_id) = (a.id, b.id);
        s.add_account(a).unwrap();
        s.add_account(b).unwrap();
        s.append(
            a_id,
            Message::new(
                Role::Assistant,
                "PRIVATE history".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
        let room = s
            .create_owned_room("Synthetic", vec![a_id, b_id], RoomMode::Manual)
            .unwrap();
        s.rooms[0]
            .submit("Public task".into(), &[a_id, b_id])
            .unwrap();
        let turn = s.rooms[0].queue[1].id;
        s.rooms[0].paused = Some(PauseReason::ProviderError);
        store.save(&s).unwrap();
        (tmp, store, s, room, a_id, b_id, turn)
    }
    fn review(
        state: &Snapshot,
        room: Id,
        turn: Id,
        credentials: &Credentials,
    ) -> GroupQueueRemovalReview {
        let busy = BTreeSet::new();
        let pin = GroupQueueRemovalPin::capture(state, credentials, room, turn, &busy).unwrap();
        GroupQueueRemovalReview::prepare(pin, state, credentials, &busy).unwrap()
    }

    #[test]
    fn removes_only_exact_fifo_row_preserves_pause_and_all_history() {
        let (_tmp, store, mut s, room, _, b, turn) = fixture();
        let credentials = Credentials::default();
        let busy = BTreeSet::new();
        let mut expected = s.clone();
        expected.rooms[0].queue.remove(1);
        let reviewed = review(&s, room, turn, &credentials);
        assert_eq!(reviewed.pin().account().id, b);
        assert_eq!(reviewed.pin().position(), 2);
        assert_eq!(reviewed.pin().count(), 2);
        assert_eq!(reviewed.pin().prompt(), "Public task");
        let before = std::fs::read(store.path()).unwrap();
        assert!(
            store
                .confirm_group_queue_removal(&mut s, &credentials, &reviewed, Id::new_v4(), &busy)
                .is_err()
        );
        assert_eq!(std::fs::read(store.path()).unwrap(), before);
        store
            .confirm_group_queue_removal(&mut s, &credentials, &reviewed, reviewed.id(), &busy)
            .unwrap();
        assert_eq!(
            serde_json::to_vec(&s).unwrap(),
            serde_json::to_vec(&expected).unwrap()
        );
        let saved: Snapshot =
            serde_json::from_slice(&std::fs::read(store.path()).unwrap()).unwrap();
        assert_eq!(
            serde_json::to_vec(&saved).unwrap(),
            serde_json::to_vec(&expected).unwrap()
        );
        assert!(
            store
                .confirm_group_queue_removal(&mut s, &credentials, &reviewed, reviewed.id(), &busy)
                .is_err()
        );
        assert!(
            store
                .claim_dot_room_turn(&mut s, room, true)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn stale_queue_pause_route_generation_busy_alias_or_claim_reject_without_write() {
        let (_tmp, store, s, room, a, b, turn) = fixture();
        let mut credentials = Credentials::default();
        let busy = BTreeSet::new();
        let reviewed = review(&s, room, turn, &credentials);
        let bytes = std::fs::read(store.path()).unwrap();
        let mut cases = Vec::new();
        let mut changed = s.clone();
        changed.rooms[0].queue.swap(0, 1);
        cases.push(changed);
        let mut changed = s.clone();
        changed.rooms[0].queue[0].prompt.push_str(" changed");
        cases.push(changed);
        let mut changed = s.clone();
        changed.rooms[0].paused = None;
        cases.push(changed);
        let mut changed = s.clone();
        changed.rooms[0].member_epochs.get_mut(&a).unwrap().id = Id::new_v4();
        cases.push(changed);
        let mut changed = s.clone();
        changed
            .accounts
            .iter_mut()
            .find(|v| v.id == b)
            .unwrap()
            .remote_room = Some("replacement".into());
        cases.push(changed);
        let mut changed = s.clone();
        let mut alias = account("Alias");
        alias.remote_profile = changed.account(a).unwrap().remote_profile.clone();
        // Model a retained legacy ownership conflict; new admission already
        // rejects insertion of this alias.
        changed.accounts.push(alias);
        cases.push(changed);
        let mut changed = s.clone();
        changed.rooms[0].paused = None;
        changed.rooms[0].next_turn().unwrap().unwrap();
        cases.push(changed);
        let mut changed = s.clone();
        let mut claim =
            Message::new(Role::User, "Public task".into(), Some(b), Delivery::Sending).unwrap();
        claim.id = turn;
        changed.append(b, claim).unwrap();
        cases.push(changed);
        for mut changed in cases {
            let old = serde_json::to_vec(&changed).unwrap();
            assert!(
                store
                    .confirm_group_queue_removal(
                        &mut changed,
                        &credentials,
                        &reviewed,
                        reviewed.id(),
                        &busy
                    )
                    .is_err()
            );
            assert_eq!(serde_json::to_vec(&changed).unwrap(), old);
            assert_eq!(std::fs::read(store.path()).unwrap(), bytes);
        }
        for lease in [room, a, b] {
            let mut state = s.clone();
            assert!(
                store
                    .confirm_group_queue_removal(
                        &mut state,
                        &credentials,
                        &reviewed,
                        reviewed.id(),
                        &BTreeSet::from([lease])
                    )
                    .is_err()
            );
        }
        credentials.set(a, "synthetic-local-token".into()).unwrap();
        let mut state = s.clone();
        assert!(
            store
                .confirm_group_queue_removal(
                    &mut state,
                    &credentials,
                    &reviewed,
                    reviewed.id(),
                    &busy
                )
                .is_err()
        );
        assert_eq!(std::fs::read(store.path()).unwrap(), bytes);
    }

    #[test]
    fn withdrawn_reviewed_handoff_remains_historical_provenance_without_send() {
        let (_tmp, store, mut s, room, a, b, _) = fixture();
        s.rooms[0].queue.clear();
        s.rooms[0].paused = None;
        let mut source = Message::new(
            Role::Assistant,
            "Public observed response".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        source.remote_id = Some("source-public".into());
        s.append(a, source.clone()).unwrap();
        source.id = Id::new_v4();
        source.member = Some(a);
        let source_id = source.id;
        s.rooms[0].messages.push(source);
        store.save(&s).unwrap();
        let draft = ForwardDraft::prepare(&s, room, source_id, b).unwrap();
        let record = store
            .queue_group_forward(&mut s, draft, true, &BTreeSet::new())
            .unwrap();
        let credentials = Credentials::default();
        let reviewed = review(&s, room, record.turn, &credentials);
        let mut expected = s.clone();
        expected.rooms[0].queue.clear();
        store
            .confirm_group_queue_removal(
                &mut s,
                &credentials,
                &reviewed,
                reviewed.id(),
                &BTreeSet::new(),
            )
            .unwrap();
        assert_eq!(
            serde_json::to_vec(&s).unwrap(),
            serde_json::to_vec(&expected).unwrap()
        );
        assert_eq!(s.rooms[0].forward_provenance, vec![record]);
        assert!(
            store
                .claim_dot_room_turn(&mut s, room, true)
                .unwrap()
                .is_none()
        );
        assert!(s.messages(b).is_empty());
    }
}
