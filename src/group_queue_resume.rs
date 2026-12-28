//! Explicit local continuation of untouched group targets after an unknown
//! delivery. Adapted from BotArk's Resume queue control. Clearing the local
//! hold NEVER retries the prior turn, submits anything, or advances the queue.
use crate::{
    Account, Credentials, Delivery, Error, Id, Message, PauseReason, Result, Role, Snapshot, Store,
    group_goal_strip::GroupGoalStrip, group_queue_removal::GroupQueueRemovalPin,
};
use ring::digest::{SHA256, digest};
use std::collections::BTreeSet;

/// A snapshot of the current paused FIFO and durable local evidence. No
/// credential bytes, provider access, or Debug of the group prompt.
#[derive(Clone, PartialEq, Eq)]
pub struct GroupQueueResumePin {
    queue: GroupQueueRemovalPin,
    goal: GroupGoalStrip,
    evidence: Vec<(Id, Id, [u8; 32])>,
    targets: Vec<String>,
}

fn local_plain_unknown(row: &Message, member: Id) -> bool {
    row.role == Role::User
        && row.member == Some(member)
        && row.delivery == Delivery::Unknown
        && !row.id.is_nil()
        && row.remote_id.is_none()
        && !row.final_deliverable
        && row.image.is_none()
        && row.dot_image_approval.is_none()
        && row.dot_attachments.is_empty()
        && row.dot_observation.is_none()
        && row.dot_file_upload.is_none()
        && row.dot_reply_send.is_none()
        && row.outbox_reviewed_at_ms.is_none()
}

impl GroupQueueResumePin {
    pub fn capture(
        state: &Snapshot,
        credentials: &Credentials,
        room: Id,
        busy: &BTreeSet<Id>,
    ) -> Result<Self> {
        let mut groups = state.rooms.iter().filter(|r| r.id == room);
        let r = groups.next().ok_or(Error::NotFound)?;
        if groups.next().is_some()
            || r.paused != Some(PauseReason::DeliveryUnknown)
            || r.active.is_some()
            || r.queue.is_empty()
            || r.queue.len() > 32
            || usize::from(r.turns).saturating_add(r.queue.len()) > usize::from(r.caps.max_turns)
        {
            return Err(Error::Conflict);
        }
        r.caps.validate()?;
        // Reuse the established exact local queue/owner/epochs/credential
        // generation/busy/alias fence, including all queue IDs being absent
        // from canonical/saved histories and accepted delivery records.
        let head = r.queue.front().ok_or(Error::Conflict)?;
        let queue = GroupQueueRemovalPin::capture(state, credentials, room, head.id, busy)?;
        let goal = GroupGoalStrip::capture(state, room)?.ok_or(Error::Conflict)?;
        let prompt_id = goal.message().ok_or(Error::Conflict)?;
        let prompt = r
            .messages
            .iter()
            .find(|m| m.id == prompt_id)
            .ok_or(Error::Conflict)?;
        let pending: BTreeSet<_> = r.queue.iter().map(|t| t.member).collect();
        if prompt.created_at_ms == 0
            || pending.len() != r.queue.len()
            || r.queue.iter().any(|t| {
                t.depth != 0
                    || t.invoked_by.is_some()
                    || t.prompt != prompt.text
                    || r.forward_provenance.iter().any(|p| p.turn == t.id)
            })
        {
            return Err(Error::Conflict);
        }
        // A real Dot failure has already removed the claim from the FIFO
        // and records a local Unknown group-origin user row. Require durable
        // evidence with exact current member and public batch text/boundary.
        // Legacy rows lack a failure-to-batch link: do not infer any remote
        // result or claim that a particular old row caused this pause. The
        // action can only change the hold on distinct, never-claimed rows.
        let mut evidence = Vec::new();
        let mut seen = BTreeSet::new();
        for &member in &r.members {
            let epoch = r.member_epoch(member)?;
            for row in state.messages(member).iter().filter(|m| {
                local_plain_unknown(m, member)
                    && m.created_at_ms >= epoch.joined_at_ms
                    && m.created_at_ms >= prompt.created_at_ms
                    && m.text == prompt.text
            }) {
                if pending.contains(&member)
                    || evidence.iter().any(|(id, _, _)| *id == member)
                    || !seen.insert(row.id)
                    || r.messages.iter().any(|m| m.id == row.id)
                {
                    return Err(Error::Conflict);
                }
                let bytes = serde_json::to_vec(row).map_err(|_| Error::Local)?;
                let sha: [u8; 32] = digest(&SHA256, &bytes)
                    .as_ref()
                    .try_into()
                    .map_err(|_| Error::Local)?;
                evidence.push((member, row.id, sha));
            }
        }
        if evidence.is_empty() {
            return Err(Error::Conflict);
        }
        let targets = r
            .queue
            .iter()
            .map(|t| state.account(t.member).map(|a| a.name.clone()))
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            queue,
            goal,
            evidence,
            targets,
        })
    }
    pub fn room(&self) -> Id {
        self.queue.room()
    }
    pub fn room_name(&self) -> &str {
        self.queue.room_name()
    }
    pub fn count(&self) -> usize {
        self.targets.len()
    }
    pub fn head_account(&self) -> &Account {
        self.queue.account()
    }
    /// Only local names of the remaining reviewed target rows, in FIFO order.
    pub fn targets(&self) -> &[String] {
        &self.targets
    }
    pub fn current(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        busy: &BTreeSet<Id>,
    ) -> bool {
        Self::capture(state, credentials, self.room(), busy).is_ok_and(|now| now == *self)
    }
}
pub struct GroupQueueResumeReview {
    id: Id,
    pin: GroupQueueResumePin,
}
impl GroupQueueResumeReview {
    pub fn prepare(
        pin: GroupQueueResumePin,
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
    pub fn pin(&self) -> &GroupQueueResumePin {
        &self.pin
    }
}
impl Store {
    /// Clear only the local DeliveryUnknown hold on the explicitly reviewed
    /// untouched FIFO. Unknown history stays Unknown; no worker is admitted.
    /// Persist before publishing, and preserve ordinary restart no-replay.
    pub fn confirm_group_queue_resume(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        review: &GroupQueueResumeReview,
        expected_review: Id,
        busy: &BTreeSet<Id>,
    ) -> Result<()> {
        if review.id != expected_review || !review.pin.current(state, credentials, busy) {
            return Err(Error::Conflict);
        }
        let mut next = state.clone();
        let room = next
            .rooms
            .iter_mut()
            .find(|r| r.id == review.pin.room())
            .ok_or(Error::NotFound)?;
        room.paused = None;
        self.save(&next)?;
        *state = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Provider, RoomMode};

    fn account(name: &str) -> Account {
        let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some(format!("profile-{name}"));
        a.remote_room = Some(format!("room-{name}"));
        a
    }
    fn fixture() -> (tempfile::TempDir, Store, Snapshot, Id, [Id; 3], Id) {
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::new(tmp.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut s = Snapshot::default();
        let accounts = [account("Alpha"), account("Beta"), account("Gamma")];
        let ids = accounts.each_ref().map(|a| a.id);
        for a in accounts {
            s.add_account(a).unwrap();
        }
        s.append(
            ids[0],
            Message::new(
                Role::Assistant,
                "Private retained history".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
        let room = s
            .create_owned_room("Synthetic group", ids.to_vec(), RoomMode::Manual)
            .unwrap();
        s.rooms[0]
            .submit("Exact public brief".into(), &ids)
            .unwrap();
        store.save(&s).unwrap();
        // The production durable claim and completion path, synthetic failure
        // injected at the existing unit-only fixture seam before any adapter.
        let dispatch = store
            .claim_dot_room_turn(&mut s, room, true)
            .unwrap()
            .unwrap();
        let failed = dispatch.turn();
        assert_eq!(dispatch.account().id, ids[0]);
        let completion = dispatch.send_via_fixture(|_, _| Err(Error::Protocol));
        assert!(store.finish_dot_room_dispatch(&mut s, completion).is_err());
        assert_eq!(s.rooms[0].paused, Some(PauseReason::DeliveryUnknown));
        assert_eq!(s.rooms[0].queue.len(), 2);
        assert_eq!(
            s.messages(ids[0]).last().unwrap().delivery,
            Delivery::Unknown
        );
        (tmp, store, s, room, ids, failed)
    }
    fn review(s: &Snapshot, room: Id, credentials: &Credentials) -> GroupQueueResumeReview {
        let busy = BTreeSet::new();
        let pin = GroupQueueResumePin::capture(s, credentials, room, &busy).unwrap();
        GroupQueueResumeReview::prepare(pin, s, credentials, &busy).unwrap()
    }
    #[test]
    fn actual_failed_claim_resume_only_clears_hold_never_retries_or_dispatches() {
        let (_tmp, store, mut s, room, [a, b, c], failed) = fixture();
        let credentials = Credentials::default();
        let busy = BTreeSet::new();
        let before = std::fs::read(store.path()).unwrap();
        let reviewed = review(&s, room, &credentials);
        assert_eq!(
            reviewed.pin().targets(),
            &["Beta".to_owned(), "Gamma".to_owned()]
        );
        assert_eq!(reviewed.pin().head_account().id, b);
        assert_eq!(reviewed.pin().count(), 2);
        assert!(
            store
                .claim_dot_room_turn(&mut s, room, true)
                .unwrap()
                .is_none()
        );
        assert_eq!(std::fs::read(store.path()).unwrap(), before);
        let mut expected = s.clone();
        expected.rooms[0].paused = None;
        assert!(
            store
                .confirm_group_queue_resume(&mut s, &credentials, &reviewed, Id::new_v4(), &busy)
                .is_err()
        );
        assert_eq!(std::fs::read(store.path()).unwrap(), before);
        store
            .confirm_group_queue_resume(&mut s, &credentials, &reviewed, reviewed.id(), &busy)
            .unwrap();
        assert_eq!(
            serde_json::to_vec(&s).unwrap(),
            serde_json::to_vec(&expected).unwrap()
        );
        let raw: Snapshot = serde_json::from_slice(&std::fs::read(store.path()).unwrap()).unwrap();
        assert_eq!(
            serde_json::to_vec(&raw).unwrap(),
            serde_json::to_vec(&expected).unwrap()
        );
        assert!(s.messages(b).is_empty() && s.messages(c).is_empty());
        let unknown = s.messages(a).iter().find(|m| m.id == failed).unwrap();
        assert_eq!(unknown.delivery, Delivery::Unknown);
        assert!(s.rooms[0].queue.iter().all(|t| t.id != failed));
        // A restart still abandons unclaimed work instead of resending.
        let mut recovered = store.load().unwrap();
        assert!(recovered.rooms[0].queue.is_empty());
        assert_eq!(
            recovered
                .messages(a)
                .iter()
                .find(|m| m.id == failed)
                .unwrap()
                .delivery,
            Delivery::Unknown
        );
        assert!(
            store
                .claim_dot_room_turn(&mut recovered, room, true)
                .unwrap()
                .is_none()
        );
        // A second explicit Next admission in the original live session is
        // separate from resume and claims only the exact untouched Beta ID.
        let next = s.rooms[0].queue[0].id;
        let dispatch = store
            .claim_dot_room_turn(&mut s, room, true)
            .unwrap()
            .unwrap();
        assert_eq!(dispatch.turn(), next);
        assert_eq!(dispatch.account().id, b);
        assert_ne!(dispatch.turn(), failed);
        assert_eq!(
            s.messages(a)
                .iter()
                .find(|m| m.id == failed)
                .unwrap()
                .delivery,
            Delivery::Unknown
        );
        assert!(s.messages(c).is_empty());
    }

    #[test]
    fn stale_queue_pause_route_credential_caps_unknown_history_and_busy_refuse() {
        let (_tmp, store, s, room, [a, b, _], failed) = fixture();
        let mut credentials = Credentials::default();
        let busy = BTreeSet::new();
        let reviewed = review(&s, room, &credentials);
        let before = std::fs::read(store.path()).unwrap();
        let mut cases = Vec::new();
        let mut changed = s.clone();
        changed.rooms[0].queue.swap(0, 1);
        cases.push(changed);
        let mut changed = s.clone();
        changed.rooms[0].queue[1].prompt.push_str(" changed");
        cases.push(changed);
        let mut changed = s.clone();
        changed.rooms[0].queue[1].depth = 1;
        cases.push(changed);
        let mut changed = s.clone();
        changed.rooms[0].paused = Some(PauseReason::ProviderError);
        cases.push(changed);
        let mut changed = s.clone();
        changed.rooms[0].caps.max_turns = 1;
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
        alias.remote_room = changed.account(a).unwrap().remote_room.clone();
        changed.accounts.push(alias);
        cases.push(changed);
        let mut changed = s.clone();
        changed
            .conversations
            .get_mut(&a)
            .unwrap()
            .messages
            .retain(|m| m.id != failed);
        cases.push(changed);
        let mut changed = s.clone();
        let mut fake = Message::new(
            Role::User,
            "Exact public brief".into(),
            Some(b),
            Delivery::Unknown,
        )
        .unwrap();
        fake.id = changed.rooms[0].queue[0].id;
        changed.append(b, fake).unwrap();
        cases.push(changed);
        let mut changed = s.clone();
        changed.rooms[0].paused = None;
        changed.rooms[0].next_turn().unwrap().unwrap();
        cases.push(changed);
        for mut changed in cases {
            let snapshot = serde_json::to_vec(&changed).unwrap();
            assert!(
                store
                    .confirm_group_queue_resume(
                        &mut changed,
                        &credentials,
                        &reviewed,
                        reviewed.id(),
                        &busy
                    )
                    .is_err()
            );
            assert_eq!(serde_json::to_vec(&changed).unwrap(), snapshot);
            assert_eq!(std::fs::read(store.path()).unwrap(), before);
        }
        for lease in [room, a, b] {
            let mut state = s.clone();
            assert!(
                store
                    .confirm_group_queue_resume(
                        &mut state,
                        &credentials,
                        &reviewed,
                        reviewed.id(),
                        &BTreeSet::from([lease])
                    )
                    .is_err()
            );
        }
        credentials.set(b, "synthetic-local-token".into()).unwrap();
        let mut changed = s.clone();
        assert!(
            store
                .confirm_group_queue_resume(
                    &mut changed,
                    &credentials,
                    &reviewed,
                    reviewed.id(),
                    &busy
                )
                .is_err()
        );
        assert_eq!(std::fs::read(store.path()).unwrap(), before);
    }

    #[test]
    fn cannot_resume_fabricated_pause_or_inferred_relay_even_with_old_unknown() {
        let (_tmp, _store, mut s, room, [a, _, _], failed) = fixture();
        let credentials = Credentials::default();
        let busy = BTreeSet::new();
        let mut changed = s.clone();
        changed.rooms[0].queue[0].invoked_by = Some(a);
        assert!(GroupQueueResumePin::capture(&changed, &credentials, room, &busy).is_err());
        let mut changed = s.clone();
        changed.rooms[0].queue[0].member = a;
        assert!(GroupQueueResumePin::capture(&changed, &credentials, room, &busy).is_err());
        s.conversations
            .get_mut(&a)
            .unwrap()
            .messages
            .retain(|m| m.id != failed);
        assert!(GroupQueueResumePin::capture(&s, &credentials, room, &busy).is_err());
        let mut unrelated = Message::new(
            Role::User,
            "Exact public brief".into(),
            None,
            Delivery::Unknown,
        )
        .unwrap();
        unrelated.created_at_ms = s.rooms[0].messages[0].created_at_ms;
        s.append(a, unrelated).unwrap();
        assert!(GroupQueueResumePin::capture(&s, &credentials, room, &busy).is_err());
    }
}
