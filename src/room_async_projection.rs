//! Pure, transactional projection of exact Dot DM observations into the
//! exclusive owning local group. Calpico/Celsius provide message identity,
//! not a causal reply-to-local-turn relationship. No transport, send,
//! Room::finish, queue/counter advancement, or automatic relay occurs here.
use crate::{
    Account, Delivery, Error, Id, Message, Provider, Result, Role, Snapshot,
    dot::{HistoryPage, Merge, valid_id},
    dot_celsius::CelsiusObservation,
};
use std::collections::BTreeMap;

/// Pin the same account/profile/remote room and exclusive local group owner as
/// the observer. Cutoff must be recorded when the member joined; never infer
/// it from the earliest response or from the current time after a page loads.
#[derive(Debug, Clone)]
pub struct RoomProjection {
    account: Account,
    owner: Id,
    ownership_start_ms: u64,
    epoch: crate::MemberEpoch,
}
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ProjectionMerge {
    pub history: Merge,
    pub group: Merge,
}
impl RoomProjection {
    pub fn capture(
        state: &Snapshot,
        member: Id,
        owner: Id,
        ownership_start_ms: u64,
    ) -> Result<Self> {
        let account = state.account(member)?.clone();
        if ownership_start_ms == 0
            || account.provider != Provider::Dot
            || !account.remote_profile.as_deref().is_some_and(valid_id)
            || !account.remote_room.as_deref().is_some_and(valid_id)
        {
            return Err(Error::Invalid(
                "exact group member and ownership cutoff required",
            ));
        }
        state.require_group_owner(owner, member)?;
        let epoch = state
            .rooms
            .iter()
            .find(|room| room.id == owner)
            .ok_or(Error::Conflict)?
            .member_epoch(member)?;
        if epoch.joined_at_ms != ownership_start_ms {
            return Err(Error::Conflict);
        }
        let pin = Self {
            account,
            owner,
            ownership_start_ms,
            epoch,
        };
        pin.owner_index(state)?;
        Ok(pin)
    }
    pub fn member(&self) -> Id {
        self.account.id
    }
    pub fn owner(&self) -> Id {
        self.owner
    }
    fn owner_index(&self, state: &Snapshot) -> Result<usize> {
        state.require_group_owner(self.owner, self.member())?;
        if state.account(self.member())? != &self.account {
            return Err(Error::Conflict);
        }
        let mut owners = state
            .rooms
            .iter()
            .enumerate()
            .filter(|(_, room)| room.members.contains(&self.member()));
        let Some((index, room)) = owners.next() else {
            return Err(Error::Conflict);
        };
        if room.id != self.owner
            || owners.next().is_some()
            || room.member_epoch(self.member())? != self.epoch
        {
            return Err(Error::Conflict);
        }
        Ok(index)
    }

    /// Atomic source history merge + group projection by provider remote ID.
    /// Caller persists the resulting snapshot only once, then replaces its UI
    /// state. A failed validation leaves the caller's state untouched.
    pub fn merge_page(&self, state: &mut Snapshot, page: HistoryPage) -> Result<ProjectionMerge> {
        // An exact after cursor corresponding to a group-owned, accepted
        // user dispatch establishes ordering even when an incoming timestamp
        // is unavailable. It is not causal reply correlation.
        let after_owned_boundary = page.after().is_some_and(|after| {
            state.dot_message_deleted_at(self.member(), after).is_none()
                && state
                    .rooms
                    .iter()
                    .find(|room| room.id == self.owner)
                    .and_then(|room| room.member_deliveries.get(&self.member()))
                    .is_some_and(|delivery| {
                        delivery.epoch == self.epoch.id
                            && delivery.remote_id == after
                            && state.messages(self.member()).iter().any(|m| {
                                m.id == delivery.turn
                                    && m.remote_id.as_deref() == Some(after)
                                    && m.role == Role::User
                                    && m.member == Some(self.member())
                                    && m.delivery == Delivery::Accepted
                            })
                    })
        });
        self.transaction(state, after_owned_boundary, |next| {
            next.merge_dot_page(self.member(), page)
        })
    }
    /// Same transaction for a scoped Celsius observation. Activity never
    /// changes a transcript or the active/queued turn state.
    pub fn merge_celsius(
        &self,
        state: &mut Snapshot,
        observation: CelsiusObservation,
    ) -> Result<ProjectionMerge> {
        if matches!(
            &observation.event,
            crate::dot_celsius::CelsiusEvent::RefreshHint
        ) {
            // A signal carries no row or projection evidence. Validate its
            // exact current local scope, then leave all group state intact.
            self.owner_index(state)?;
            if observation.account != self.member()
                || self.account.remote_profile.as_deref() != Some(observation.profile.as_str())
                || self.account.remote_room.as_deref() != Some(observation.room.as_str())
            {
                return Err(Error::Conflict);
            }
            return Ok(ProjectionMerge::default());
        }
        self.transaction(state, false, |next| {
            next.merge_celsius_observation(self.member(), observation)
        })
    }
    fn transaction(
        &self,
        state: &mut Snapshot,
        after_owned_boundary: bool,
        merge: impl FnOnce(&mut Snapshot) -> Result<Merge>,
    ) -> Result<ProjectionMerge> {
        self.owner_index(state)?;
        let mut next = state.clone();
        let history = merge(&mut next)?;
        let group = self.project_verified_merge(state, &mut next, after_owned_boundary)?;
        next.validate()?;
        *state = next;
        Ok(ProjectionMerge { history, group })
    }

    fn project_verified_merge(
        &self,
        before: &Snapshot,
        after: &mut Snapshot,
        after_owned_boundary: bool,
    ) -> Result<Merge> {
        self.owner_index(before)?;
        let index = self.owner_index(after)?;
        let mut candidates = changed_candidates(before, after, self.member())?;
        // Keep the source ordering for newly observed messages (same ordering
        // as the normal history merge, not sorted by random local/remote IDs).
        let order: BTreeMap<_, _> = after
            .messages(self.member())
            .iter()
            .enumerate()
            .map(|(i, m)| (m.id, i))
            .collect();
        candidates.sort_by_key(|(_, m)| order.get(&m.id).copied().unwrap_or(usize::MAX));
        let room = &mut after.rooms[index];
        let mut known = BTreeMap::new();
        for (i, msg) in room.messages.iter().enumerate() {
            if let Some(stamp) = room.projection_provenance.get(&msg.id)
                && stamp.matches(&self.account, self.epoch)
                && known.insert(stamp.remote_id.clone(), i).is_some()
            {
                return Err(Error::Conflict);
            }
        }
        let mut group = Merge::default();
        for (old, current) in candidates {
            let remote = current.remote_id.as_ref().ok_or(Error::Protocol)?.clone();
            if current.role != Role::Assistant
                || current.delivery != Delivery::Accepted
                || current.member.is_some()
            {
                continue;
            }
            if let Some(&i) = known.get(&remote) {
                let prev = &room.messages[i];
                // If the local source wasn't previously observed under this
                // account, identical IDs in another profile/rejoin cannot
                // establish the provenance of an existing group row.
                let source = old.ok_or(Error::Conflict)?;
                let stamp = room
                    .projection_provenance
                    .get(&prev.id)
                    .ok_or(Error::Conflict)?;
                if !stamp.matches_source(source)
                    || !stamp.matches_source(&current)
                    || !matches_source(prev, source, self.member())
                {
                    return Err(Error::Conflict);
                }
                let replacement = projected(&current, self.member(), prev.id);
                if replacement != *prev {
                    room.messages[i] = replacement;
                    group.updated += 1;
                }
                continue;
            }
            // Known-before-merge rows are private prior history unless they
            // were already projected. Unknown or exactly-equal timestamps
            // don't prove that an unobserved old remote row is post-join.
            if old.is_some()
                || (current.created_at_ms <= self.ownership_start_ms
                    && !(after_owned_boundary && current.created_at_ms == 0))
            {
                continue;
            }
            if room.messages.len() >= 10_000 {
                return Err(Error::Limit);
            }
            let entry = projected(&current, self.member(), Id::new_v4());
            let stamp = crate::room_projected_provenance::ProjectionProvenance::new(
                &self.account,
                self.epoch,
                &current,
            )?;
            if room.projection_provenance.insert(entry.id, stamp).is_some() {
                return Err(Error::Conflict);
            }
            known.insert(remote, room.messages.len());
            room.messages.push(entry);
            group.added += 1;
        }
        Ok(group)
    }
}
/// Compare exact canonical rows before inspecting deletion evidence. An
/// unchanged row was never a projection candidate, even if it is deleted.
/// Build one borrowed exact-route index lazily only for actual changes.
fn changed_candidates<'a>(
    before: &'a Snapshot,
    after: &Snapshot,
    member: Id,
) -> Result<Vec<(Option<&'a Message>, Message)>> {
    let prior = remote_map(before.messages(member))?;
    let observed = remote_map(after.messages(member))?;
    let mut candidates = Vec::new();
    let mut deleted = None;
    for (remote, current) in observed {
        let old = prior.get(remote).copied();
        if old == Some(current) {
            continue;
        }
        if deleted
            .get_or_insert_with(|| after.dot_direct_deletion_index(member))
            .contains(remote)
        {
            continue;
        }
        candidates.push((old, current.clone()));
    }
    Ok(candidates)
}
fn remote_map(messages: &[Message]) -> Result<BTreeMap<&str, &Message>> {
    let mut map = BTreeMap::new();
    for m in messages {
        if let Some(remote) = m.remote_id.as_deref()
            && (!valid_id(remote) || map.insert(remote, m).is_some())
        {
            return Err(Error::Conflict);
        }
    }
    Ok(map)
}
fn projected(source: &Message, member: Id, local_id: Id) -> Message {
    let mut result = source.clone();
    result.id = local_id;
    result.member = Some(member);
    // Even an explicit [FINAL] prefix or upstream "thinking/ack" message
    // belongs to an uncorrelated remote observation, not this group's turn.
    result.final_deliverable = false;
    result.image = None;
    result.dot_image_approval = None;
    result.dot_file_upload = None;
    // Direct observation hints are private local display metadata, not group context.
    result.dot_observation = None;
    result.dot_reply_send = None;
    result
}
fn matches_source(projected_row: &Message, old: &Message, member: Id) -> bool {
    old.role == Role::Assistant
        && old.delivery == Delivery::Accepted
        && old.member.is_none()
        && *projected_row == projected(old, member, projected_row.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Room, RoomMode, dot_celsius::CelsiusEvent};
    fn fixture() -> (Snapshot, Id, Id, Id) {
        let mut s = Snapshot::default();
        let make = |name| {
            let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("dot-{}", a.id));
            a.remote_room = Some(format!("room-{}", a.id));
            a
        };
        let a = make("fixture A");
        let b = make("fixture B");
        let (first, second) = (a.id, b.id);
        s.add_account(a).unwrap();
        s.add_account(b).unwrap();
        let room = Room::new(
            "exclusive fixture",
            vec![first, second],
            RoomMode::Autonomous,
        )
        .unwrap();
        let owner = room.id;
        s.rooms.push(room);
        (s, first, second, owner)
    }
    fn capture_at(s: &mut Snapshot, member: Id, owner: Id, cutoff: u64) -> RoomProjection {
        s.rooms
            .iter_mut()
            .find(|room| room.id == owner)
            .unwrap()
            .member_epochs
            .get_mut(&member)
            .unwrap()
            .joined_at_ms = cutoff;
        RoomProjection::capture(s, member, owner, cutoff).unwrap()
    }
    fn message(id: &str, text: &str, stamp: u64) -> Message {
        let mut m = Message::new(Role::Assistant, text.into(), None, Delivery::Accepted).unwrap();
        m.remote_id = Some(id.into());
        m.created_at_ms = stamp;
        m
    }
    fn incoming(member: Id, m: Message) -> CelsiusObservation {
        CelsiusObservation {
            account: member,
            profile: format!("dot-{member}"),
            room: format!("room-{member}"),
            event: CelsiusEvent::Message {
                message: Box::new(m),
                update: false,
            },
        }
    }
    // Exact pre-I578 candidate selection oracle (including validation order).
    fn old_candidates<'a>(
        before: &'a Snapshot,
        after: &Snapshot,
        member: Id,
    ) -> Result<Vec<(Option<&'a Message>, Message)>> {
        let prior = remote_map(before.messages(member))?;
        let observed = remote_map(after.messages(member))?;
        let mut candidates = Vec::new();
        for (remote, current) in observed {
            if after.dot_message_deleted_at(member, remote).is_some() {
                continue;
            }
            let old = prior.get(remote).copied();
            if old != Some(current) {
                candidates.push((old, current.clone()));
            }
        }
        Ok(candidates)
    }
    fn insert_tombstone(state: &mut Snapshot, account: &Account, remote: &str) {
        let marker = crate::dot_tombstone::RemoteTombstone::from_wire(
            account,
            &serde_json::json!({"id":remote,"deleted_at":"2026-01-01T00:00:05Z"}),
        )
        .unwrap()
        .unwrap();
        state.dot_tombstones.insert(account, marker).unwrap();
    }
    #[test]
    fn candidate_index_matches_old_with_unchanged_changed_deleted_and_scoped_rows() {
        let (mut before, a, b, owner) = fixture();
        let account = before.account(a).unwrap().clone();
        let other = before.account(b).unwrap().clone();
        let pin = capture_at(&mut before, a, owner, 10);
        for id in [
            "same",
            "live-change",
            "dead-change",
            "foreign-marker",
            "historical-marker",
        ] {
            before.append(a, message(id, "Original", 11)).unwrap();
        }
        let mut after = before.clone();
        for row in &mut after.conversations.get_mut(&a).unwrap().messages[1..] {
            row.text = "Changed".into();
        }
        after.append(a, message("live-new", "New", 12)).unwrap();
        after
            .append(a, message("dead-new", "New deleted", 12))
            .unwrap();
        for id in ["same", "dead-change", "dead-new"] {
            insert_tombstone(&mut after, &account, id);
        }
        insert_tombstone(&mut after, &other, "foreign-marker");
        let mut historical = account.clone();
        historical.remote_room = Some("old-route".into());
        insert_tombstone(&mut after, &historical, "historical-marker");
        after.validate().unwrap();
        let expected = old_candidates(&before, &after, a).unwrap();
        let actual = changed_candidates(&before, &after, a).unwrap();
        assert_eq!(actual, expected);
        assert_eq!(
            actual
                .iter()
                .map(|(_, m)| m.remote_id.as_deref().unwrap())
                .collect::<Vec<_>>(),
            vec![
                "foreign-marker",
                "historical-marker",
                "live-change",
                "live-new"
            ]
        );
        // Actual scoped projection path: deleted and known-private rows
        // never become public. Only the live newly observed row projects.
        assert_eq!(
            pin.project_verified_merge(&before, &mut after, false)
                .unwrap()
                .added,
            1
        );
        assert_eq!(
            after.rooms[0].messages[0].remote_id.as_deref(),
            Some("live-new")
        );
        after.validate().unwrap();
        for bad in ["same", "invalid id with spaces"] {
            let mut malformed = after.clone();
            malformed.append(a, message(bad, "Malformed", 13)).unwrap();
            assert!(old_candidates(&before, &malformed, a).is_err());
            assert!(changed_candidates(&before, &malformed, a).is_err());
        }
        // A stale route remains rejected at the real owner/projection gate.
        after.account_mut(a).unwrap().remote_room = Some("other-route".into());
        assert!(
            pin.project_verified_merge(&before, &mut after, false)
                .is_err()
        );
    }

    #[test]
    fn new_group_messages_and_private_history_without_causal_claim() {
        let (mut s, a, b, owner) = fixture();
        s.append(a, message("private", "private before join", 200))
            .unwrap();
        let private_user =
            Message::new(Role::User, "private user".into(), None, Delivery::Accepted).unwrap();
        s.append(a, private_user.clone()).unwrap();
        let pin = capture_at(&mut s, a, owner, 100);
        // Late update to known private content does not project, even with a
        // post-cutoff timestamp; unseen pre-join history is equally private.
        for m in [
            message("private", "private updated", 300),
            message("historical", "old", 99),
            message("boundary", "ambiguous", 100),
            message("unknown", "no timestamp", 0),
        ] {
            assert_eq!(
                pin.merge_celsius(&mut s, incoming(a, m)).unwrap().group,
                Merge::default()
            );
        }
        assert!(s.rooms[0].messages.is_empty());
        // A real active group turn remains untouched. An unsolicited ack or
        // even [FINAL] observation is not the answer to it.
        s.rooms[0].submit("group prompt".into(), &[a]).unwrap();
        let turn = s.rooms[0].next_turn().unwrap().unwrap();
        let ack = message("shared", "I will work on it", 101);
        let r = pin.merge_celsius(&mut s, incoming(a, ack.clone())).unwrap();
        assert_eq!((r.history.added, r.group.added), (1, 1));
        assert_eq!(
            pin.merge_celsius(&mut s, incoming(a, ack)).unwrap(),
            ProjectionMerge::default()
        );
        let local_id = s.rooms[0].messages[1].id;
        let r = pin
            .merge_celsius(
                &mut s,
                incoming(a, message("shared", "[FINAL] updated text", 102)),
            )
            .unwrap();
        assert_eq!((r.history.updated, r.group.updated), (1, 1));
        assert_eq!(s.rooms[0].messages[1].id, local_id);
        assert!(!s.rooms[0].messages[1].final_deliverable);
        let pin_b = capture_at(&mut s, b, owner, 100);
        assert_eq!(
            pin_b
                .merge_celsius(
                    &mut s,
                    incoming(
                        b,
                        message("shared", "same remote ID different account", 103)
                    )
                )
                .unwrap()
                .group
                .added,
            1
        );
        assert_eq!(s.rooms[0].messages.len(), 3);
        assert_eq!(s.rooms[0].messages[1].member, Some(a));
        assert_eq!(s.rooms[0].messages[2].member, Some(b));
        assert_eq!(s.rooms[0].active.as_ref().unwrap().id, turn.id);
        assert_eq!(s.rooms[0].turns, 0);
        assert!(s.rooms[0].queue.is_empty());
        assert!(s.messages(a).iter().any(|m| m == &private_user));
        assert!(s.messages(a).iter().any(|m| m.text == "private updated"));
        s.validate().unwrap();
    }
    #[test]
    fn rejects_cross_account_and_owner_change_atomically() {
        let (mut s, a, b, owner) = fixture();
        let pin = capture_at(&mut s, a, owner, 10);
        let before = serde_json::to_vec(&s).unwrap();
        assert!(matches!(
            pin.merge_celsius(&mut s, incoming(b, message("m", "wrong account", 11))),
            Err(Error::Conflict)
        ));
        assert_eq!(serde_json::to_vec(&s).unwrap(), before);
        let mut mismatch = incoming(a, message("m", "wrong room", 11));
        mismatch.room = "other".into();
        assert!(pin.merge_celsius(&mut s, mismatch).is_err());
        assert_eq!(serde_json::to_vec(&s).unwrap(), before);
        s.rooms
            .push(Room::new("conflicting owner", vec![a], RoomMode::Manual).unwrap());
        assert!(
            pin.merge_celsius(&mut s, incoming(a, message("m", "duplicate owner", 11)))
                .is_err()
        );
        s.rooms.pop();
        s.account_mut(a).unwrap().remote_room = Some("different".into());
        assert!(
            pin.merge_celsius(&mut s, incoming(a, message("m", "stale pin", 11)))
                .is_err()
        );
        assert!(s.rooms[0].messages.is_empty());
    }
    #[test]
    fn prior_membership_callback_cannot_reenter_same_group() {
        let (mut s, a, _, owner) = fixture();
        let pin = capture_at(&mut s, a, owner, 10);
        s.remove_owned_member(owner, a).unwrap();
        s.add_owned_member(owner, a).unwrap();
        // Even same timestamp is not the same membership.
        s.rooms[0].member_epochs.get_mut(&a).unwrap().joined_at_ms = 10;
        let before = serde_json::to_vec(&s).unwrap();
        assert!(
            pin.merge_celsius(&mut s, incoming(a, message("late", "old membership", 11)))
                .is_err()
        );
        assert_eq!(serde_json::to_vec(&s).unwrap(), before);
    }
    #[test]
    fn former_epoch_projection_is_immutable_under_fresh_observation() {
        let (mut s, a, _, owner) = fixture();
        let first = capture_at(&mut s, a, owner, 10);
        first
            .merge_celsius(&mut s, incoming(a, message("remote", "first epoch", 11)))
            .unwrap();
        let original = s.rooms[0].messages[0].clone();
        let stamp = s.rooms[0].projection_provenance[&original.id].clone();
        let source = s.messages(a)[0].id;
        assert_eq!(stamp.source_id, source);
        // A current-epoch correction updates the exact row in place.
        let same = first
            .merge_celsius(&mut s, incoming(a, message("remote", "current edited", 12)))
            .unwrap();
        assert_eq!(same.group.updated, 1);
        let old = s.rooms[0].messages[0].clone();
        assert_eq!(old.id, original.id);
        assert_eq!(s.rooms[0].projection_provenance[&old.id], stamp);
        s.remove_owned_member(owner, a).unwrap();
        s.add_owned_member(owner, a).unwrap();
        let second = capture_at(&mut s, a, owner, 20);
        assert_ne!(s.rooms[0].member_epoch(a).unwrap(), stamp.epoch);
        // Same canonical remote ID, but no current projection epoch binding.
        let changed = second
            .merge_celsius(
                &mut s,
                incoming(a, message("remote", "later account history", 21)),
            )
            .unwrap();
        assert_eq!(changed.history.updated, 1);
        assert_eq!(changed.group.updated, 0);
        assert_eq!(changed.group.added, 0);
        assert_eq!(s.rooms[0].messages[0], old);
        second
            .merge_celsius(
                &mut s,
                incoming(a, message("remote", "again after rejoin", 22)),
            )
            .unwrap();
        assert_eq!(s.rooms[0].messages[0], old);
        assert_eq!(s.messages(a)[0].text, "again after rejoin");
        // New remote ID receives its own epoch and projected local row.
        second
            .merge_celsius(&mut s, incoming(a, message("new-remote", "new epoch", 23)))
            .unwrap();
        assert_eq!(s.rooms[0].messages.len(), 2);
        let newer = &s.rooms[0].messages[1];
        assert_eq!(
            s.rooms[0].projection_provenance[&newer.id].epoch,
            s.rooms[0].member_epoch(a).unwrap()
        );
        s.validate().unwrap();
    }

    #[test]
    fn legacy_projection_without_provenance_is_frozen_not_backfilled() {
        let (mut s, a, _, owner) = fixture();
        let first = capture_at(&mut s, a, owner, 10);
        first
            .merge_celsius(
                &mut s,
                incoming(a, message("legacy", "old rendered content", 11)),
            )
            .unwrap();
        let old = s.rooms[0].messages[0].clone();
        s.rooms[0].projection_provenance.clear();
        let encoded = serde_json::to_vec(&s).unwrap();
        let mut s: Snapshot = serde_json::from_slice(&encoded).unwrap();
        assert!(s.rooms[0].projection_provenance.is_empty());
        let fresh = RoomProjection::capture(&s, a, owner, 10).unwrap();
        let count = fresh
            .merge_celsius(
                &mut s,
                incoming(a, message("legacy", "updated remote content", 12)),
            )
            .unwrap();
        assert_eq!(count.history.updated, 1);
        assert_eq!(count.group.updated, 0);
        assert_eq!(s.rooms[0].messages[0], old);
        assert!(s.rooms[0].projection_provenance.is_empty());
        s.validate().unwrap();
    }

    #[test]
    fn projection_stamp_rejects_tampered_source_or_epoch() {
        let (mut s, a, _, owner) = fixture();
        let pin = capture_at(&mut s, a, owner, 10);
        pin.merge_celsius(&mut s, incoming(a, message("remote", "fixture", 11)))
            .unwrap();
        let row = s.rooms[0].messages[0].id;
        let mut wrong = s.clone();
        wrong.rooms[0]
            .projection_provenance
            .get_mut(&row)
            .unwrap()
            .source_id = Id::new_v4();
        assert!(wrong.validate().is_err());
        let mut wrong = s.clone();
        wrong.rooms[0]
            .projection_provenance
            .get_mut(&row)
            .unwrap()
            .epoch
            .joined_at_ms = 9;
        assert!(wrong.validate().is_err());
        let mut wrong = s.clone();
        wrong.rooms[0]
            .projection_provenance
            .get_mut(&row)
            .unwrap()
            .remote_id = "foreign".into();
        assert!(wrong.validate().is_err());
    }

    #[test]
    fn activity_and_unaccepted_rows_never_finish_or_project() {
        let (mut s, a, _, owner) = fixture();
        let pin = capture_at(&mut s, a, owner, 10);
        let activity = CelsiusObservation {
            account: a,
            profile: format!("dot-{a}"),
            room: format!("room-{a}"),
            event: CelsiusEvent::Activity {
                busy: false,
                label: None,
            },
        };
        let before = serde_json::to_vec(&s).unwrap();
        assert_eq!(
            pin.merge_celsius(&mut s, activity).unwrap(),
            ProjectionMerge::default()
        );
        assert_eq!(serde_json::to_vec(&s).unwrap(), before);
        let mut not_accepted = message("ack", "not accepted", 11);
        not_accepted.delivery = Delivery::Pending;
        assert_eq!(
            pin.merge_celsius(&mut s, incoming(a, not_accepted))
                .unwrap()
                .group,
            Merge::default()
        );
        assert!(s.rooms[0].messages.is_empty());
    }
}
