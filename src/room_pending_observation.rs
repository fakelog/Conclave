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
        if m.role != Role::Assistant
            || m.delivery != Delivery::Accepted
            || m.member.is_some()
            || m.dot_observation
                .as_ref()
                .is_some_and(|o| o.option_picker_only)
        {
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
/// Per-operation evidence for one immutable Snapshot. Cache the complete
/// scope (not merely the local UUID or epoch ID); malformed alternative
/// scopes must still run their original exact ownership check. No cached
/// result can survive a membership, source, route or tombstone mutation.
struct MembershipEvidence<'a> {
    state: &'a Snapshot,
    scopes: BTreeMap<Id, (Scope, bool)>,
    counts: BTreeMap<Id, usize>,
    deleted: BTreeMap<Id, crate::dot_tombstone::DirectDeletionIndex<'a>>,
}
impl<'a> MembershipEvidence<'a> {
    fn new(state: &'a Snapshot, entries: &[Candidate]) -> Self {
        let mut counts = BTreeMap::new();
        for entry in entries {
            *counts.entry(entry.scope.member).or_insert(0) += 1;
        }
        Self {
            state,
            scopes: BTreeMap::new(),
            counts,
            deleted: BTreeMap::new(),
        }
    }
    fn current_and_undeleted(&mut self, entry: &Candidate) -> bool {
        let member = entry.scope.member;
        let current = match self.scopes.get(&member) {
            Some((scope, current)) if *scope == entry.scope => *current,
            _ => {
                let current = entry.scope.current(self.state);
                self.scopes.insert(member, (entry.scope.clone(), current));
                current
            }
        };
        if !current {
            return false;
        }
        if self.counts.get(&member).copied().unwrap_or(0) <= 1 {
            // One query doesn't amortize a deletion index.
            self.state
                .dot_message_deleted_at(member, &entry.remote_id)
                .is_none()
        } else {
            !self
                .deleted
                .entry(member)
                .or_insert_with(|| self.state.dot_direct_deletion_index(member))
                .contains(&entry.remote_id)
        }
    }
}

#[derive(Clone, Copy)]
enum SourceEvidence<'a> {
    Missing,
    Unique(&'a Message),
    Ambiguous,
}
struct MemberSources<'a, 'b> {
    requested: BTreeMap<&'b str, SourceEvidence<'a>>,
    resolved: bool,
}
/// Only the IDs requested by this ledger are indexed. A duplicate remote
/// ID that nobody queried cannot become a new validation failure, and a
/// requested duplicate is reported at its original position in the ledger.
struct PendingSources<'a, 'b> {
    state: &'a Snapshot,
    by_member: BTreeMap<Id, MemberSources<'a, 'b>>,
}
impl<'a, 'b> PendingSources<'a, 'b> {
    fn new(state: &'a Snapshot, entries: &'b [Candidate]) -> Self {
        let mut by_member = BTreeMap::<Id, MemberSources<'a, 'b>>::new();
        for entry in entries {
            by_member
                .entry(entry.scope.member)
                .or_insert_with(|| MemberSources {
                    requested: BTreeMap::new(),
                    resolved: false,
                })
                .requested
                .insert(entry.remote_id.as_str(), SourceEvidence::Missing);
        }
        Self { state, by_member }
    }
    fn source_for(&mut self, member: Id, remote: &str) -> Result<Option<&'a Message>> {
        let sources = self.by_member.get_mut(&member).ok_or(Error::Conflict)?;
        if sources.requested.len() <= 1 {
            return source_for(self.state, member, remote);
        }
        if !sources.resolved {
            for row in self.state.messages(member) {
                if let Some(evidence) = row
                    .remote_id
                    .as_deref()
                    .and_then(|id| sources.requested.get_mut(id))
                {
                    *evidence = match evidence {
                        SourceEvidence::Missing => SourceEvidence::Unique(row),
                        SourceEvidence::Unique(_) | SourceEvidence::Ambiguous => {
                            SourceEvidence::Ambiguous
                        }
                    };
                }
            }
            sources.resolved = true;
        }
        match sources.requested.get(remote).ok_or(Error::Conflict)? {
            SourceEvidence::Missing => Ok(None),
            SourceEvidence::Unique(row) => Ok(Some(*row)),
            SourceEvidence::Ambiguous => Err(Error::Conflict),
        }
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
        let mut evidence = MembershipEvidence::new(state, &self.entries);
        self.entries
            .retain(|entry| evidence.current_and_undeleted(entry));
        Ok(before - self.entries.len())
    }
    pub fn validate_for_snapshot(&self, state: &Snapshot) -> Result<()> {
        self.validate()?;
        let mut evidence = MembershipEvidence::new(state, &self.entries);
        let mut sources = PendingSources::new(state, &self.entries);
        for e in &self.entries {
            if !evidence.current_and_undeleted(e) {
                return Err(Error::Conflict);
            }
            let source = sources
                .source_for(e.scope.member, &e.remote_id)?
                .ok_or(Error::Conflict)?;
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

    // Exact previous linear evidence traversal, only for differential tests.
    fn legacy_reconcile(ledger: &mut PendingObservationLedger, state: &Snapshot) -> Result<usize> {
        ledger.validate()?;
        let before = ledger.entries.len();
        ledger.entries.retain(|e| {
            e.scope.current(state)
                && state
                    .dot_message_deleted_at(e.scope.member, &e.remote_id)
                    .is_none()
        });
        Ok(before - ledger.entries.len())
    }
    fn legacy_validate(ledger: &PendingObservationLedger, state: &Snapshot) -> Result<()> {
        ledger.validate()?;
        for e in &ledger.entries {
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
    fn insert_deletion(state: &mut Snapshot, account: &Account, remote: &str) {
        let marker = crate::dot_tombstone::RemoteTombstone::from_wire(
            account,
            &serde_json::json!({"id":remote,"room_id":account.remote_room,"deleted_at":"2026-01-01T00:00:00Z"}),
        ).unwrap().unwrap();
        state.dot_tombstones.insert(account, marker).unwrap();
    }
    fn candidate(scope: &Scope, row: &Message) -> Candidate {
        Candidate {
            scope: scope.clone(),
            remote_id: row.remote_id.clone().unwrap(),
            source_id: row.id,
            first_observed_ms: scope.epoch.joined_at_ms,
        }
    }
    fn equivalent(ledger: &PendingObservationLedger, state: &Snapshot) {
        let show = |result: Result<()>| result.map_err(|e| format!("{e:?}"));
        assert_eq!(
            show(ledger.validate_for_snapshot(state)),
            show(legacy_validate(ledger, state))
        );
        let (mut old, mut new) = (ledger.clone(), ledger.clone());
        assert_eq!(old.entries, new.entries);
        assert_eq!(
            legacy_reconcile(&mut old, state).map_err(|e| format!("{e:?}")),
            new.reconcile_membership(state)
                .map_err(|e| format!("{e:?}"))
        );
        assert_eq!(old, new);
    }
    #[test]
    fn indexed_pending_evidence_matches_linear_scope_and_source_ambiguity() {
        let (mut state, member, owner) = fixture();
        let (scope, _) = Scope::capture(&state, member, owner).unwrap();
        let account = state.account(member).unwrap().clone();
        let rows = [msg("first", 0), msg("second", 99), msg("third", 100)];
        let ledger = PendingObservationLedger {
            entries: rows.iter().map(|m| candidate(&scope, m)).collect(),
        };
        for row in rows {
            state.append(member, row).unwrap();
        }
        // A duplicate that isn't requested must not taint otherwise unique
        // evidence; the old source_for only considered its requested ID.
        state.append(member, msg("unrelated-duplicate", 0)).unwrap();
        state.append(member, msg("unrelated-duplicate", 0)).unwrap();
        let mut historical = account.clone();
        historical.remote_room = Some("old-room".into());
        insert_deletion(&mut state, &historical, "first");
        equivalent(&ledger, &state);
        assert!(ledger.validate_for_snapshot(&state).is_ok());

        let mut changed = ledger.clone();
        // Same member and epoch ID, distinct exact route. Interleave invalid
        // scope between valid ones: neither cached result may cover another.
        changed.entries[1].scope.profile = "different-profile".into();
        equivalent(&changed, &state);
        assert!(changed.validate_for_snapshot(&state).is_err());
        assert_eq!(changed.reconcile_membership(&state).unwrap(), 1);
        assert_eq!(
            changed.entries,
            vec![ledger.entries[0].clone(), ledger.entries[2].clone()]
        );
        let mut changed = ledger.clone();
        changed.entries[1].scope.epoch.joined_at_ms -= 1;
        equivalent(&changed, &state);
        assert!(changed.validate_for_snapshot(&state).is_err());

        let mut deleted = state.clone();
        insert_deletion(&mut deleted, &account, "second");
        equivalent(&ledger, &deleted);
        let mut reconciled = ledger.clone();
        assert_eq!(reconciled.reconcile_membership(&deleted).unwrap(), 1);
        assert_eq!(
            reconciled.entries,
            vec![ledger.entries[0].clone(), ledger.entries[2].clone()]
        );
        assert!(reconciled.validate_for_snapshot(&deleted).is_ok());
        // An actual requested duplicate must still fail validation, not
        // resolve to first/last. Reconcile is membership-only as before.
        let mut ambiguous = state.clone();
        ambiguous.append(member, msg("second", 0)).unwrap();
        equivalent(&ledger, &ambiguous);
        assert!(ledger.validate_for_snapshot(&ambiguous).is_err());
        assert_eq!(ledger.clone().reconcile_membership(&ambiguous).unwrap(), 0);
        for kind in 0..4 {
            let mut invalid = state.clone();
            let rows = &mut invalid.conversations.get_mut(&member).unwrap().messages;
            match kind {
                0 => {
                    rows.remove(1);
                }
                1 => rows[1].id = Id::new_v4(),
                2 => rows[1].role = Role::User,
                _ => rows[1].delivery = Delivery::Unknown,
            }
            equivalent(&ledger, &invalid);
            assert!(ledger.validate_for_snapshot(&invalid).is_err());
        }
        let mut rejoined = state.clone();
        rejoined.rooms[0].member_epochs.get_mut(&member).unwrap().id = Id::new_v4();
        equivalent(&ledger, &rejoined);
        assert_eq!(ledger.clone().reconcile_membership(&rejoined).unwrap(), 3);
        let mut duplicate_owner = state.clone();
        duplicate_owner
            .rooms
            .push(Room::new("duplicate owner", vec![member], RoomMode::Manual).unwrap());
        equivalent(&ledger, &duplicate_owner);
        assert_eq!(
            ledger
                .clone()
                .reconcile_membership(&duplicate_owner)
                .unwrap(),
            3
        );
        let mut malformed = ledger.clone();
        malformed.entries.push(malformed.entries[0].clone());
        equivalent(&malformed, &state);
        assert!(malformed.validate_for_snapshot(&state).is_err());
        let singleton = PendingObservationLedger {
            entries: vec![ledger.entries[0].clone()],
        };
        equivalent(&singleton, &state);
        equivalent(&singleton, &ambiguous);
    }

    fn bulk_fixture(
        members: usize,
        sources: usize,
        candidates: usize,
        tombstones: usize,
    ) -> Snapshot {
        let mut state = Snapshot::default();
        let mut roster = Vec::new();
        for i in 0..members {
            let mut account = Account::new(
                &format!("member-{i}"),
                Provider::Dot,
                Provider::Dot.default_url(),
                "",
            )
            .unwrap();
            account.remote_profile = Some(format!("profile-{i}"));
            account.remote_room = Some(format!("room-{i}"));
            state.add_account(account.clone()).unwrap();
            roster.push(account);
        }
        let room = Room::new(
            "bulk fixture",
            roster.iter().map(|a| a.id).collect(),
            RoomMode::Manual,
        )
        .unwrap();
        let owner = room.id;
        state.rooms.push(room);
        let mut ledger = PendingObservationLedger::default();
        for account in roster {
            let (scope, _) = Scope::capture(&state, account.id, owner).unwrap();
            let rows: Vec<_> = (0..sources)
                .map(|i| msg(&format!("source-{i}"), 0))
                .collect();
            ledger
                .entries
                .extend(rows.iter().take(candidates).map(|m| candidate(&scope, m)));
            state.conversations.insert(
                account.id,
                crate::Conversation {
                    account: account.id,
                    messages: rows,
                },
            );
            for i in 0..tombstones {
                insert_deletion(&mut state, &account, &format!("deleted-other-{i}"));
            }
        }
        state.group_pending = ledger;
        state.validate().unwrap();
        state
    }
    fn store_roundtrip(state: &Snapshot) -> u64 {
        let dir = tempfile::tempdir().unwrap();
        let store = crate::Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(state).unwrap();
        let bytes = std::fs::metadata(store.path()).unwrap().len();
        assert!(bytes <= crate::store::MAX_STORE_BYTES);
        let reopened = store.load().unwrap();
        assert_eq!(reopened.group_pending, state.group_pending);
        assert_eq!(
            serde_json::to_value(reopened).unwrap(),
            serde_json::to_value(state).unwrap()
        );
        bytes
    }
    #[test]
    fn indexed_pending_ledger_roundtrips_through_store_save_and_load() {
        let state = bulk_fixture(2, 128, 16, 32);
        equivalent(&state.group_pending, &state);
        assert!(store_roundtrip(&state) > 0);
    }
    #[test]
    #[ignore = "explicit synthetic timing fixture; not a CI performance assertion"]
    fn benchmark_indexed_pending_evidence_against_linear_oracle() {
        use std::{hint::black_box, time::Instant};
        let state = bulk_fixture(8, 2_000, 512, 512);
        let ledger = &state.group_pending;
        assert_eq!(ledger.len(), MAX_PENDING_GLOBAL);
        equivalent(ledger, &state);
        let bytes = store_roundtrip(&state);
        eprintln!(
            "8 x 2k canonical rows, 4096 pending, 4096 unrelated tombstones: actual Store bytes {bytes}"
        );
        fn paired(name: &str, mut old: impl FnMut() -> f64, mut new: impl FnMut() -> f64) {
            old();
            new(); // untimed warm-up samples
            let (mut baseline, mut indexed) = (Vec::new(), Vec::new());
            for i in 0..7 {
                if i % 2 == 0 {
                    baseline.push(old());
                    indexed.push(new());
                } else {
                    indexed.push(new());
                    baseline.push(old());
                }
            }
            baseline.sort_by(f64::total_cmp);
            indexed.sort_by(f64::total_cmp);
            eprintln!(
                "{name}: old {:.3} ms [{:.3}–{:.3}], index {:.3} ms [{:.3}–{:.3}]",
                baseline[3], baseline[0], baseline[6], indexed[3], indexed[0], indexed[6]
            );
        }
        let timed = |f: &dyn Fn()| {
            let start = Instant::now();
            f();
            start.elapsed().as_secs_f64() * 1000.0
        };
        paired(
            "ledger validate",
            || timed(&|| legacy_validate(black_box(ledger), black_box(&state)).unwrap()),
            || {
                timed(&|| {
                    black_box(ledger)
                        .validate_for_snapshot(black_box(&state))
                        .unwrap()
                })
            },
        );
        let reconcile = |f: &dyn Fn(&mut PendingObservationLedger, &Snapshot) -> Result<usize>| {
            let mut copy = ledger.clone(); // exclude cloning from both timings
            let start = Instant::now();
            assert_eq!(
                black_box(f(black_box(&mut copy), black_box(&state))).unwrap(),
                0
            );
            start.elapsed().as_secs_f64() * 1000.0
        };
        paired(
            "ledger reconcile",
            || reconcile(&legacy_reconcile),
            || reconcile(&PendingObservationLedger::reconcile_membership),
        );
        let sparse = PendingObservationLedger {
            entries: vec![ledger.entries[0].clone()],
        };
        paired(
            "single pending validation",
            || timed(&|| legacy_validate(black_box(&sparse), black_box(&state)).unwrap()),
            || {
                timed(&|| {
                    black_box(&sparse)
                        .validate_for_snapshot(black_box(&state))
                        .unwrap()
                })
            },
        );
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
