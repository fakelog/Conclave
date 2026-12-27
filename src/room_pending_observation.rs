//! Durable, bounded metadata for group observations whose new remote IDs
//! were first sampled during an exact member epoch but cannot yet be shown
//! to belong after the join boundary. This module performs no transport,
//! reply correlation, automatic relay, or turn completion.
use crate::{
    Account, Delivery, Error, Id, MemberEpoch, Message, Provider, Result, Role, Snapshot,
    dot::{HistoryPage, valid_id},
    dot_celsius::{CelsiusEvent, CelsiusObservation},
    room_async_projection::{ProjectionMerge, RoomProjection},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_PENDING_PER_MEMBER: usize = 512;
pub const MAX_PENDING_GLOBAL: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Scope {
    owner: Id,
    member: Id,
    epoch: MemberEpoch,
    profile: String,
    remote_room: String,
    workspace: Option<String>,
}
impl Scope {
    fn capture(state: &Snapshot, member: Id, owner: Id) -> Result<(Self, RoomProjection)> {
        state.require_group_owner(owner, member)?;
        let account = state.account(member)?;
        if account.provider != Provider::Dot {
            return Err(Error::Unsupported);
        }
        let epoch = state
            .rooms
            .iter()
            .find(|r| r.id == owner)
            .ok_or(Error::Conflict)?
            .member_epoch(member)?;
        let projection = RoomProjection::capture(state, member, owner, epoch.joined_at_ms)?;
        let scope = Self {
            owner,
            member,
            epoch,
            profile: account.remote_profile.clone().ok_or(Error::Conflict)?,
            remote_room: account.remote_room.clone().ok_or(Error::Conflict)?,
            workspace: account.dot_account_id.clone(),
        };
        Ok((scope, projection))
    }
    fn matches_account(&self, account: &Account) -> bool {
        account.id == self.member
            && account.provider == Provider::Dot
            && account.remote_profile.as_deref() == Some(&self.profile)
            && account.remote_room.as_deref() == Some(&self.remote_room)
            && account.dot_account_id == self.workspace
    }
    fn current(&self, state: &Snapshot) -> bool {
        state.require_group_owner(self.owner, self.member).is_ok()
            && state
                .account(self.member)
                .is_ok_and(|a| self.matches_account(a))
            && state
                .rooms
                .iter()
                .find(|r| r.id == self.owner)
                .and_then(|r| r.member_epoch(self.member).ok())
                == Some(self.epoch)
    }
    fn validate(&self) -> Result<()> {
        if self.owner.is_nil()
            || self.member.is_nil()
            || self.epoch.id.is_nil()
            || self.epoch.joined_at_ms == 0
            || !valid_id(&self.profile)
            || !valid_id(&self.remote_room)
            || self.workspace.as_deref().is_some_and(|s| !valid_id(s))
        {
            return Err(Error::Conflict);
        }
        Ok(())
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Candidate {
    scope: Scope,
    remote_id: String,
    source_id: Id,
    first_observed_ms: u64,
}
/// Persist in the same atomic Snapshot commit as source history and group
/// projection. Contains only identity/ordering metadata, no copied prompt,
/// text, attachment URL/bytes, credentials, or response payload.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PendingObservationLedger {
    entries: Vec<Candidate>,
}
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct PendingMerge {
    pub merged: ProjectionMerge,
    pub newly_pending: usize,
    pub promoted: usize,
    pub pending_in_epoch: usize,
    pub retired: usize,
}
#[derive(Debug, Clone)]
struct Evidence {
    remote_id: String,
    stamp_ms: u64,
    revision_ns: Option<u64>,
}
impl Evidence {
    fn from_message(m: &Message) -> Result<Option<Self>> {
        if m.role != Role::Assistant || m.delivery != Delivery::Accepted || m.member.is_some() {
            return Ok(None);
        }
        let id = m
            .remote_id
            .as_deref()
            .filter(|id| valid_id(id))
            .ok_or(Error::Protocol)?;
        Ok(Some(Self {
            remote_id: id.into(),
            stamp_ms: m.created_at_ms,
            revision_ns: crate::dot_observation::message_revision(m),
        }))
    }
}
impl PendingObservationLedger {
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    /// Durable structure validation, independent of a Snapshot. Call
    /// validate_for_snapshot after reconciling member removals/epoch changes.
    pub fn validate(&self) -> Result<()> {
        if self.entries.len() > MAX_PENDING_GLOBAL {
            return Err(Error::Limit);
        }
        let mut keys = BTreeSet::new();
        let mut sources = BTreeSet::new();
        let mut counts = BTreeMap::new();
        for e in &self.entries {
            e.scope.validate()?;
            if !valid_id(&e.remote_id)
                || e.source_id.is_nil()
                || e.first_observed_ms < e.scope.epoch.joined_at_ms
                || !keys.insert((
                    e.scope.owner,
                    e.scope.member,
                    e.scope.epoch.id,
                    e.remote_id.as_str(),
                ))
                || !sources.insert((e.scope.owner, e.scope.member, e.scope.epoch.id, e.source_id))
            {
                return Err(Error::Conflict);
            }
            let n = counts
                .entry((e.scope.owner, e.scope.member, e.scope.epoch.id))
                .or_insert(0usize);
            *n += 1;
            if *n > MAX_PENDING_PER_MEMBER {
                return Err(Error::Limit);
            }
        }
        Ok(())
    }
    /// Remove expired membership metadata only, never source messages.
    /// A route/credential-default/workspace change invalidates the old pin.
    /// Integrators should call on membership reconciliation before saving.
    pub fn reconcile_membership(&mut self, state: &Snapshot) -> Result<usize> {
        self.validate()?;
        let before = self.entries.len();
        self.entries.retain(|e| {
            e.scope.current(state)
                && state
                    .dot_message_deleted_at(e.scope.member, &e.remote_id)
                    .is_none()
        });
        Ok(before - self.entries.len())
    }
    pub fn validate_for_snapshot(&self, state: &Snapshot) -> Result<()> {
        self.validate()?;
        for e in &self.entries {
            if !e.scope.current(state)
                || state
                    .dot_message_deleted_at(e.scope.member, &e.remote_id)
                    .is_some()
            {
                return Err(Error::Conflict);
            }
            let source = source_for(state, e.scope.member, &e.remote_id)?.ok_or(Error::Conflict)?;
            if source.id != e.source_id || !eligible(source) {
                return Err(Error::Conflict);
            }
        }
        Ok(())
    }
    /// Exact group-owned page merge, followed by pending registration or
    /// promotion. Existing source records without a pending ledger entry are
    /// never retrospectively promoted, even if their metadata changes.
    pub fn merge_page(
        &mut self,
        state: &mut Snapshot,
        member: Id,
        owner: Id,
        page: HistoryPage,
        observed_ms: u64,
    ) -> Result<PendingMerge> {
        let (scope, pin) = Scope::capture(state, member, owner)?;
        let anchor = owned_anchor(state, &scope, page.after());
        let evidence = page
            .messages()
            .iter()
            .map(Evidence::from_message)
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .flatten()
            .collect();
        self.transaction(state, scope, observed_ms, evidence, anchor, |next| {
            pin.merge_page(next, page)
        })
    }
    /// Exact Celsius observation; incoming activity cannot register or
    /// promote a pending candidate. An explicit remote anchor is not inferred
    /// from local timing or a websocket event.
    pub fn merge_celsius(
        &mut self,
        state: &mut Snapshot,
        member: Id,
        owner: Id,
        observation: CelsiusObservation,
        observed_ms: u64,
    ) -> Result<PendingMerge> {
        let (scope, pin) = Scope::capture(state, member, owner)?;
        if matches!(&observation.event, CelsiusEvent::RefreshHint) {
            if !scope.current(state) || observed_ms < scope.epoch.joined_at_ms {
                return Err(Error::Conflict);
            }
            let merged = pin.merge_celsius(state, observation)?;
            return Ok(PendingMerge {
                merged,
                pending_in_epoch: self.entries.iter().filter(|row| row.scope == scope).count(),
                ..Default::default()
            });
        }
        let evidence = match &observation.event {
            CelsiusEvent::Message { message, .. } => {
                Evidence::from_message(message)?.into_iter().collect()
            }
            CelsiusEvent::Tombstone { .. }
            | CelsiusEvent::Activity { .. }
            | CelsiusEvent::RefreshHint => Vec::new(),
        };
        self.transaction(state, scope, observed_ms, evidence, false, |next| {
            pin.merge_celsius(next, observation)
        })
    }

    fn transaction(
        &mut self,
        state: &mut Snapshot,
        scope: Scope,
        observed_ms: u64,
        evidence: Vec<Evidence>,
        anchor: bool,
        merge: impl FnOnce(&mut Snapshot) -> Result<ProjectionMerge>,
    ) -> Result<PendingMerge> {
        if !scope.current(state) || observed_ms < scope.epoch.joined_at_ms {
            return Err(Error::Conflict);
        }
        let mut next = state.clone();
        let mut ledger = self.clone();
        let retired = ledger.reconcile_membership(state)?;
        ledger.validate_for_snapshot(state)?;
        let mut result = PendingMerge {
            retired,
            merged: merge(&mut next)?,
            ..Default::default()
        };
        if !scope.current(&next) {
            return Err(Error::Conflict);
        }
        // Tombstones retire candidates without deleting their local source
        // history, and a stale later message must not recreate one.
        result.retired += ledger.reconcile_membership(&next)?;
        let mut observed_ids = BTreeSet::new();
        for row in evidence {
            if !observed_ids.insert(row.remote_id.clone()) {
                return Err(Error::Conflict);
            }
            if next
                .dot_message_deleted_at(scope.member, &row.remote_id)
                .is_some()
            {
                continue;
            }
            let before = source_for(state, scope.member, &row.remote_id)?;
            // A stale row skipped by the history merge cannot supply new
            // ordering evidence to promote a pending member observation.
            if crate::dot_observation::older_revision(
                row.revision_ns,
                before.and_then(crate::dot_observation::message_revision),
            ) {
                continue;
            }
            let current = source_for(&next, scope.member, &row.remote_id)?
                .ok_or(Error::Conflict)?
                .clone();
            if !eligible(&current) {
                return Err(Error::Conflict);
            }
            let known = ledger
                .entries
                .iter()
                .position(|e| e.scope == scope && e.remote_id == row.remote_id);
            if let Some(i) = known {
                let entry = &ledger.entries[i];
                if entry.source_id != current.id || before.is_none_or(|m| m.id != entry.source_id) {
                    return Err(Error::Conflict);
                }
                let proven_time = row.stamp_ms > scope.epoch.joined_at_ms
                    && current.created_at_ms == row.stamp_ms;
                // A nonzero prejoin timestamp contradicts a post-anchor page
                // ordering claim; do not treat this as timestamp-less.
                let proven_order = anchor && row.stamp_ms == 0 && current.created_at_ms == 0;
                if proven_time || proven_order {
                    let count = promote(&mut next, &scope, &current)?;
                    result.merged.group.added += count;
                    result.promoted += 1;
                    ledger.entries.remove(i);
                }
            } else if before.is_none() && existing_projection(&next, &scope, &current)?.is_none() {
                // Only a genuinely new source record observed during this
                // membership can become pending. No old private replay.
                if ledger.entries.len() >= MAX_PENDING_GLOBAL
                    || ledger.entries.iter().filter(|e| e.scope == scope).count()
                        >= MAX_PENDING_PER_MEMBER
                {
                    // Explicit capacity failure, no silent eviction or source
                    // commit losing provenance. Caller can surface the gap.
                    return Err(Error::Limit);
                }
                ledger.entries.push(Candidate {
                    scope: scope.clone(),
                    remote_id: row.remote_id,
                    source_id: current.id,
                    first_observed_ms: observed_ms,
                });
                result.newly_pending += 1;
            }
        }
        result.pending_in_epoch = ledger.entries.iter().filter(|e| e.scope == scope).count();
        ledger.validate_for_snapshot(&next)?;
        next.validate()?;
        *self = ledger;
        *state = next;
        Ok(result)
    }
}

fn eligible(m: &Message) -> bool {
    m.role == Role::Assistant && m.delivery == Delivery::Accepted && m.member.is_none()
}
fn source_for<'a>(state: &'a Snapshot, member: Id, remote: &str) -> Result<Option<&'a Message>> {
    let mut rows = state
        .messages(member)
        .iter()
        .filter(|m| m.remote_id.as_deref() == Some(remote));
    let row = rows.next();
    if rows.next().is_some() {
        return Err(Error::Conflict);
    }
    Ok(row)
}
fn owned_anchor(state: &Snapshot, scope: &Scope, after: Option<&str>) -> bool {
    let Some(after) = after else {
        return false;
    };
    if state.dot_message_deleted_at(scope.member, after).is_some() {
        return false;
    }
    let Some(d) = state
        .rooms
        .iter()
        .find(|r| r.id == scope.owner)
        .and_then(|r| r.member_deliveries.get(&scope.member))
    else {
        return false;
    };
    d.epoch == scope.epoch.id
        && d.remote_id == after
        && source_for(state, scope.member, after)
            .ok()
            .flatten()
            .is_some_and(|m| {
                m.id == d.turn
                    && m.role == Role::User
                    && m.member == Some(scope.member)
                    && m.delivery == Delivery::Accepted
            })
}
fn projection(source: &Message, member: Id, id: Id) -> Message {
    let mut row = source.clone();
    row.id = id;
    row.member = Some(member);
    row.final_deliverable = false;
    row.image = None;
    row.dot_image_approval = None;
    row.dot_file_upload = None;
    row.dot_observation = None;
    row.dot_reply_send = None;
    row
}
fn existing_projection(state: &Snapshot, scope: &Scope, source: &Message) -> Result<Option<Id>> {
    let room = state
        .rooms
        .iter()
        .find(|r| r.id == scope.owner)
        .ok_or(Error::Conflict)?;
    let account = state.account(scope.member)?;
    let mut rows = room.messages.iter().filter(|m| {
        room.projection_provenance.get(&m.id).is_some_and(|stamp| {
            stamp.matches(account, scope.epoch) && m.remote_id == source.remote_id
        })
    });
    let Some(row) = rows.next() else {
        return Ok(None);
    };
    if rows.next().is_some()
        || !room
            .projection_provenance
            .get(&row.id)
            .is_some_and(|stamp| stamp.matches_source(source))
        || *row != projection(source, scope.member, row.id)
    {
        return Err(Error::Conflict);
    }
    Ok(Some(row.id))
}
fn promote(state: &mut Snapshot, scope: &Scope, source: &Message) -> Result<usize> {
    if existing_projection(state, scope, source)?.is_some() {
        return Ok(0);
    }
    let stamp = crate::room_projected_provenance::ProjectionProvenance::new(
        state.account(scope.member)?,
        scope.epoch,
        source,
    )?;
    let room = state
        .rooms
        .iter_mut()
        .find(|r| r.id == scope.owner)
        .ok_or(Error::Conflict)?;
    if room.messages.len() >= 10_000 {
        return Err(Error::Limit);
    }
    let row = projection(source, scope.member, Id::new_v4());
    if room.projection_provenance.insert(row.id, stamp).is_some() {
        return Err(Error::Conflict);
    }
    room.messages.push(row);
    Ok(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Room, RoomMode};
    fn fixture() -> (Snapshot, Id, Id) {
        let mut s = Snapshot::default();
        let mut a =
            Account::new("fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some("profile".into());
        a.remote_room = Some("remote-room".into());
        let member = a.id;
        s.add_account(a).unwrap();
        let mut room = Room::new("fixture group", vec![member], RoomMode::Autonomous).unwrap();
        room.member_epochs.get_mut(&member).unwrap().joined_at_ms = 100;
        let owner = room.id;
        s.rooms.push(room);
        (s, member, owner)
    }
    fn msg(remote: &str, stamp: u64) -> Message {
        let mut m = Message::new(
            Role::Assistant,
            "[FINAL] observation only".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        m.remote_id = Some(remote.into());
        m.created_at_ms = stamp;
        m
    }
    fn event(member: Id, message: Message) -> CelsiusObservation {
        CelsiusObservation {
            account: member,
            profile: "profile".into(),
            room: "remote-room".into(),
            event: CelsiusEvent::Message {
                message: Box::new(message),
                update: false,
            },
        }
    }
    #[test]
    fn refresh_hint_leaves_group_source_projection_and_pending_ledger_untouched() {
        let (mut state, member, owner) = fixture();
        let mut ledger = PendingObservationLedger::default();
        let pending = ledger
            .merge_celsius(
                &mut state,
                member,
                owner,
                event(member, msg("pending", 0)),
                101,
            )
            .unwrap();
        assert_eq!(pending.newly_pending, 1);
        assert_eq!(pending.pending_in_epoch, 1);
        assert!(state.rooms[0].messages.is_empty());
        let before = serde_json::to_vec(&state).unwrap();
        let before_ledger = ledger.clone();
        let hint = CelsiusObservation {
            account: member,
            profile: "profile".into(),
            room: "remote-room".into(),
            event: CelsiusEvent::RefreshHint,
        };
        let result = ledger
            .merge_celsius(&mut state, member, owner, hint.clone(), 102)
            .unwrap();
        assert_eq!(result.merged, ProjectionMerge::default());
        assert_eq!(result.pending_in_epoch, 1);
        assert_eq!(result.newly_pending, 0);
        assert_eq!(result.promoted, 0);
        assert_eq!(result.retired, 0);
        assert_eq!(ledger, before_ledger);
        assert_eq!(serde_json::to_vec(&state).unwrap(), before);
        let mut foreign = hint;
        foreign.room = "foreign".into();
        assert!(
            ledger
                .merge_celsius(&mut state, member, owner, foreign, 103)
                .is_err()
        );
        assert_eq!(ledger, before_ledger);
        assert_eq!(serde_json::to_vec(&state).unwrap(), before);
    }
    #[test]
    fn persisted_pending_promotes_corrected_time_and_never_private_known() {
        let (mut state, a, g) = fixture();
        state.append(a, msg("private", 0)).unwrap();
        let mut ledger = PendingObservationLedger::default();
        assert_eq!(
            ledger
                .merge_celsius(&mut state, a, g, event(a, msg("private", 101)), 101)
                .unwrap()
                .newly_pending,
            0
        );
        assert!(state.rooms[0].messages.is_empty());
        for (id, stamp) in [("unknown", 0), ("precutoff", 99)] {
            let r = ledger
                .merge_celsius(&mut state, a, g, event(a, msg(id, stamp)), 101)
                .unwrap();
            assert_eq!(r.newly_pending, 1);
            assert_eq!(r.merged.group.added, 0);
        }
        let bytes = serde_json::to_vec(&ledger).unwrap();
        let mut ledger: PendingObservationLedger = serde_json::from_slice(&bytes).unwrap();
        ledger.validate_for_snapshot(&state).unwrap();
        state.rooms[0].submit("group prompt".into(), &[a]).unwrap();
        let turn = state.rooms[0].next_turn().unwrap().unwrap();
        for id in ["unknown", "precutoff"] {
            let r = ledger
                .merge_celsius(&mut state, a, g, event(a, msg(id, 102)), 102)
                .unwrap();
            assert_eq!(r.promoted, 1);
            assert_eq!(r.merged.group.added, 1);
        }
        assert!(ledger.is_empty());
        assert_eq!(state.rooms[0].active.as_ref().unwrap().id, turn.id);
        assert_eq!(state.rooms[0].turns, 0);
        assert_eq!(state.rooms[0].messages.len(), 3);
        assert_eq!(state.rooms[0].projection_provenance.len(), 2);
        for row in &state.rooms[0].messages[1..] {
            let stamp = &state.rooms[0].projection_provenance[&row.id];
            assert_eq!(stamp.epoch, state.rooms[0].member_epoch(a).unwrap());
            assert!(state.messages(a).iter().any(|m| stamp.matches_source(m)));
        }
        assert!(state.rooms[0].messages.iter().all(|m| !m.final_deliverable));
        assert_eq!(
            ledger
                .merge_celsius(&mut state, a, g, event(a, msg("unknown", 102)), 103)
                .unwrap()
                .merged
                .group
                .added,
            0
        );
    }

    #[test]
    fn unchanged_candidate_promotes_only_with_epoch_boundary() {
        let (mut state, a, g) = fixture();
        let mut ledger = PendingObservationLedger::default();
        ledger
            .merge_celsius(&mut state, a, g, event(a, msg("pending", 0)), 101)
            .unwrap();
        ledger
            .merge_celsius(&mut state, a, g, event(a, msg("old", 99)), 101)
            .unwrap();
        let mut ack =
            Message::new(Role::User, "group".into(), Some(a), Delivery::Accepted).unwrap();
        ack.remote_id = Some("anchor".into());
        let turn = ack.id;
        state.append(a, ack).unwrap();
        let epoch = state.rooms[0].member_epoch(a).unwrap().id;
        state.rooms[0].member_deliveries.insert(
            a,
            crate::MemberDelivery {
                epoch,
                turn,
                remote_id: "anchor".into(),
            },
        );
        let (scope, pin) = Scope::capture(&state, a, g).unwrap();
        assert!(owned_anchor(&state, &scope, Some("anchor")));
        assert!(!owned_anchor(&state, &scope, Some("wrong")));
        // Simulate only the already-validated page application boundary:
        // private HistoryPage fields are constructed exclusively in dot.rs.
        // Actual page wrapper checks page.after + member delivery and uses
        // RoomProjection, tested by common transaction below.
        let r = ledger
            .transaction(
                &mut state,
                scope.clone(),
                102,
                vec![Evidence {
                    remote_id: "pending".into(),
                    stamp_ms: 0,
                    revision_ns: None,
                }],
                true,
                |next| pin.merge_celsius(next, event(a, msg("pending", 0))),
            )
            .unwrap();
        assert_eq!(r.merged.history.added, 0);
        assert_eq!(r.merged.history.updated, 0);
        assert_eq!(r.promoted, 1);
        assert_eq!(r.merged.group.added, 1);
        let r = ledger
            .transaction(
                &mut state,
                scope,
                102,
                vec![Evidence {
                    remote_id: "old".into(),
                    stamp_ms: 99,
                    revision_ns: None,
                }],
                true,
                |next| pin.merge_celsius(next, event(a, msg("old", 99))),
            )
            .unwrap();
        assert_eq!(r.promoted, 0);
        assert_eq!(r.pending_in_epoch, 1);
        assert_eq!(state.rooms[0].messages.len(), 1);
    }

    #[test]
    fn stale_revision_cannot_promote_pending_from_owned_anchor() {
        let (mut state, a, g) = fixture();
        let mut ledger = PendingObservationLedger::default();
        let revision = |ns| {
            let mut m = msg("pending-revision", 0);
            m.dot_observation = Some(crate::dot_observation::DotObservationMetadata {
                updated_at_ns: Some(ns),
                ..Default::default()
            });
            m
        };
        ledger
            .merge_celsius(&mut state, a, g, event(a, revision(2)), 101)
            .unwrap();
        assert!(state.rooms[0].messages.is_empty());
        let mut ack =
            Message::new(Role::User, "group".into(), Some(a), Delivery::Accepted).unwrap();
        ack.remote_id = Some("anchor".into());
        let turn = ack.id;
        state.append(a, ack).unwrap();
        let epoch = state.rooms[0].member_epoch(a).unwrap().id;
        state.rooms[0].member_deliveries.insert(
            a,
            crate::MemberDelivery {
                epoch,
                turn,
                remote_id: "anchor".into(),
            },
        );
        let (scope, pin) = Scope::capture(&state, a, g).unwrap();
        assert!(owned_anchor(&state, &scope, Some("anchor")));
        let stale = revision(1);
        let result = ledger
            .transaction(
                &mut state,
                scope.clone(),
                102,
                vec![Evidence::from_message(&stale).unwrap().unwrap()],
                true,
                |next| pin.merge_celsius(next, event(a, stale)),
            )
            .unwrap();
        assert_eq!(result.promoted, 0);
        assert_eq!(result.pending_in_epoch, 1);
        assert_eq!(result.merged.history, crate::dot::Merge::default());
        assert!(state.rooms[0].messages.is_empty());
        // Equal-version evidence retains the established ordering semantics.
        let equal = revision(2);
        let result = ledger
            .transaction(
                &mut state,
                scope,
                103,
                vec![Evidence::from_message(&equal).unwrap().unwrap()],
                true,
                |next| pin.merge_celsius(next, event(a, equal)),
            )
            .unwrap();
        assert_eq!(result.promoted, 1);
        assert_eq!(state.rooms[0].messages.len(), 1);
        assert!(ledger.is_empty());
    }

    #[test]
    fn wrong_scope_rejoin_and_capacity_atomic() {
        let (mut state, a, g) = fixture();
        let mut ledger = PendingObservationLedger::default();
        ledger
            .merge_celsius(&mut state, a, g, event(a, msg("pending", 0)), 101)
            .unwrap();
        let before = serde_json::to_vec(&state).unwrap();
        let prior = ledger.clone();
        let mut wrong = event(a, msg("fake", 0));
        wrong.room = "other".into();
        assert!(ledger.merge_celsius(&mut state, a, g, wrong, 102).is_err());
        assert_eq!(ledger, prior);
        assert_eq!(serde_json::to_vec(&state).unwrap(), before);
        // Fill metadata limit with actual verified local source identities.
        let (scope, _) = Scope::capture(&state, a, g).unwrap();
        for i in 1..MAX_PENDING_PER_MEMBER {
            let row = msg(&format!("fixture-{i}"), 0);
            ledger.entries.push(Candidate {
                scope: scope.clone(),
                remote_id: row.remote_id.clone().unwrap(),
                source_id: row.id,
                first_observed_ms: 101,
            });
            state.append(a, row).unwrap();
        }
        ledger.validate_for_snapshot(&state).unwrap();
        let prior = ledger.clone();
        let before = serde_json::to_vec(&state).unwrap();
        assert!(matches!(
            ledger.merge_celsius(&mut state, a, g, event(a, msg("overflow", 0)), 102),
            Err(Error::Limit)
        ));
        assert_eq!(ledger, prior);
        assert_eq!(serde_json::to_vec(&state).unwrap(), before);
        state.rooms[0].member_epochs.get_mut(&a).unwrap().id = Id::new_v4();
        assert_eq!(
            ledger.reconcile_membership(&state).unwrap(),
            MAX_PENDING_PER_MEMBER
        );
        assert!(ledger.is_empty());
        // Existing source from old epoch remains private, even if corrected.
        assert_eq!(
            ledger
                .merge_celsius(&mut state, a, g, event(a, msg("pending", 103)), 103)
                .unwrap()
                .promoted,
            0
        );
        assert!(state.rooms[0].messages.is_empty());
    }
}
