//! Conservative session-local new group observations from existing polling.
//! A first complete scan is a baseline, not unread history or a reply.
use crate::{
    Account, Credentials, Delivery, Error, Id, MemberEpoch, Message, Provider, Result, Role, Room,
    Snapshot, active_route::RouteUse, dot_history_cursor::CatchUpReport,
    dot_tombstone::DirectDeletionIndex, observed_unread::Summary,
    room_projected_provenance::ProjectionProvenance,
};
use std::collections::{BTreeMap, BTreeSet};

const MAX_ROUTES: usize = 512;
const MAX_ROWS_PER_ROOM: usize = 256;

fn room(state: &Snapshot, id: Id) -> Option<&Room> {
    let mut rooms = state.rooms.iter().filter(|r| r.id == id);
    let room = rooms.next()?;
    rooms.next().is_none().then_some(room)
}

/// Exact ordered current roster, including account configuration and random
/// ephemeral credential generations (never credential bytes or text output).
/// A digest keeps many per-member scan baselines bounded.
fn roster_digest(state: &Snapshot, credentials: &Credentials, room_id: Id) -> Result<[u8; 32]> {
    let room = room(state, room_id).ok_or(Error::Conflict)?;
    if room.members.is_empty() || room.members.len() > MAX_ROUTES {
        return Err(Error::Conflict);
    }
    let mut seen = BTreeSet::new();
    let mut digest = ring::digest::Context::new(&ring::digest::SHA256);
    digest.update(b"conclave.group-observed-unread-roster.v1\0");
    digest.update(room_id.as_bytes());
    for member in &room.members {
        if !seen.insert(*member) {
            return Err(Error::Conflict);
        }
        let active = state.active_account(*member, RouteUse::Group(room_id))?;
        let bytes = serde_json::to_vec(&(
            active.account(),
            room.member_epoch(*member)?,
            credentials.generation(*member),
        ))
        .map_err(|_| Error::Local)?;
        digest.update(&(bytes.len() as u64).to_be_bytes());
        digest.update(&bytes);
    }
    Ok(digest.finish().as_ref().try_into().expect("SHA256"))
}

/// Same exact accepted current-epoch user-delivery boundary as the existing
/// GroupHistoryScope. This is only a scan anchor, not reply correlation.
fn current_anchor(
    state: &Snapshot,
    group: &Room,
    member: Id,
    epoch: MemberEpoch,
) -> Option<String> {
    let delivery = group.member_deliveries.get(&member)?;
    if delivery.epoch != epoch.id
        || state
            .dot_message_deleted_at(member, &delivery.remote_id)
            .is_some()
    {
        return None;
    }
    let mut rows = state
        .messages(member)
        .iter()
        .filter(|m| m.remote_id.as_deref() == Some(delivery.remote_id.as_str()));
    let row = rows.next()?;
    (rows.next().is_none()
        && row.id == delivery.turn
        && row.role == Role::User
        && row.member == Some(member)
        && row.delivery == Delivery::Accepted)
        .then(|| delivery.remote_id.clone())
}

#[derive(Clone, PartialEq, Eq)]
struct Key {
    room: Id,
    account: Account,
    epoch: MemberEpoch,
    credential: Id,
    watch: Id,
    roster: [u8; 32],
    anchor: Option<String>,
}
impl Key {
    fn current(&self, state: &Snapshot, credentials: &Credentials) -> bool {
        self.current_with_roster(
            state,
            credentials,
            roster_digest(state, credentials, self.room).ok(),
        )
    }
    fn current_with_roster(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        roster: Option<[u8; 32]>,
    ) -> bool {
        state
            .active_account_for(&self.account, RouteUse::Group(self.room))
            .is_ok()
            && credentials.generation(self.account.id) == Some(self.credential)
            && roster == Some(self.roster)
            && room(state, self.room).is_some_and(|r| {
                r.member_epoch(self.account.id).ok() == Some(self.epoch)
                    && current_anchor(state, r, self.account.id, self.epoch) == self.anchor
            })
    }
}
/// Captured at start of the already-authorized selected-group poll.
pub struct ScanPin {
    key: Key,
    started_ms: u64,
    normal: bool,
}
impl ScanPin {
    pub fn capture(
        state: &Snapshot,
        credentials: &Credentials,
        group: Id,
        member: Id,
        watch: Id,
        boundary: &ScanBoundary<'_>,
    ) -> Result<Self> {
        let account = state
            .active_account(member, RouteUse::Group(group))?
            .account();
        let epoch = room(state, group)
            .ok_or(Error::Conflict)?
            .member_epoch(member)?;
        if account.provider != Provider::Dot
            || account.remote_room.is_none()
            || account.remote_profile.is_none()
            || watch.is_nil()
            || boundary.started_ms < epoch.joined_at_ms
        {
            return Err(Error::Conflict);
        }
        let key = Key {
            room: group,
            account: account.clone(),
            epoch,
            credential: credentials
                .generation(member)
                .ok_or(Error::MissingCredential)?,
            watch,
            roster: roster_digest(state, credentials, group)?,
            anchor: boundary.anchor.map(str::to_owned),
        };
        if boundary.normal && !key.current(state, credentials) {
            return Err(Error::Conflict);
        }
        Ok(Self {
            key,
            started_ms: boundary.started_ms,
            normal: boundary.normal,
        })
    }
}
/// Session-local explicit one-shot notice scope. Contains only route
/// identities and revisions, never message text or credentials.
#[derive(Clone, PartialEq, Eq)]
pub struct GroupNoticePin {
    room: Id,
    watch: Id,
    roster: [u8; 32],
    lifecycle: Vec<Option<Id>>,
    armed_ms: u64,
}
fn notice_lifecycle(state: &Snapshot, id: Id) -> Result<Vec<Option<Id>>> {
    room(state, id)
        .ok_or(Error::Conflict)?
        .members
        .iter()
        .map(|member| state.account_lifecycle_revision(*member))
        .collect()
}
impl GroupNoticePin {
    pub fn capture(
        state: &Snapshot,
        credentials: &Credentials,
        watched: (Id, Id),
        armed_ms: u64,
    ) -> Result<Self> {
        let (id, watch) = watched;
        if id.is_nil() || watch.is_nil() || armed_ms == 0 {
            return Err(Error::Conflict);
        }
        let group = room(state, id).ok_or(Error::Conflict)?;
        let roster = roster_digest(state, credentials, id)?;
        if !group.members.iter().any(|&member| {
            credentials.generation(member).is_some()
                && state
                    .active_account(member, RouteUse::Group(id))
                    .is_ok_and(|active| {
                        let account = active.account();
                        account.provider == Provider::Dot
                            && account.remote_profile.is_some()
                            && account.remote_room.is_some()
                    })
        }) {
            return Err(Error::Conflict);
        }
        Ok(Self {
            room: id,
            watch,
            roster,
            lifecycle: notice_lifecycle(state, id)?,
            armed_ms,
        })
    }
    pub fn room(&self) -> Id {
        self.room
    }
    pub fn current(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        watched: Option<(Id, Id)>,
    ) -> bool {
        watched == Some((self.room, self.watch))
            && roster_digest(state, credentials, self.room).ok() == Some(self.roster)
            && notice_lifecycle(state, self.room).is_ok_and(|current| current == self.lifecycle)
    }
    /// The normal scan already proved its exact roster on both snapshots;
    /// keep that shared evidence and independently check lifecycle revisions.
    fn admits_scan(&self, before: &Snapshot, after: &Snapshot, pin: &ScanPin) -> bool {
        let key = &pin.key;
        self.room == key.room
            && self.watch == key.watch
            && self.roster == key.roster
            && pin.started_ms >= self.armed_ms
            && notice_lifecycle(before, self.room).is_ok_and(|current| current == self.lifecycle)
            && notice_lifecycle(after, self.room).is_ok_and(|current| current == self.lifecycle)
    }
}
/// Session-local enabled boundary. Construct only after a successful settings
/// save or when opening an already-enabled workspace; never persist this pin.
pub struct GroupNoticePreference {
    generation: Id,
    enabled_ms: u64,
}
impl GroupNoticePreference {
    pub fn from_committed(state: &Snapshot, enabled_ms: u64) -> Option<Self> {
        (state.local_settings.dot_group_notifications && enabled_ms != 0).then(|| Self {
            generation: Id::new_v4(),
            enabled_ms,
        })
    }
    pub fn capture(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        watched: (Id, Id),
    ) -> Result<GroupGlobalNoticePin> {
        if !state.local_settings.dot_group_notifications {
            return Err(Error::Conflict);
        }
        Ok(GroupGlobalNoticePin {
            preference: self.generation,
            scope: GroupNoticePin::capture(state, credentials, watched, self.enabled_ms)?,
        })
    }
}
/// Captured before an existing poll starts; a toggle off/on invalidates all
/// earlier captures even if the final persisted preference is again enabled.
pub struct GroupGlobalNoticePin {
    preference: Id,
    scope: GroupNoticePin,
}
impl GroupGlobalNoticePin {
    fn admits_scan(
        &self,
        preference: &GroupNoticePreference,
        before: &Snapshot,
        after: &Snapshot,
        pin: &ScanPin,
    ) -> bool {
        self.preference == preference.generation
            && before.local_settings.dot_group_notifications
            && after.local_settings.dot_group_notifications
            && self.scope.admits_scan(before, after, pin)
    }
}
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct GroupNoticeEvidence {
    pub one_shot: bool,
    pub global: bool,
}
pub struct ScanBoundary<'a> {
    pub anchor: Option<&'a str>,
    pub started_ms: u64,
    /// False for forced overlap/recovery scans.
    pub normal: bool,
}
pub struct CompletedScan<'a> {
    pub pin: &'a ScanPin,
    pub report: &'a CatchUpReport,
    /// Actual remote IDs from this bounded scan before it was consumed.
    pub observed_ids: &'a BTreeSet<String>,
    /// Capture before merging/saving, to reject future provider dates.
    pub sampled_ms: u64,
    /// Actual successful commit/no-change completion, used as next baseline.
    pub completed_ms: u64,
    pub window_inactive: bool,
}
struct Baseline {
    key: Key,
    completed_ms: u64,
}

#[derive(Default)]
pub struct GroupObservedUnread {
    watch: Option<(Id, Id)>,
    baselines: BTreeMap<Id, Baseline>,
    markers: BTreeMap<Id, RoomMarkers>,
}
struct RoomMarkers {
    roster: [u8; 32],
    revision: Id,
    rows: BTreeMap<Id, ProjectionProvenance>,
    limit_reached: bool,
}
#[derive(Clone, PartialEq, Eq)]
pub struct GroupReadPin {
    room: Id,
    roster: [u8; 32],
    revision: Id,
    rows: BTreeMap<Id, ProjectionProvenance>,
    limit_reached: bool,
}
impl GroupReadPin {
    pub fn room(&self) -> Id {
        self.room
    }
    pub fn summary(&self) -> Summary {
        Summary {
            count: self.rows.len(),
            limit_reached: self.limit_reached,
        }
    }
}

fn row_matches(
    account: &Account,
    epoch: MemberEpoch,
    row: &Message,
    stamp: &ProjectionProvenance,
) -> bool {
    stamp.matches(account, epoch)
        && row.role == Role::Assistant
        && row.delivery == Delivery::Accepted
        && row.member == Some(stamp.member)
        && row.remote_id.as_deref() == Some(stamp.remote_id.as_str())
}

fn verified_source<'a>(
    account: &Account,
    row: &Message,
    stamp: &ProjectionProvenance,
    source: &'a Message,
) -> Option<&'a Message> {
    if !stamp.matches_source(source)
        || row.text != source.text
        || row.created_at_ms != source.created_at_ms
        || row.dot_attachments != source.dot_attachments
        || source
            .dot_observation
            .as_ref()
            .is_some_and(|o| o.elicitation.is_some())
    {
        return None;
    }
    crate::dot_observation::verified_created_at_ns(source, account.remote_room.as_deref()?)?;
    Some(source)
}

/// Resolve only a current stamped public group row against its exact
/// canonical source. Historical/frozen rows cannot become unread markers.
fn current_source<'a>(
    state: &'a Snapshot,
    group: &Room,
    row: &Message,
    stamp: &ProjectionProvenance,
) -> Option<&'a Message> {
    let account = state
        .active_account(stamp.member, RouteUse::Group(group.id))
        .ok()?
        .account();
    let epoch = group.member_epoch(stamp.member).ok()?;
    if !row_matches(account, epoch, row, stamp)
        || state
            .dot_group_message_deleted_at(group.id, row.id)
            .is_some()
        || state
            .dot_message_deleted_at(stamp.member, &stamp.remote_id)
            .is_some()
    {
        return None;
    }
    let mut sources = state
        .messages(stamp.member)
        .iter()
        .filter(|m| m.remote_id.as_deref() == Some(stamp.remote_id.as_str()));
    let source = sources.next()?;
    if sources.next().is_some() {
        return None;
    }
    verified_source(account, row, stamp, source)
}

/// One read-only member proof for a marker projection. Borrow only canonical
/// rows for requested remote IDs. A duplicate poisons its exact key, not an
/// unrelated marker; there is no first-match fallback or persistent cache.
struct MemberSourceIndex<'a> {
    account: &'a Account,
    epoch: MemberEpoch,
    deleted: DirectDeletionIndex<'a>,
    sources: BTreeMap<&'a str, Option<&'a Message>>,
}

impl<'a> MemberSourceIndex<'a> {
    fn capture(
        state: &'a Snapshot,
        group: &Room,
        member: Id,
        targets: &BTreeSet<&str>,
    ) -> Option<Self> {
        let account = state
            .active_account(member, RouteUse::Group(group.id))
            .ok()?
            .account();
        let epoch = group.member_epoch(member).ok()?;
        let mut sources = BTreeMap::new();
        for row in state.messages(member) {
            if let Some(remote) = row.remote_id.as_deref()
                && targets.contains(remote)
            {
                sources
                    .entry(remote)
                    .and_modify(|source| *source = None)
                    .or_insert(Some(row));
            }
        }
        Some(Self {
            account,
            epoch,
            deleted: state.dot_direct_deletion_index(member),
            sources,
        })
    }
    fn source(&self, row: &Message, stamp: &ProjectionProvenance) -> Option<&'a Message> {
        if !row_matches(self.account, self.epoch, row, stamp)
            || self.deleted.contains(&stamp.remote_id)
        {
            return None;
        }
        let source = self
            .sources
            .get(stamp.remote_id.as_str())
            .copied()
            .flatten()?;
        verified_source(self.account, row, stamp, source)
    }
}

fn fresh_group_rows(
    before: &Snapshot,
    after: &Snapshot,
    completed: &CompletedScan<'_>,
    lower: u64,
) -> BTreeMap<Id, ProjectionProvenance> {
    let key = &completed.pin.key;
    let Some(group) = room(after, key.room) else {
        return BTreeMap::new();
    };
    let Some(previous) = room(before, key.room) else {
        return BTreeMap::new();
    };
    let member = key.account.id;
    let known_rows: BTreeSet<_> = previous.messages.iter().map(|m| m.id).collect();
    let known_sources: BTreeSet<_> = before.messages(member).iter().map(|m| m.id).collect();
    let known_remote: BTreeSet<_> = before
        .messages(member)
        .iter()
        .filter_map(|m| m.remote_id.as_deref())
        .collect();
    // Legacy/saved private routes are never considered a new public source.
    let saved_key = format!(
        "{member}:remote:{}",
        key.account.remote_room.as_deref().unwrap_or_default()
    );
    let saved = before.saved_sessions.get(&saved_key);
    let historical: BTreeSet<_> = before
        .rooms
        .iter()
        .flat_map(|r| r.projection_provenance.values())
        .filter(|stamp| {
            stamp.member == member
                && key.account.remote_profile.as_deref() == Some(stamp.profile.as_str())
                && key.account.remote_room.as_deref() == Some(stamp.remote_room.as_str())
                && key.account.dot_account_id == stamp.workspace
        })
        .map(|stamp| stamp.remote_id.as_str())
        .collect();
    // Migrated legacy group rows have no exact source route/epoch stamp.
    // A same-member remote ID already visible there is not demonstrably
    // new, even when the current poll creates a fresh stamped projection.
    let legacy_known: BTreeSet<_> = before
        .rooms
        .iter()
        .flat_map(|r| {
            r.messages
                .iter()
                .filter(|m| {
                    m.member == Some(member) && !r.projection_provenance.contains_key(&m.id)
                })
                .filter_map(|m| m.remote_id.as_deref())
        })
        .collect();
    group
        .messages
        .iter()
        .filter_map(|row| {
            let stamp = group.projection_provenance.get(&row.id)?;
            if stamp.member != member
                || stamp.epoch != key.epoch
                || known_rows.contains(&row.id)
                || known_sources.contains(&stamp.source_id)
                || known_remote.contains(stamp.remote_id.as_str())
                || historical.contains(stamp.remote_id.as_str())
                || legacy_known.contains(stamp.remote_id.as_str())
                || saved.is_some_and(|c| {
                    c.messages.iter().any(|m| {
                        m.id == stamp.source_id
                            || m.remote_id.as_deref() == Some(stamp.remote_id.as_str())
                    })
                })
                || !completed.observed_ids.contains(&stamp.remote_id)
                || before
                    .dot_message_deleted_at(member, &stamp.remote_id)
                    .is_some()
            {
                return None;
            }
            let source = current_source(after, group, row, stamp)?;
            let stamp_ms = source.created_at_ms;
            (stamp_ms > lower
                && stamp_ms > key.epoch.joined_at_ms
                && stamp_ms <= completed.sampled_ms
                && completed.completed_ms.saturating_sub(stamp_ms) <= 60_000)
                .then(|| (row.id, stamp.clone()))
        })
        .collect()
}

impl RoomMarkers {
    fn visible(&self, state: &Snapshot, id: Id) -> BTreeMap<Id, ProjectionProvenance> {
        let Some(group) = room(state, id) else {
            return BTreeMap::new();
        };
        let candidates = group.messages.iter().filter_map(|row| {
            let stamp = self.rows.get(&row.id)?;
            (group.projection_provenance.get(&row.id) == Some(stamp)).then_some((row, stamp))
        });
        // One or two markers did not amortize the indices in the bounded
        // large-history fixture; keep exact singleton checks for this sparse path.
        if self.rows.len() <= 2 {
            return candidates
                .filter_map(|(row, stamp)| {
                    current_source(state, group, row, stamp)?;
                    Some((row.id, stamp.clone()))
                })
                .collect();
        }
        let candidates: Vec<_> = candidates.collect();
        if candidates.is_empty() {
            return BTreeMap::new();
        }
        let mut targets = BTreeMap::<Id, BTreeSet<&str>>::new();
        for (_, stamp) in &candidates {
            targets
                .entry(stamp.member)
                .or_default()
                .insert(&stamp.remote_id);
        }
        let members: BTreeMap<_, _> = targets
            .into_iter()
            .filter_map(|(member, targets)| {
                Some((
                    member,
                    MemberSourceIndex::capture(state, group, member, &targets)?,
                ))
            })
            .collect();
        // Group stamps select their own historical scope. Keep that check
        // independently of the current member's direct deletion index.
        let deleted = state.dot_group_deleted_rows(id);
        candidates
            .into_iter()
            .filter_map(|(row, stamp)| {
                if deleted.contains(&row.id) {
                    return None;
                }
                members.get(&stamp.member)?.source(row, stamp)?;
                Some((row.id, stamp.clone()))
            })
            .collect()
    }
}
impl GroupObservedUnread {
    /// Watch restart/navigation stops baselines, not current valid group
    /// markers already observed during this session.
    pub fn set_watch(&mut self, current: Option<(Id, Id)>) {
        if self.watch != current {
            self.watch = current;
            self.baselines.clear();
        }
    }
    pub fn discard_member_baseline(&mut self, room: Id, member: Id, watch: Id) {
        if self
            .baselines
            .get(&member)
            .is_some_and(|b| b.key.room == room && b.key.watch == watch)
        {
            self.baselines.remove(&member);
        }
    }
    pub fn reconcile(&mut self, state: &Snapshot, credentials: &Credentials) {
        let mut rosters = BTreeMap::new();
        self.baselines.retain(|_, b| {
            let roster = *rosters
                .entry(b.key.room)
                .or_insert_with(|| roster_digest(state, credentials, b.key.room).ok());
            b.key.current_with_roster(state, credentials, roster)
        });
        self.markers.retain(|id, m| {
            let roster = *rosters
                .entry(*id)
                .or_insert_with(|| roster_digest(state, credentials, *id).ok());
            if roster != Some(m.roster) {
                return false;
            }
            let visible = m.visible(state, *id);
            if visible != m.rows {
                m.rows = visible;
                m.revision = Id::new_v4();
            }
            !m.rows.is_empty() || m.limit_reached
        });
    }
    /// Called only after the scoped polling merge has successfully committed,
    /// or proved no change to the already committed state. No transport.
    pub fn complete_scan(
        &mut self,
        before: &Snapshot,
        after: &Snapshot,
        credentials: &Credentials,
        completed: CompletedScan<'_>,
    ) {
        self.complete_scan_with_notice(before, after, credentials, completed, None);
    }
    /// Same completed scan, with an optional independently armed notice.
    /// Returns only admitted fresh public-message evidence, not completion.
    /// Unread recording remains conditional on the original inactive-window
    /// rule; a focused window may consume a one-shot without creating a marker.
    pub fn complete_scan_with_notice(
        &mut self,
        before: &Snapshot,
        after: &Snapshot,
        credentials: &Credentials,
        completed: CompletedScan<'_>,
        notice: Option<&GroupNoticePin>,
    ) -> bool {
        self.complete_scan_with_notices(before, after, credentials, completed, notice, None)
            .one_shot
    }
    /// Evaluate independently armed global and one-shot notices from the same
    /// complete committed scan. Global evidence requires inactive window and
    /// a still-current enabled preference; unread and Bell semantics remain
    /// unchanged. The caller may coalesce both into one generic notice.
    pub fn complete_scan_with_notices(
        &mut self,
        before: &Snapshot,
        after: &Snapshot,
        credentials: &Credentials,
        completed: CompletedScan<'_>,
        notice: Option<&GroupNoticePin>,
        global: Option<(&GroupGlobalNoticePin, &GroupNoticePreference)>,
    ) -> GroupNoticeEvidence {
        let key = &completed.pin.key;
        if self.watch != Some((key.room, key.watch)) {
            return GroupNoticeEvidence::default();
        }
        self.reconcile(after, credentials);
        let complete = completed.report.pages > 0
            && !completed.report.has_more
            && completed.report.gaps.is_empty()
            && completed.report.skipped == 0
            && completed.report.duplicate_ids == 0;
        if !completed.pin.normal
            || !complete
            || completed.sampled_ms < completed.pin.started_ms
            || completed.completed_ms < completed.sampled_ms
            || !key.current(before, credentials)
            || !key.current(after, credentials)
        {
            self.discard_member_baseline(key.room, key.account.id, key.watch);
            return GroupNoticeEvidence::default();
        }
        let previous = self.baselines.remove(&key.account.id);
        if previous
            .as_ref()
            .is_some_and(|b| b.key == *key && completed.pin.started_ms < b.completed_ms)
        {
            return GroupNoticeEvidence::default(); // backward clock; next clean scan is baseline only
        }
        if self.baselines.len() >= MAX_ROUTES {
            return GroupNoticeEvidence::default();
        }
        self.baselines.insert(
            key.account.id,
            Baseline {
                key: key.clone(),
                completed_ms: completed.completed_ms,
            },
        );
        let Some(previous) = previous.filter(|b| b.key == *key) else {
            return GroupNoticeEvidence::default();
        };
        let notice = notice.filter(|pin| pin.admits_scan(before, after, completed.pin));
        let global = global.filter(|(pin, preference)| {
            completed.window_inactive && pin.admits_scan(preference, before, after, completed.pin)
        });
        if !completed.window_inactive && notice.is_none() {
            return GroupNoticeEvidence::default();
        }
        let fresh = fresh_group_rows(before, after, &completed, previous.completed_ms);
        let qualifies = |pin: &GroupNoticePin| {
            room(after, key.room).is_some_and(|group| {
                group
                    .messages
                    .iter()
                    .any(|row| fresh.contains_key(&row.id) && row.created_at_ms > pin.armed_ms)
            })
        };
        let qualified = GroupNoticeEvidence {
            one_shot: notice.is_some_and(qualifies),
            global: global.is_some_and(|(pin, _)| qualifies(&pin.scope)),
        };
        if !completed.window_inactive
            || fresh.is_empty()
            || (!self.markers.contains_key(&key.room) && self.markers.len() >= MAX_ROUTES)
        {
            return qualified;
        }
        let markers = self.markers.entry(key.room).or_insert_with(|| RoomMarkers {
            roster: key.roster,
            revision: Id::new_v4(),
            rows: BTreeMap::new(),
            limit_reached: false,
        });
        let mut changed = false;
        for (id, stamp) in fresh {
            if markers.rows.contains_key(&id) {
                continue;
            }
            changed = true;
            if markers.rows.len() >= MAX_ROWS_PER_ROOM {
                markers.limit_reached = true;
            } else {
                markers.rows.insert(id, stamp);
            }
        }
        if changed {
            markers.revision = Id::new_v4();
        }
        qualified
    }
    pub fn read_pin(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        id: Id,
    ) -> Option<GroupReadPin> {
        let markers = self.markers.get(&id)?;
        if roster_digest(state, credentials, id).ok() != Some(markers.roster) {
            return None;
        }
        let rows = markers.visible(state, id);
        if rows.is_empty() && !markers.limit_reached {
            return None;
        }
        Some(GroupReadPin {
            room: id,
            roster: markers.roster,
            revision: markers.revision,
            rows,
            limit_reached: markers.limit_reached,
        })
    }
    pub fn summary(&self, state: &Snapshot, credentials: &Credentials, id: Id) -> Option<Summary> {
        self.read_pin(state, credentials, id).map(|p| p.summary())
    }
    pub fn mark_read(
        &mut self,
        state: &Snapshot,
        credentials: &Credentials,
        pin: &GroupReadPin,
    ) -> bool {
        if self.read_pin(state, credentials, pin.room).as_ref() != Some(pin) {
            return false;
        }
        self.markers.remove(&pin.room);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        RoomMode,
        dot_history_cursor::{ForwardScan, GroupHistoryScope, HistoryGap},
    };
    use serde_json::json;
    fn setup() -> (Snapshot, Credentials, Account, Id, Id) {
        let mut s = Snapshot::default();
        let mut a =
            Account::new("synthetic", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some("fixture-profile".into());
        a.remote_room = Some("fixture-room".into());
        s.add_account(a.clone()).unwrap();
        let group = s
            .create_owned_room("group", vec![a.id], RoomMode::Manual)
            .unwrap();
        s.rooms[0]
            .member_epochs
            .get_mut(&a.id)
            .unwrap()
            .joined_at_ms = 100_000;
        let mut credentials = Credentials::default();
        credentials.set(a.id, "synthetic-only".into()).unwrap();
        (s, credentials, a, group, Id::new_v4())
    }
    fn wire(id: &str, ms: u64) -> serde_json::Value {
        // Fixed synthetic timestamps, all within the first hour of 1970.
        // The project's time crate enables parsing, not formatting.
        assert!(ms < 3_600_000);
        let stamp = format!(
            "1970-01-01T00:{:02}:{:02}.{:03}Z",
            ms / 60_000,
            (ms / 1_000) % 60,
            ms % 1_000
        );
        json!({"id":id,"room_id":"fixture-room","account_user_id":"fixture-dot-member","created_at":stamp,"content":{"text":"local fixture"}})
    }
    struct Run<'a> {
        room: Id,
        watch: Id,
        started: u64,
        completed: u64,
        rows: Vec<serde_json::Value>,
        normal: bool,
        inactive: bool,
        force_gap: bool,
        credentials: &'a Credentials,
        account: &'a Account,
    }
    fn poll(s: &mut Snapshot, markers: &mut GroupObservedUnread, run: Run<'_>) {
        assert!(!poll_notice(s, markers, run, None));
    }
    fn poll_notice(
        s: &mut Snapshot,
        markers: &mut GroupObservedUnread,
        run: Run<'_>,
        notice: Option<&GroupNoticePin>,
    ) -> bool {
        poll_notice_report(s, markers, run, notice, |_| {})
    }
    fn poll_notice_report(
        s: &mut Snapshot,
        markers: &mut GroupObservedUnread,
        run: Run<'_>,
        notice: Option<&GroupNoticePin>,
        mutate_report: impl FnOnce(&mut CatchUpReport),
    ) -> bool {
        poll_both(s, markers, run, notice, None, mutate_report).one_shot
    }
    fn poll_both(
        s: &mut Snapshot,
        markers: &mut GroupObservedUnread,
        run: Run<'_>,
        notice: Option<&GroupNoticePin>,
        global: Option<(&GroupGlobalNoticePin, &GroupNoticePreference)>,
        mutate_report: impl FnOnce(&mut CatchUpReport),
    ) -> GroupNoticeEvidence {
        let (scope, _) =
            GroupHistoryScope::capture(s, run.credentials, run.room, run.account.id, run.normal)
                .unwrap();
        let pin = ScanPin::capture(
            s,
            run.credentials,
            run.room,
            run.account.id,
            run.watch,
            &ScanBoundary {
                anchor: scope.after(),
                started_ms: run.started,
                normal: run.normal,
            },
        )
        .unwrap();
        let page = crate::dot::verified_group_unread_page_fixture(
            run.account,
            scope.after(),
            &json!({"items":run.rows,"has_more":run.force_gap}),
        )
        .unwrap();
        let mut scan = ForwardScan::new(
            run.account,
            run.credentials.generation(run.account.id).unwrap(),
            scope.after(),
        )
        .unwrap();
        assert!(scan.accept(page).unwrap().is_none());
        let scan = scan.finish().unwrap();
        let mut report = scan.report().clone();
        if run.force_gap {
            assert!(report.gaps.contains(&HistoryGap::MissingForwardCursor));
        }
        let ids = scan.observed_ids().clone();
        let before = s.clone();
        scan.merge_group(s, run.credentials, &scope, run.completed)
            .unwrap();
        mutate_report(&mut report);
        let completed = CompletedScan {
            pin: &pin,
            report: &report,
            observed_ids: &ids,
            sampled_ms: run.completed,
            completed_ms: run.completed,
            window_inactive: run.inactive,
        };
        markers.complete_scan_with_notices(&before, s, run.credentials, completed, notice, global)
    }
    // Exact I575 single-row resolution as the differential oracle.
    fn old_current_source<'a>(
        state: &'a Snapshot,
        group: &Room,
        row: &Message,
        stamp: &ProjectionProvenance,
    ) -> Option<&'a Message> {
        let account = state
            .active_account(stamp.member, RouteUse::Group(group.id))
            .ok()?
            .account();
        let epoch = group.member_epoch(stamp.member).ok()?;
        if !stamp.matches(account, epoch)
            || row.role != Role::Assistant
            || row.delivery != Delivery::Accepted
            || row.member != Some(stamp.member)
            || row.remote_id.as_deref() != Some(stamp.remote_id.as_str())
            || state
                .dot_group_message_deleted_at(group.id, row.id)
                .is_some()
            || state
                .dot_message_deleted_at(stamp.member, &stamp.remote_id)
                .is_some()
        {
            return None;
        }
        let mut sources = state
            .messages(stamp.member)
            .iter()
            .filter(|m| m.remote_id.as_deref() == Some(stamp.remote_id.as_str()));
        let source = sources.next()?;
        if sources.next().is_some()
            || !stamp.matches_source(source)
            || row.text != source.text
            || row.created_at_ms != source.created_at_ms
            || row.dot_attachments != source.dot_attachments
            || source
                .dot_observation
                .as_ref()
                .is_some_and(|o| o.elicitation.is_some())
        {
            return None;
        }
        crate::dot_observation::verified_created_at_ns(source, account.remote_room.as_deref()?)?;
        Some(source)
    }

    fn old_visible(
        markers: &RoomMarkers,
        state: &Snapshot,
        id: Id,
    ) -> BTreeMap<Id, ProjectionProvenance> {
        let Some(group) = room(state, id) else {
            return BTreeMap::new();
        };
        group
            .messages
            .iter()
            .filter_map(|row| {
                let stamp = markers.rows.get(&row.id)?;
                if group.projection_provenance.get(&row.id) != Some(stamp) {
                    return None;
                }
                old_current_source(state, group, row, stamp)?;
                Some((row.id, stamp.clone()))
            })
            .collect()
    }

    fn indexed_fixture(
        n: usize,
        marked: usize,
    ) -> (Snapshot, Credentials, Id, Account, GroupObservedUnread) {
        let (mut state, credentials, account, group, _) = setup();
        let epoch = state.rooms[0].member_epoch(account.id).unwrap();
        let mut sources = Vec::new();
        let mut marked_rows = BTreeMap::new();
        // Use the real verified-page normalizer on bounded synthetic pages.
        // Building the snapshot directly avoids timing repeated Store merges.
        for start in (0..n).step_by(crate::dot::MAX_PAGE) {
            let items: Vec<_> = (start..(start + crate::dot::MAX_PAGE).min(n))
                .map(|i| wire(&format!("fixture-{i}"), 100_100 + i as u64))
                .collect();
            let page = crate::dot::verified_group_unread_page_fixture(
                &account,
                None,
                &json!({"items":items,"has_more":false}),
            )
            .unwrap();
            assert_eq!(page.messages().len(), items.len());
            for source in page.messages() {
                let stamp = ProjectionProvenance::new(&account, epoch, source).unwrap();
                let mut projected = source.clone();
                projected.id = Id::new_v4();
                projected.member = Some(account.id);
                projected.final_deliverable = false;
                projected.dot_observation = None;
                if sources.len() >= n.saturating_sub(marked) {
                    marked_rows.insert(projected.id, stamp.clone());
                }
                state.rooms[0]
                    .projection_provenance
                    .insert(projected.id, stamp);
                state.rooms[0].messages.push(projected);
                sources.push(source.clone());
            }
        }
        state.conversations.insert(
            account.id,
            crate::Conversation {
                account: account.id,
                messages: sources,
            },
        );
        state.validate().unwrap();
        crate::room_projected_provenance::validate_persisted_contents(&state).unwrap();
        let mut unread = GroupObservedUnread::default();
        unread.markers.insert(
            group,
            RoomMarkers {
                roster: roster_digest(&state, &credentials, group).unwrap(),
                revision: Id::new_v4(),
                rows: marked_rows,
                limit_reached: false,
            },
        );
        (state, credentials, group, account, unread)
    }

    fn deletion(account: &Account, remote: &str, room: &str) -> serde_json::Value {
        json!({"scope":{
            "account":account.id,
            "profile":account.remote_profile,
            "room":room,
            "workspace":account.dot_account_id
        },"remote_id":remote,"deleted_at_ms":200_000})
    }

    fn assert_visible(
        markers: &RoomMarkers,
        state: &Snapshot,
        group: Id,
    ) -> BTreeMap<Id, ProjectionProvenance> {
        let actual = markers.visible(state, group);
        assert_eq!(actual, old_visible(markers, state, group));
        actual
    }

    #[test]
    fn group_marker_index_matches_singleton_for_duplicate_and_malformed_sources() {
        let (state, credentials, group, account, unread) = indexed_fixture(12, 4);
        let markers = unread.markers.get(&group).unwrap();
        let visible = assert_visible(markers, &state, group);
        assert_eq!(visible.len(), 4);
        assert_eq!(
            unread.read_pin(&state, &credentials, group).unwrap().rows,
            visible
        );
        let (&id, stamp) = visible.iter().next().unwrap();
        let one = RoomMarkers {
            roster: markers.roster,
            revision: markers.revision,
            rows: BTreeMap::from([(id, stamp.clone())]),
            limit_reached: false,
        };
        assert_eq!(assert_visible(&one, &state, group).len(), 1);

        let mut dup = state.clone();
        let c = dup.conversations.get_mut(&account.id).unwrap();
        let mut duplicate = c
            .messages
            .iter()
            .find(|m| m.id == stamp.source_id)
            .unwrap()
            .clone();
        duplicate.id = Id::new_v4();
        c.messages.push(duplicate);
        assert!(!assert_visible(markers, &dup, group).contains_key(&id));
        assert_eq!(assert_visible(markers, &dup, group).len(), 3);
        // An unrelated duplicate cannot poison other exact remote keys.
        let mut unrelated = state.clone();
        let c = unrelated.conversations.get_mut(&account.id).unwrap();
        let mut duplicate = c.messages[0].clone();
        duplicate.id = Id::new_v4();
        c.messages.push(duplicate);
        assert_eq!(assert_visible(markers, &unrelated, group), visible);

        let mut stale = state.clone();
        stale.rooms[0]
            .member_epochs
            .get_mut(&account.id)
            .unwrap()
            .id = Id::new_v4();
        assert!(assert_visible(markers, &stale, group).is_empty());
        assert!(unread.summary(&stale, &credentials, group).is_none());

        let mut malformed = state.clone();
        malformed.rooms[0]
            .messages
            .iter_mut()
            .find(|r| r.id == id)
            .unwrap()
            .text
            .push_str(" altered");
        assert_eq!(assert_visible(markers, &malformed, group).len(), 3);
        let source = malformed
            .conversations
            .get_mut(&account.id)
            .unwrap()
            .messages
            .iter_mut()
            .find(|m| m.id != stamp.source_id && visible.values().any(|p| p.source_id == m.id))
            .unwrap();
        source.dot_observation = None;
        assert_eq!(assert_visible(markers, &malformed, group).len(), 2);
        let mut deprovenanced = state.clone();
        deprovenanced.rooms[0].projection_provenance.remove(&id);
        assert_eq!(assert_visible(markers, &deprovenanced, group).len(), 3);
        let mut duplicate_room = state.clone();
        duplicate_room.rooms.push(duplicate_room.rooms[0].clone());
        assert!(assert_visible(markers, &duplicate_room, group).is_empty());

        let mut deleted = state.clone();
        let other = visible
            .values()
            .find(|p| p.source_id != stamp.source_id)
            .unwrap();
        deleted.dot_tombstones = serde_json::from_value(json!({"rows":[
            deletion(&account,&stamp.remote_id,"fixture-room"),
            deletion(&account,&other.remote_id,"different-historical-room"),
        ]}))
        .unwrap();
        let remain = assert_visible(markers, &deleted, group);
        assert_eq!(remain.len(), 3);
        assert!(!remain.contains_key(&id));
        assert!(remain.values().any(|p| p == other));
    }

    #[test]
    fn group_marker_index_valid_dense_fixture_and_exact_read_pin() {
        let (mut state, credentials, group, account, mut unread) = indexed_fixture(512, 256);
        let old_id = unread.markers[&group]
            .rows
            .values()
            .next()
            .unwrap()
            .remote_id
            .clone();
        let mut rows = (0..512)
            .map(|n| deletion(&account, &format!("unrelated-{n}"), "fixture-room"))
            .collect::<Vec<_>>();
        rows.push(deletion(&account, &old_id, "fixture-room"));
        state.dot_tombstones = serde_json::from_value(json!({"rows":rows})).unwrap();
        state.validate().unwrap();
        let markers = &unread.markers[&group];
        let visible = assert_visible(markers, &state, group);
        assert_eq!(visible.len(), 255);
        let pin = unread.read_pin(&state, &credentials, group).unwrap();
        assert_eq!(pin.rows, visible);
        assert_eq!(pin.summary().count, 255);
        assert!(unread.mark_read(&state, &credentials, &pin));
        assert!(unread.summary(&state, &credentials, group).is_none());
    }

    #[test]
    fn group_marker_index_isolates_identical_remote_ids_across_members_and_routes() {
        let (mut state, mut credentials, group, first, mut unread) = indexed_fixture(12, 4);
        // Verified normalization owns source order; use an actually marked
        // first-member remote key rather than guessing the last wire ID.
        let shared_remote = unread.markers[&group]
            .rows
            .values()
            .next()
            .unwrap()
            .remote_id
            .clone();
        let mut second = Account::new(
            "synthetic second",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        second.remote_profile = Some("second-profile".into());
        second.remote_room = Some("second-room".into());
        state.add_account(second.clone()).unwrap();
        credentials
            .set(second.id, "synthetic-second-only".into())
            .unwrap();
        state.add_owned_member(group, second.id).unwrap();
        state.rooms[0]
            .member_epochs
            .get_mut(&second.id)
            .unwrap()
            .joined_at_ms = 100_000;
        let epoch = state.rooms[0].member_epoch(second.id).unwrap();
        let mut items = vec![wire(&shared_remote, 100_200)];
        items.extend((1..4).map(|n| wire(&format!("second-only-{n}"), 100_200 + n)));
        for item in &mut items {
            item["room_id"] = json!("second-room");
            item["content"]["text"] = json!("second member fixture");
        }
        let page = crate::dot::verified_group_unread_page_fixture(
            &second,
            None,
            &json!({"items":items,"has_more":false}),
        )
        .unwrap();
        let markers = unread.markers.get_mut(&group).unwrap();
        for source in page.messages() {
            let stamp = ProjectionProvenance::new(&second, epoch, source).unwrap();
            let mut projected = source.clone();
            projected.id = Id::new_v4();
            projected.member = Some(second.id);
            projected.final_deliverable = false;
            projected.dot_observation = None;
            // First member has four markers; second has just one.
            if stamp.remote_id == shared_remote {
                markers.rows.insert(projected.id, stamp.clone());
            }
            state.rooms[0]
                .projection_provenance
                .insert(projected.id, stamp);
            state.rooms[0].messages.push(projected);
        }
        state.conversations.insert(
            second.id,
            crate::Conversation {
                account: second.id,
                messages: page.messages().to_vec(),
            },
        );
        state.validate().unwrap();
        crate::room_projected_provenance::validate_persisted_contents(&state).unwrap();
        markers.roster = roster_digest(&state, &credentials, group).unwrap();
        let visible = assert_visible(markers, &state, group);
        assert_eq!(visible.len(), 5);
        let shared = |member| {
            let (&id, stamp) = visible
                .iter()
                .find(|(_, stamp)| stamp.member == member && stamp.remote_id == shared_remote)
                .unwrap();
            (id, stamp.clone())
        };
        let (first_id, first_stamp) = shared(first.id);
        let (second_id, second_stamp) = shared(second.id);
        assert_ne!(first_stamp.source_id, second_stamp.source_id);
        // Both singleton and mixed marker maps must resolve exact member keys.
        let subset = |rows| RoomMarkers {
            roster: markers.roster,
            revision: markers.revision,
            rows,
            limit_reached: false,
        };
        let one = subset(BTreeMap::from([(second_id, second_stamp.clone())]));
        let two = subset(BTreeMap::from([
            (first_id, first_stamp.clone()),
            (second_id, second_stamp.clone()),
        ]));
        assert_eq!(assert_visible(&one, &state, group).len(), 1);
        assert_eq!(assert_visible(&two, &state, group).len(), 2);

        let mut deleted = state.clone();
        deleted.dot_tombstones = serde_json::from_value(json!({"rows":[
            deletion(&first, &shared_remote, "fixture-room"),
            deletion(&second, &shared_remote, "other-historical-room")
        ]}))
        .unwrap();
        deleted.validate().unwrap();
        let remaining = assert_visible(markers, &deleted, group);
        assert_eq!(remaining.len(), 4);
        assert!(!remaining.contains_key(&first_id));
        assert!(remaining.contains_key(&second_id));
        assert_eq!(assert_visible(&two, &deleted, group), one.rows);

        let mut duplicated = state.clone();
        let canonical = &mut duplicated
            .conversations
            .get_mut(&second.id)
            .unwrap()
            .messages;
        let mut duplicate = canonical
            .iter()
            .find(|m| m.id == second_stamp.source_id)
            .unwrap()
            .clone();
        duplicate.id = Id::new_v4();
        canonical.push(duplicate);
        let remaining = assert_visible(markers, &duplicated, group);
        assert_eq!(remaining.len(), 4);
        assert!(remaining.contains_key(&first_id));
        assert!(!remaining.contains_key(&second_id));

        let mut stale = state.clone();
        stale.rooms[0].member_epochs.get_mut(&second.id).unwrap().id = Id::new_v4();
        let remaining = assert_visible(markers, &stale, group);
        assert_eq!(remaining.len(), 4);
        assert!(remaining.contains_key(&first_id));
        assert!(!remaining.contains_key(&second_id));
        assert!(unread.summary(&stale, &credentials, group).is_none());
    }

    #[test]
    fn baseline_new_exact_rows_only_and_no_stale_mark_read() {
        let (mut s, c, a, g, watch) = setup();
        let mut m = GroupObservedUnread::default();
        m.set_watch(Some((g, watch)));
        let run = |started, completed, rows| Run {
            room: g,
            watch,
            started,
            completed,
            rows,
            normal: true,
            inactive: true,
            force_gap: false,
            credentials: &c,
            account: &a,
        };
        poll(
            &mut s,
            &mut m,
            run(100_010, 100_020, vec![wire("initial", 100_015)]),
        );
        assert!(m.summary(&s, &c, g).is_none());
        assert_eq!(s.rooms[0].messages.len(), 1);
        poll(
            &mut s,
            &mut m,
            run(
                100_030,
                100_040,
                vec![
                    wire("new", 100_035),
                    wire("old", 100_019),
                    wire("initial", 100_015),
                ],
            ),
        );
        let old = m.read_pin(&s, &c, g).unwrap();
        assert_eq!(old.summary().count, 1);
        poll(
            &mut s,
            &mut m,
            run(100_050, 100_060, vec![wire("later", 100_055)]),
        );
        assert!(!m.mark_read(&s, &c, &old));
        let current = m.read_pin(&s, &c, g).unwrap();
        assert_eq!(current.summary().count, 2);
        assert!(m.mark_read(&s, &c, &current));
        assert!(m.summary(&s, &c, g).is_none());
    }
    #[test]
    fn gaps_overlap_restart_and_active_polls_reset_or_do_not_count() {
        let (mut s, c, a, g, watch) = setup();
        let mut m = GroupObservedUnread::default();
        m.set_watch(Some((g, watch)));
        let run = |started, completed, rows| Run {
            room: g,
            watch,
            started,
            completed,
            rows,
            normal: true,
            inactive: true,
            force_gap: false,
            credentials: &c,
            account: &a,
        };
        poll(&mut s, &mut m, run(100_010, 100_020, vec![]));
        poll(
            &mut s,
            &mut m,
            Run {
                force_gap: true,
                ..run(100_030, 100_040, vec![wire("gap", 100_035)])
            },
        );
        poll(
            &mut s,
            &mut m,
            run(100_050, 100_060, vec![wire("first-after-gap", 100_055)]),
        );
        poll(
            &mut s,
            &mut m,
            Run {
                normal: false,
                ..run(100_070, 100_080, vec![wire("overlap", 100_075)])
            },
        );
        poll(
            &mut s,
            &mut m,
            run(100_090, 100_100, vec![wire("baseline-again", 100_095)]),
        );
        poll(
            &mut s,
            &mut m,
            Run {
                inactive: false,
                ..run(100_110, 100_120, vec![wire("visible", 100_115)])
            },
        );
        assert!(m.summary(&s, &c, g).is_none());
        let other = Id::new_v4();
        m.set_watch(Some((g, other)));
        poll(
            &mut s,
            &mut m,
            Run {
                watch: other,
                ..run(100_130, 100_140, vec![wire("new-watch-first", 100_135)])
            },
        );
        assert!(m.summary(&s, &c, g).is_none());
        poll(
            &mut s,
            &mut m,
            Run {
                watch: other,
                ..run(100_150, 100_160, vec![wire("new-watch-next", 100_155)])
            },
        );
        assert_eq!(m.summary(&s, &c, g).unwrap().count, 1);
        m.set_watch(None);
        assert_eq!(m.summary(&s, &c, g).unwrap().count, 1);
    }
    #[test]
    fn anchor_change_clock_reversal_and_credential_rotation_reset_baseline() {
        let (mut s, mut c, a, g, watch) = setup();
        let mut m = GroupObservedUnread::default();
        m.set_watch(Some((g, watch)));
        fn sample<'a>(
            c: &'a Credentials,
            a: &'a Account,
            g: Id,
            watch: Id,
            started: u64,
            completed: u64,
            row: serde_json::Value,
        ) -> Run<'a> {
            Run {
                room: g,
                watch,
                started,
                completed,
                rows: vec![row],
                normal: true,
                inactive: true,
                force_gap: false,
                credentials: c,
                account: a,
            }
        }
        poll(
            &mut s,
            &mut m,
            sample(
                &c,
                &a,
                g,
                watch,
                100_010,
                100_020,
                wire("baseline", 100_015),
            ),
        );
        let mut ack = Message::new(
            Role::User,
            "synthetic acknowledged user".into(),
            Some(a.id),
            Delivery::Accepted,
        )
        .unwrap();
        ack.created_at_ms = 100_025;
        ack.remote_id = Some("new-anchor".into());
        let turn = ack.id;
        s.append(a.id, ack).unwrap();
        let epoch = s.rooms[0].member_epoch(a.id).unwrap().id;
        s.rooms[0].member_deliveries.insert(
            a.id,
            crate::MemberDelivery {
                epoch,
                turn,
                remote_id: "new-anchor".into(),
            },
        );
        poll(
            &mut s,
            &mut m,
            sample(
                &c,
                &a,
                g,
                watch,
                100_030,
                100_040,
                wire("first-new-anchor", 100_035),
            ),
        );
        assert!(m.summary(&s, &c, g).is_none());
        poll(
            &mut s,
            &mut m,
            sample(
                &c,
                &a,
                g,
                watch,
                100_035,
                100_038,
                wire("clock-reversed", 100_037),
            ),
        );
        poll(
            &mut s,
            &mut m,
            sample(
                &c,
                &a,
                g,
                watch,
                100_050,
                100_060,
                wire("first-after-clock", 100_055),
            ),
        );
        assert!(m.summary(&s, &c, g).is_none());
        poll(
            &mut s,
            &mut m,
            sample(
                &c,
                &a,
                g,
                watch,
                100_070,
                100_080,
                wire("second-after-clock", 100_075),
            ),
        );
        assert_eq!(m.summary(&s, &c, g).unwrap().count, 1);
        c.set(a.id, "rotated-fixture".into()).unwrap();
        m.reconcile(&s, &c);
        assert!(m.summary(&s, &c, g).is_none());
        poll(
            &mut s,
            &mut m,
            sample(
                &c,
                &a,
                g,
                watch,
                100_090,
                100_100,
                wire("first-after-rekey", 100_095),
            ),
        );
        assert!(m.summary(&s, &c, g).is_none());
    }
    #[test]
    fn global_group_notice_requires_current_enable_boundary_and_complete_scan() {
        let (mut s, c, a, g, watch) = setup();
        let mut m = GroupObservedUnread::default();
        m.set_watch(Some((g, watch)));
        assert!(GroupNoticePreference::from_committed(&s, 100_005).is_none());
        s.local_settings.dot_group_notifications = true;
        let preference = GroupNoticePreference::from_committed(&s, 100_025).unwrap();
        let first = preference.capture(&s, &c, (g, watch)).unwrap();
        let bell = GroupNoticePin::capture(&s, &c, (g, watch), 100_005).unwrap();
        let run = |started, completed, rows| Run {
            room: g,
            watch,
            started,
            completed,
            rows,
            normal: true,
            inactive: true,
            force_gap: false,
            credentials: &c,
            account: &a,
        };
        let none = GroupNoticeEvidence::default();
        let both = GroupNoticeEvidence {
            one_shot: true,
            global: true,
        };
        let bell_only = GroupNoticeEvidence {
            one_shot: true,
            global: false,
        };
        let global_only = GroupNoticeEvidence {
            one_shot: false,
            global: true,
        };
        assert_eq!(
            poll_both(
                &mut s,
                &mut m,
                run(100_010, 100_020, vec![wire("baseline", 100_015)]),
                Some(&bell),
                Some((&first, &preference)),
                |_| {}
            ),
            none
        );
        assert_eq!(
            poll_both(
                &mut s,
                &mut m,
                run(100_021, 100_040, vec![wire("pre-enable-scan", 100_030)]),
                Some(&bell),
                Some((&first, &preference)),
                |_| {}
            ),
            bell_only
        );
        assert_eq!(
            poll_both(
                &mut s,
                &mut m,
                Run {
                    inactive: false,
                    ..run(100_050, 100_060, vec![wire("focused", 100_055)])
                },
                Some(&bell),
                Some((&first, &preference)),
                |_| {}
            ),
            bell_only
        );
        assert_eq!(
            poll_both(
                &mut s,
                &mut m,
                run(100_070, 100_080, vec![wire("fresh", 100_075)]),
                Some(&bell),
                Some((&first, &preference)),
                |_| {}
            ),
            both
        );
        assert_eq!(
            poll_both(
                &mut s,
                &mut m,
                run(100_090, 100_100, vec![wire("fresh", 100_075)]),
                Some(&bell),
                Some((&first, &preference)),
                |_| {}
            ),
            none
        );
        // Explicit preference rotation on toggle, even if enabled again. The
        // older captured generation must not observe a message after enable.
        s.local_settings.dot_group_notifications = false;
        assert!(preference.capture(&s, &c, (g, watch)).is_err());
        assert_eq!(
            poll_both(
                &mut s,
                &mut m,
                run(100_110, 100_120, vec![wire("disabled", 100_115)]),
                None,
                Some((&first, &preference)),
                |_| {}
            ),
            none
        );
        s.local_settings.dot_group_notifications = true;
        let next = GroupNoticePreference::from_committed(&s, 100_125).unwrap();
        let current = next.capture(&s, &c, (g, watch)).unwrap();
        assert_eq!(
            poll_both(
                &mut s,
                &mut m,
                run(100_130, 100_140, vec![wire("aba", 100_135)]),
                None,
                Some((&first, &next)),
                |_| {}
            ),
            none
        );
        assert_eq!(
            poll_both(
                &mut s,
                &mut m,
                run(100_150, 100_160, vec![wire("current", 100_155)]),
                None,
                Some((&current, &next)),
                |_| {}
            ),
            global_only
        );
        // Partial/gap breaks baseline; the next complete scan is baseline only.
        assert_eq!(
            poll_both(
                &mut s,
                &mut m,
                Run {
                    force_gap: true,
                    ..run(100_170, 100_180, vec![wire("gap", 100_175)])
                },
                None,
                Some((&current, &next)),
                |_| {}
            ),
            none
        );
        assert_eq!(
            poll_both(
                &mut s,
                &mut m,
                run(100_190, 100_200, vec![wire("new-baseline", 100_195)]),
                None,
                Some((&current, &next)),
                |_| {}
            ),
            none
        );
        assert_eq!(
            poll_both(
                &mut s,
                &mut m,
                run(100_210, 100_220, vec![wire("clean", 100_215)]),
                None,
                Some((&current, &next)),
                |_| {}
            ),
            global_only
        );
        assert_eq!(
            poll_both(
                &mut s,
                &mut m,
                run(100_230, 100_240, vec![wire("duplicate-report", 100_235)]),
                None,
                Some((&current, &next)),
                |report| report.duplicate_ids = 1
            ),
            none
        );
    }

    #[test]
    fn group_notice_requires_post_arm_scan_and_fresh_message_independent_of_focus() {
        let (mut s, c, a, g, watch) = setup();
        let mut m = GroupObservedUnread::default();
        m.set_watch(Some((g, watch)));
        let run = |started, completed, rows| Run {
            room: g,
            watch,
            started,
            completed,
            rows,
            normal: true,
            inactive: true,
            force_gap: false,
            credentials: &c,
            account: &a,
        };
        let pin = GroupNoticePin::capture(&s, &c, (g, watch), 100_025).unwrap();
        assert!(pin.current(&s, &c, Some((g, watch))));
        assert!(!poll_notice(
            &mut s,
            &mut m,
            run(100_010, 100_020, vec![wire("baseline", 100_015)]),
            Some(&pin)
        ));
        // A real fresh public row from a scan started before the arm remains
        // eligible for the original unread marker, never for the notice.
        assert!(!poll_notice(
            &mut s,
            &mut m,
            run(100_021, 100_022, vec![]),
            Some(&pin)
        ));
        assert!(!poll_notice(
            &mut s,
            &mut m,
            run(100_023, 100_040, vec![wire("pre-arm-scan", 100_030)]),
            Some(&pin)
        ));
        assert_eq!(m.summary(&s, &c, g).unwrap().count, 1);
        assert!(!poll_notice(
            &mut s,
            &mut m,
            run(100_050, 100_060, vec![wire("pre-arm-scan", 100_030)]),
            Some(&pin)
        ));
        assert!(poll_notice(
            &mut s,
            &mut m,
            Run {
                inactive: false,
                ..run(100_070, 100_080, vec![wire("fresh-focused", 100_075)])
            },
            Some(&pin)
        ));
        assert_eq!(m.summary(&s, &c, g).unwrap().count, 1);
        // Timestamp exactly equal to a later arm is excluded even when
        // strictly newer than the pre-existing normal scan baseline.
        let later = GroupNoticePin::capture(&s, &c, (g, watch), 100_090).unwrap();
        assert!(!poll_notice(
            &mut s,
            &mut m,
            run(100_090, 100_100, vec![wire("equal-arm", 100_090)]),
            Some(&later)
        ));
        assert_eq!(m.summary(&s, &c, g).unwrap().count, 2);
        assert!(poll_notice(
            &mut s,
            &mut m,
            run(100_110, 100_120, vec![wire("fresh-inactive", 100_115)]),
            Some(&later)
        ));
        assert_eq!(m.summary(&s, &c, g).unwrap().count, 3);
    }

    #[test]
    fn group_notice_first_or_gap_baseline_unknown_private_legacy_and_tombstone_are_not_fresh() {
        let (mut s, c, a, g, watch) = setup();
        let mut private = Message::new(
            Role::Assistant,
            "retained private".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        private.remote_id = Some("private-known".into());
        private.created_at_ms = 99_999;
        s.append(a.id, private).unwrap();
        let mut legacy = Message::new(
            Role::Assistant,
            "legacy public".into(),
            Some(a.id),
            Delivery::Accepted,
        )
        .unwrap();
        legacy.remote_id = Some("legacy-known".into());
        legacy.created_at_ms = 99_999;
        s.rooms[0].messages.push(legacy);
        s.validate().unwrap();
        let mut m = GroupObservedUnread::default();
        m.set_watch(Some((g, watch)));
        let pin = GroupNoticePin::capture(&s, &c, (g, watch), 100_005).unwrap();
        let run = |started, completed, rows| Run {
            room: g,
            watch,
            started,
            completed,
            rows,
            normal: true,
            inactive: true,
            force_gap: false,
            credentials: &c,
            account: &a,
        };
        assert!(!poll_notice(
            &mut s,
            &mut m,
            run(100_010, 100_020, vec![wire("first-baseline", 100_015)]),
            Some(&pin)
        ));
        assert!(!poll_notice(
            &mut s,
            &mut m,
            Run {
                force_gap: true,
                ..run(100_030, 100_040, vec![wire("gap", 100_035)])
            },
            Some(&pin)
        ));
        assert!(!poll_notice(
            &mut s,
            &mut m,
            run(100_050, 100_060, vec![wire("first-after-gap", 100_055)]),
            Some(&pin)
        ));
        let mut unknown = wire("pending", 100_075);
        unknown.as_object_mut().unwrap().remove("created_at");
        assert!(!poll_notice(
            &mut s,
            &mut m,
            run(100_070, 100_080, vec![unknown]),
            Some(&pin)
        ));
        assert!(!poll_notice(
            &mut s,
            &mut m,
            run(
                100_090,
                100_100,
                vec![
                    wire("pending", 100_095),
                    wire("private-known", 100_095),
                    wire("legacy-known", 100_095)
                ]
            ),
            Some(&pin)
        ));
        assert!(m.summary(&s, &c, g).is_none());
        assert!(poll_notice(
            &mut s,
            &mut m,
            run(100_110, 100_120, vec![wire("genuine", 100_115)]),
            Some(&pin)
        ));
        assert!(!poll_notice(
            &mut s,
            &mut m,
            run(
                100_130,
                100_140,
                vec![
                    json!({"id":"genuine","room_id":"fixture-room","deleted_at":"1970-01-01T00:01:40.130Z"})
                ]
            ),
            Some(&pin)
        ));
        assert!(m.summary(&s, &c, g).is_none());
        assert!(!poll_notice(
            &mut s,
            &mut m,
            run(100_150, 100_160, vec![wire("genuine", 100_155)]),
            Some(&pin)
        ));
        assert!(m.summary(&s, &c, g).is_none());
        // A fresh row older than 60s since completed poll is not evidence.
        assert!(!poll_notice(
            &mut s,
            &mut m,
            run(100_170, 170_200, vec![wire("too-old", 100_175)]),
            Some(&pin)
        ));
        assert!(m.summary(&s, &c, g).is_none());
        // A synthetic duplicate-report count attached to real verified fixture
        // rows cannot qualify; the next complete scan is baseline only.
        assert!(!poll_notice_report(
            &mut s,
            &mut m,
            run(170_210, 170_220, vec![wire("duplicate-report", 170_215)]),
            Some(&pin),
            |report| report.duplicate_ids = 1
        ));
        assert!(!poll_notice(
            &mut s,
            &mut m,
            run(
                170_230,
                170_240,
                vec![wire("after-duplicate-baseline", 170_235)]
            ),
            Some(&pin)
        ));
        assert!(m.summary(&s, &c, g).is_none());
        assert!(poll_notice(
            &mut s,
            &mut m,
            run(
                170_250,
                170_260,
                vec![wire("after-duplicate-fresh", 170_255)]
            ),
            Some(&pin)
        ));
    }

    #[test]
    fn group_notice_pin_exact_scope_and_unread_cap_independent() {
        let (mut s, mut c, g, a, mut m) = indexed_fixture(512, 256);
        let watch = Id::new_v4();
        m.set_watch(Some((g, watch)));
        let pin = GroupNoticePin::capture(&s, &c, (g, watch), 101_015).unwrap();
        assert_eq!(pin.room(), g);
        assert!(!pin.current(&s, &c, None));
        assert!(!pin.current(&s, &c, Some((g, Id::new_v4()))));
        let mut lifecycle = s.clone();
        lifecycle.account_lifecycle = serde_json::from_value(
            json!([{"account":a.id,"revision":Id::new_v4(),"state":"active"}]),
        )
        .unwrap();
        lifecycle.validate().unwrap();
        assert!(!pin.current(&lifecycle, &c, Some((g, watch))));
        let mut epoch = s.clone();
        epoch.rooms[0].member_epochs.get_mut(&a.id).unwrap().id = Id::new_v4();
        assert!(!pin.current(&epoch, &c, Some((g, watch))));
        let run = |started, completed, rows| Run {
            room: g,
            watch,
            started,
            completed,
            rows,
            normal: true,
            inactive: true,
            force_gap: false,
            credentials: &c,
            account: &a,
        };
        assert!(!poll_notice(
            &mut s,
            &mut m,
            run(101_000, 101_010, vec![]),
            Some(&pin)
        ));
        assert!(poll_notice(
            &mut s,
            &mut m,
            run(101_020, 101_030, vec![wire("cap-fresh", 101_025)]),
            Some(&pin)
        ));
        let summary = m.summary(&s, &c, g).unwrap();
        assert_eq!(summary.count, 256);
        assert!(summary.limit_reached);
        c.set(a.id, "replacement-synthetic".into()).unwrap();
        assert!(!pin.current(&s, &c, Some((g, watch))));
        let run = |started, completed, rows| Run {
            room: g,
            watch,
            started,
            completed,
            rows,
            normal: true,
            inactive: false,
            force_gap: false,
            credentials: &c,
            account: &a,
        };
        assert!(!poll_notice(
            &mut s,
            &mut m,
            run(101_040, 101_050, vec![]),
            Some(&pin)
        ));
        assert!(!poll_notice(
            &mut s,
            &mut m,
            run(101_060, 101_070, vec![wire("rekey-fresh", 101_065)]),
            Some(&pin)
        ));
        let new = GroupNoticePin::capture(&s, &c, (g, watch), 101_075).unwrap();
        assert!(poll_notice(
            &mut s,
            &mut m,
            run(101_080, 101_090, vec![wire("new-scope-fresh", 101_085)]),
            Some(&new)
        ));
    }

    #[test]
    fn legacy_frozen_group_remote_id_is_not_new_unread() {
        let (mut s, c, a, g, watch) = setup();
        // A valid migrated historical group row, with no canonical source
        // record or exact projection stamp remaining in the current route.
        let mut legacy = Message::new(
            Role::Assistant,
            "legacy public observation".into(),
            Some(a.id),
            Delivery::Accepted,
        )
        .unwrap();
        legacy.remote_id = Some("legacy-known".into());
        legacy.created_at_ms = 99_999;
        let legacy_id = legacy.id;
        s.rooms[0].messages.push(legacy);
        s.validate().unwrap();
        let mut m = GroupObservedUnread::default();
        m.set_watch(Some((g, watch)));
        let run = |started, completed, rows| Run {
            room: g,
            watch,
            started,
            completed,
            rows,
            normal: true,
            inactive: true,
            force_gap: false,
            credentials: &c,
            account: &a,
        };
        poll(&mut s, &mut m, run(100_010, 100_020, vec![]));
        poll(
            &mut s,
            &mut m,
            run(
                100_030,
                100_040,
                vec![wire("legacy-known", 100_035), wire("fresh", 100_035)],
            ),
        );
        let group = &s.rooms[0];
        assert!(group.messages.iter().any(|row| row.id == legacy_id));
        assert_eq!(group.projection_provenance.len(), 2);
        let pin = m.read_pin(&s, &c, g).unwrap();
        assert_eq!(pin.summary().count, 1);
        assert_eq!(pin.rows.values().next().unwrap().remote_id, "fresh");
    }
    #[test]
    fn pending_known_private_tombstone_and_rejoin_never_count() {
        let (mut s, c, a, g, watch) = setup();
        let mut private = Message::new(
            Role::Assistant,
            "private prior local history".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        private.remote_id = Some("private-known".into());
        private.created_at_ms = 99_999;
        s.append(a.id, private).unwrap();
        let mut m = GroupObservedUnread::default();
        m.set_watch(Some((g, watch)));
        let run = |started, completed, rows| Run {
            room: g,
            watch,
            started,
            completed,
            rows,
            normal: true,
            inactive: true,
            force_gap: false,
            credentials: &c,
            account: &a,
        };
        let mut unknown = wire("pending", 100_015);
        unknown.as_object_mut().unwrap().remove("created_at");
        poll(&mut s, &mut m, run(100_010, 100_020, vec![unknown]));
        poll(
            &mut s,
            &mut m,
            run(
                100_030,
                100_040,
                vec![
                    wire("pending", 100_035),
                    wire("fresh", 100_035),
                    wire("private-known", 100_036),
                ],
            ),
        );
        assert_eq!(m.summary(&s, &c, g).unwrap().count, 1);
        let old = m.read_pin(&s, &c, g).unwrap();
        poll(
            &mut s,
            &mut m,
            run(
                100_050,
                100_060,
                vec![
                    json!({"id":"fresh","room_id":"fixture-room","deleted_at":"1970-01-01T00:01:40.050Z"}),
                ],
            ),
        );
        assert!(m.summary(&s, &c, g).is_none());
        assert!(!m.mark_read(&s, &c, &old));
        poll(
            &mut s,
            &mut m,
            run(100_070, 100_080, vec![wire("before-leave", 100_075)]),
        );
        assert_eq!(m.summary(&s, &c, g).unwrap().count, 1);
        s.remove_owned_member(g, a.id).unwrap();
        m.reconcile(&s, &c);
        s.add_owned_member(g, a.id).unwrap();
        m.reconcile(&s, &c);
        assert!(m.summary(&s, &c, g).is_none());
    }
}
