//! Bounded, forward-only Dot history continuation. BotArk's MIT transport uses
//! a fixed room GET plus after; legacy has_more alone never proves a token.
//! Protocol evidence: beeper/chatgpt-dots pkg/chatgpt/client.go confirms
//! next_cursor/prev_cursor and after/before query names. Only explicit returned
//! next_cursor is followed in this forward scan; no guessed
//! message ID, timestamp, previous cursor or URL. No live provider validation.
use crate::{
    Account, Credentials, Delivery, Error, Id, MemberEpoch, Provider, Result, Role, Snapshot,
    active_route::RouteUse,
    dot::{HistoryPage, MAX_PAGE, Merge, valid_id},
    room_pending_observation::PendingMerge,
    room_watch_cursor::RoomWatchCursor,
};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};
use zeroize::Zeroizing;
pub const MAX_FORWARD_PAGES: usize = 4;
const MAX_CURSOR_BYTES: usize = 2048;

/// Ephemeral exact credential and random generation from one Credentials
/// snapshot. No secret or generation is serialized or printed.
pub struct HistoryCredential {
    account: Account,
    generation: Id,
    lifecycle_revision: Option<Id>,
    secret: Zeroizing<String>,
}
impl HistoryCredential {
    pub fn capture(
        state: &Snapshot,
        credentials: &Credentials,
        account: Id,
        purpose: RouteUse,
    ) -> Result<Self> {
        let active = state.active_account(account, purpose)?;
        let generation = credentials
            .generation(account)
            .ok_or(Error::MissingCredential)?;
        let secret = credentials.get(account).ok_or(Error::MissingCredential)?;
        Ok(Self {
            account: active.account().clone(),
            generation,
            lifecycle_revision: state.account_lifecycle_revision(account)?,
            secret,
        })
    }
    pub(crate) fn lifecycle_revision(&self) -> Option<Id> {
        self.lifecycle_revision
    }
    pub(crate) fn for_account(&self, a: &Account) -> Result<(&str, Id)> {
        if a != &self.account || self.generation.is_nil() {
            return Err(Error::Conflict);
        }
        Ok((self.secret.as_str(), self.generation))
    }
}
/// Validate the exact local live direct message used as the existing after
/// boundary. An ID string by itself, an Unknown row or a tombstone is not a
/// usable observed anchor. Unlike older chronological reads, date is not
/// required: this query is anchored solely by the provider message ID.
fn direct_after_route(state: &Snapshot, account: Id) -> Result<()> {
    let a = state.active_account(account, RouteUse::Direct)?.account();
    if a.provider != Provider::Dot || a.remote_profile.is_none() || a.remote_room.is_none() {
        return Err(Error::Conflict);
    }
    Ok(())
}
fn live_after_row(state: &Snapshot, account: Id, row: &crate::Message) -> bool {
    matches!(row.role, Role::User | Role::Assistant)
        && row.delivery == Delivery::Accepted
        && row.remote_id.as_deref().is_some_and(|remote| {
            valid_id(remote) && state.dot_message_deleted_at(account, remote).is_none()
        })
}
pub fn check_direct_after_anchor(state: &Snapshot, account: Id, remote: &str) -> Result<()> {
    direct_after_route(state, account)?;
    if !valid_id(remote) {
        return Err(Error::Conflict);
    }
    let mut rows = state
        .messages(account)
        .iter()
        .filter(|row| row.remote_id.as_deref() == Some(remote));
    let row = rows.next().ok_or(Error::NotFound)?;
    if rows.next().is_some() || !live_after_row(state, account, row) {
        return Err(Error::Conflict);
    }
    Ok(())
}
/// Last live accepted ID in the existing local order. No guessed timestamp or
/// provider cursor. Omitted when no unique valid row is available.
pub fn latest_direct_after_anchor(state: &Snapshot, account: Id) -> Option<String> {
    direct_after_route(state, account).ok()?;
    let mut counts = BTreeMap::new();
    for row in state.messages(account) {
        if let Some(remote) = row.remote_id.as_deref() {
            *counts.entry(remote).or_insert(0usize) += 1;
        }
    }
    state
        .messages(account)
        .iter()
        .rev()
        .find(|row| {
            live_after_row(state, account, row)
                && row
                    .remote_id
                    .as_deref()
                    .is_some_and(|remote| counts.get(remote) == Some(&1))
        })
        .and_then(|row| row.remote_id.clone())
}

/// Exact owner/member roster, epoch, accepted legacy anchor and credential
/// generation captured before a group read chain. Unlike a provider cursor,
/// this is a local ownership proof, not a request or causal-response ID.
pub struct GroupHistoryScope {
    account: Account,
    owner: Id,
    members: Vec<(Account, MemberEpoch)>,
    generation: Id,
    lifecycle_revision: Option<Id>,
    boundary: RoomWatchCursor,
}
fn group_members(state: &Snapshot, owner: Id) -> Result<Vec<(Account, MemberEpoch)>> {
    let mut rooms = state.rooms.iter().filter(|r| r.id == owner);
    let r = rooms.next().ok_or(Error::NotFound)?;
    if rooms.next().is_some() || r.members.is_empty() {
        return Err(Error::Conflict);
    }
    r.members
        .iter()
        .map(|id| {
            let account = state
                .active_account(*id, RouteUse::Group(owner))?
                .account()
                .clone();
            Ok((account, r.member_epoch(*id)?))
        })
        .collect()
}
impl GroupHistoryScope {
    /// Prefer only the current exact accepted user-delivery anchor. Explicit
    /// overlap reads or a missing/deleted anchor start unanchored; unknown
    /// timestamps then remain private/pending under the existing ledger.
    pub fn capture(
        state: &Snapshot,
        credentials: &Credentials,
        owner: Id,
        member: Id,
        prefer_anchor: bool,
    ) -> Result<(Self, HistoryCredential)> {
        let account = state
            .active_account(member, RouteUse::Group(owner))?
            .account()
            .clone();
        let members = group_members(state, owner)?;
        let credential =
            HistoryCredential::capture(state, credentials, member, RouteUse::Group(owner))?;
        let (_, generation) = credential.for_account(&account)?;
        let r = state
            .rooms
            .iter()
            .find(|r| r.id == owner)
            .ok_or(Error::NotFound)?;
        let epoch = r.member_epoch(member)?;
        let anchor = prefer_anchor
            .then(|| r.member_deliveries.get(&member))
            .flatten()
            .filter(|d| {
                d.epoch == epoch.id && state.dot_message_deleted_at(member, &d.remote_id).is_none()
            })
            .and_then(|d| {
                let mut rows = state
                    .messages(member)
                    .iter()
                    .filter(|m| m.remote_id.as_deref() == Some(d.remote_id.as_str()));
                let m = rows.next()?;
                (rows.next().is_none()
                    && m.id == d.turn
                    && m.role == Role::User
                    && m.member == Some(member)
                    && m.delivery == Delivery::Accepted)
                    .then_some(d.remote_id.as_str())
            });
        let boundary = RoomWatchCursor::capture(state, member, owner, anchor)?;
        Ok((
            Self {
                account,
                owner,
                members,
                generation,
                lifecycle_revision: credential.lifecycle_revision(),
                boundary,
            },
            credential,
        ))
    }
    pub fn account(&self) -> &Account {
        &self.account
    }
    pub fn after(&self) -> Option<&str> {
        self.boundary.after()
    }
    fn validate(&self, state: &Snapshot, credentials: &Credentials) -> Result<()> {
        state.active_account_for(&self.account, RouteUse::Group(self.owner))?;
        if credentials.generation(self.account.id) != Some(self.generation)
            || state.account_lifecycle_revision(self.account.id)? != self.lifecycle_revision
            || group_members(state, self.owner)? != self.members
            || self
                .after()
                .is_some_and(|a| state.dot_message_deleted_at(self.account.id, a).is_some())
        {
            return Err(Error::Conflict);
        }
        self.boundary.validate(state)
    }
}
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct GroupCatchUpMerge {
    pub pending: PendingMerge,
    /// Distinct timestamp-less assistant observations on unanchored pages,
    /// not necessarily pending and never counted as causal group replies.
    pub unknown_unanchored: usize,
}

#[derive(Clone, Default)]
pub(crate) struct PageCursors {
    next: Option<String>,
    previous: Option<String>,
    reported_more: Option<bool>,
    full_page: bool,
    request: Option<CursorStamp>,
}
impl fmt::Debug for PageCursors {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PageCursors")
            .field("next_present", &self.next.is_some())
            .field("previous_present", &self.previous.is_some())
            .field("reported_more", &self.reported_more)
            .field("continuation", &self.request.is_some())
            .finish()
    }
}
fn cursor(v: &Value, name: &str) -> Result<Option<String>> {
    match v.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s.is_empty() => Ok(None),
        Some(Value::String(s))
            if s.len() <= MAX_CURSOR_BYTES && !s.chars().any(char::is_control) =>
        {
            Ok(Some(s.clone()))
        }
        _ => Err(Error::Protocol),
    }
}
impl PageCursors {
    pub(crate) fn parse(v: &Value, full_page: bool) -> Result<Self> {
        let reported_more = match v.get("has_more") {
            None => None,
            Some(v) => Some(v.as_bool().ok_or(Error::Protocol)?),
        };
        Ok(Self {
            next: cursor(v, "next_cursor")?,
            previous: cursor(v, "prev_cursor")?,
            reported_more,
            full_page,
            request: None,
        })
    }
    /// Explicit false terminates even if a server returns a cursor for future
    /// reads; absent has_more + explicit next_cursor is a continuation. A
    /// full page with no marker is uncertain, not proof of end; report a gap.
    pub(crate) fn has_more(&self) -> bool {
        self.reported_more
            .unwrap_or(self.next.is_some() || self.full_page)
    }
    pub(crate) fn has_next(&self) -> bool {
        self.next.is_some()
    }
    pub(crate) fn has_previous(&self) -> bool {
        self.previous.is_some()
    }
    /// Raw previous cursor is crate-private; only the explicit older
    /// history session may mint a typed continuation from it.
    pub(crate) fn previous(&self) -> Option<&str> {
        self.previous.as_deref()
    }
    pub(crate) fn attach_request(&mut self, token: &ForwardToken) {
        self.request = Some(token.stamp());
    }
}
#[derive(Clone, PartialEq, Eq)]
struct CursorStamp {
    account: Id,
    generation: Id,
    token_sha: [u8; 32],
}
/// Only a parsed response can mint a continuation; cannot be constructed or
/// reused by callers, persisted, or inserted into a path.
pub(crate) struct ForwardToken {
    account: Account,
    generation: Id,
    opaque: String,
}
impl ForwardToken {
    pub(crate) fn value(&self, a: &Account, generation: Id) -> Result<&str> {
        if a != &self.account || generation != self.generation {
            return Err(Error::Conflict);
        }
        Ok(&self.opaque)
    }
    fn stamp(&self) -> CursorStamp {
        CursorStamp {
            account: self.account.id,
            generation: self.generation,
            token_sha: ring::digest::digest(&ring::digest::SHA256, self.opaque.as_bytes())
                .as_ref()
                .try_into()
                .expect("SHA-256 length"),
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryGap {
    MissingForwardCursor,
    CursorLoop,
    RepeatedPage,
    PageBudget,
    SkippedRows,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct CatchUpReport {
    pub pages: usize,
    pub observed_ids: usize,
    pub duplicate_ids: usize,
    pub empty_pages: usize,
    pub skipped: usize,
    pub has_more: bool,
    pub has_previous_cursor: bool,
    pub gaps: Vec<HistoryGap>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ObservedDeletion {
    pub remote_id: String,
    pub deleted_at_ms: u64,
}
/// Collected pages from exactly one bounded GET chain. May carry an explicit
/// gap; does not persist a resume token or claim complete remote history.
pub struct HistoryCatchUp {
    account: Account,
    generation: Id,
    lifecycle_revision: Option<Id>,
    pages: Vec<HistoryPage>,
    ids: BTreeSet<String>,
    deletions: BTreeMap<String, u64>,
    report: CatchUpReport,
}
impl HistoryCatchUp {
    pub(crate) fn with_lifecycle_revision(mut self, revision: Option<Id>) -> Self {
        self.lifecycle_revision = revision;
        self
    }
    pub fn report(&self) -> &CatchUpReport {
        &self.report
    }
    pub fn observed_ids(&self) -> &BTreeSet<String> {
        &self.ids
    }
    pub fn observed_deletions(&self) -> Vec<ObservedDeletion> {
        self.deletions
            .iter()
            .map(|(remote_id, deleted_at_ms)| ObservedDeletion {
                remote_id: remote_id.clone(),
                deleted_at_ms: *deleted_at_ms,
            })
            .collect()
    }
    /// Atomic local merge across all pages. The GUI and locked CLI must save
    /// the resulting scratch Snapshot before publishing. A credential/route
    /// changed since the first request rejects the whole scan.
    pub fn merge_direct(self, state: &mut Snapshot, credentials: &Credentials) -> Result<Merge> {
        let id = self.account.id;
        state.active_account_for(&self.account, RouteUse::Direct)?;
        if credentials.generation(id) != Some(self.generation)
            || state.account_lifecycle_revision(id)? != self.lifecycle_revision
        {
            return Err(Error::Conflict);
        }
        if let Some(anchor) = self.pages.first().and_then(HistoryPage::after) {
            check_direct_after_anchor(state, id, anchor)?;
        }
        let mut next = state.clone();
        let mut total = Merge::default();
        // Suppress ambiguous requests across the entire already-read chain,
        // including skipped or deleted rows with the same request ID.
        let mut reply_counts = BTreeMap::new();
        for page in &self.pages {
            for (request, count) in page.reply_request_counts() {
                *reply_counts.entry(*request).or_default() += count;
            }
        }
        // A partial or repeated window cannot establish a unique visible
        // correlation. A later-page deletion also vetoes any earlier match.
        if !self.report.gaps.is_empty() || self.report.duplicate_ids != 0 {
            reply_counts.clear();
        }
        for page in &self.pages {
            page.exclude_deleted_reply_requests(&self.deletions, &mut reply_counts);
        }
        for page in self.pages {
            let merged = next.merge_dot_page_with_reply_history(id, page, &reply_counts)?;
            total.added = total.added.checked_add(merged.added).ok_or(Error::Limit)?;
            total.updated = total
                .updated
                .checked_add(merged.updated)
                .ok_or(Error::Limit)?;
        }
        *state = next;
        Ok(total)
    }
    /// Merge the bounded read chain into the exact exclusive owning group.
    /// Only the initial page may retain the accepted user message anchor.
    /// Every opaque continuation is unanchored for existing projection and
    /// pending-ledger semantics. No turn finish, relay, counter or queue
    /// mutation. All pages succeed in scratch state or none are published.
    pub fn merge_group(
        self,
        state: &mut Snapshot,
        credentials: &Credentials,
        scope: &GroupHistoryScope,
        observed_ms: u64,
    ) -> Result<GroupCatchUpMerge> {
        if self.account != scope.account
            || self.generation != scope.generation
            || self.lifecycle_revision != scope.lifecycle_revision
            || self
                .pages
                .first()
                .is_none_or(|p| p.after() != scope.after())
            || self.pages.iter().skip(1).any(|p| p.after().is_some())
        {
            return Err(Error::Conflict);
        }
        scope.validate(state, credentials)?;
        let mut next = state.clone();
        let mut total = PendingMerge::default();
        let mut unknown = BTreeSet::new();
        for page in self.pages {
            if page.after().is_none() {
                for m in page
                    .messages()
                    .iter()
                    .filter(|m| m.role == Role::Assistant && m.created_at_ms == 0)
                {
                    unknown.insert(m.remote_id.as_deref().ok_or(Error::Protocol)?.to_owned());
                }
            }
            let part = next.merge_group_observation_page(
                scope.account.id,
                scope.owner,
                page,
                observed_ms,
            )?;
            total.merged.history.added = total
                .merged
                .history
                .added
                .checked_add(part.merged.history.added)
                .ok_or(Error::Limit)?;
            total.merged.history.updated = total
                .merged
                .history
                .updated
                .checked_add(part.merged.history.updated)
                .ok_or(Error::Limit)?;
            total.merged.group.added = total
                .merged
                .group
                .added
                .checked_add(part.merged.group.added)
                .ok_or(Error::Limit)?;
            total.merged.group.updated = total
                .merged
                .group
                .updated
                .checked_add(part.merged.group.updated)
                .ok_or(Error::Limit)?;
            total.newly_pending = total
                .newly_pending
                .checked_add(part.newly_pending)
                .ok_or(Error::Limit)?;
            total.promoted = total
                .promoted
                .checked_add(part.promoted)
                .ok_or(Error::Limit)?;
            total.retired = total
                .retired
                .checked_add(part.retired)
                .ok_or(Error::Limit)?;
            total.pending_in_epoch = part.pending_in_epoch;
        }
        // The read chain itself may legitimately tombstone its old anchor.
        // Still verify the roster/owner/epoch before publishing, but do not
        // assume that deletion evidence invalidates its earlier valid use.
        if group_members(&next, scope.owner)? != scope.members {
            return Err(Error::Conflict);
        }
        *state = next;
        Ok(GroupCatchUpMerge {
            pending: total,
            unknown_unanchored: unknown.len(),
        })
    }
}
pub(crate) struct ForwardScan {
    result: HistoryCatchUp,
    anchor: Option<String>,
    used: BTreeSet<String>,
    expected: Option<CursorStamp>,
    finished: bool,
}
impl ForwardScan {
    pub(crate) fn new(a: &Account, generation: Id, anchor: Option<&str>) -> Result<Self> {
        a.validate()?;
        if a.provider != Provider::Dot
            || a.remote_profile.as_deref().is_none_or(|x| !valid_id(x))
            || a.remote_room.as_deref().is_none_or(|x| !valid_id(x))
            || generation.is_nil()
            || anchor.is_some_and(|x| !valid_id(x))
        {
            return Err(Error::Invalid("history scan scope"));
        }
        let used = anchor.map(str::to_owned).into_iter().collect();
        Ok(Self {
            result: HistoryCatchUp {
                account: a.clone(),
                generation,
                lifecycle_revision: None,
                pages: vec![],
                ids: BTreeSet::new(),
                deletions: BTreeMap::new(),
                report: CatchUpReport::default(),
            },
            anchor: anchor.map(str::to_owned),
            used,
            expected: None,
            finished: false,
        })
    }
    fn gap(&mut self, gap: HistoryGap) {
        if !self.result.report.gaps.contains(&gap) {
            self.result.report.gaps.push(gap);
        }
    }
    pub(crate) fn accept(&mut self, page: HistoryPage) -> Result<Option<ForwardToken>> {
        if self.finished
            || self.result.pages.len() >= MAX_FORWARD_PAGES
            || !page.matches_account(&self.result.account)
            || page.cursors().request != self.expected
        {
            return Err(Error::Conflict);
        }
        // Continuation tokens are never an observed message anchor. Group
        // ownership/projection logic must not infer after-anchor evidence.
        if page.after()
            != if self.result.pages.is_empty() {
                self.anchor.as_deref()
            } else {
                None
            }
        {
            return Err(Error::Conflict);
        }
        if page
            .messages()
            .len()
            .saturating_add(page.tombstones().len())
            .saturating_add(page.skipped())
            > MAX_PAGE
        {
            return Err(Error::Limit);
        }
        let mut ids = BTreeSet::new();
        for m in page.messages() {
            let id = m
                .remote_id
                .as_deref()
                .filter(|id| valid_id(id))
                .ok_or(Error::Protocol)?;
            if !ids.insert(id.to_owned()) {
                return Err(Error::Conflict);
            }
        }
        for t in page.tombstones() {
            if !ids.insert(t.remote_id().to_owned()) {
                return Err(Error::Conflict);
            }
        }
        let repeat = ids.intersection(&self.result.ids).count();
        let new = ids.len() - repeat;
        if self.result.ids.len().saturating_add(new) > MAX_FORWARD_PAGES * MAX_PAGE {
            return Err(Error::Limit);
        }
        self.result.report.pages += 1;
        self.result.report.empty_pages += usize::from(ids.is_empty());
        self.result.report.duplicate_ids += repeat;
        self.result.report.skipped += page.skipped();
        self.result.report.has_previous_cursor |= page.cursors().has_previous();
        self.result.report.has_more = page.has_more();
        if page.skipped() > 0 {
            self.gap(HistoryGap::SkippedRows);
        }
        self.result.ids.extend(ids.iter().cloned());
        self.result.report.observed_ids = self.result.ids.len();
        for t in page.tombstones() {
            self.result
                .deletions
                .entry(t.remote_id().to_owned())
                .and_modify(|time| *time = (*time).max(t.deleted_at_ms()))
                .or_insert(t.deleted_at_ms());
        }
        let next = page.cursors().next.clone();
        let more = page.has_more();
        // A repeated ID may carry fresh observations (e.g. an edit or a
        // newly seen tombstone). Compare only the latest prior normalized
        // observation of that ID; parser-local UUIDs are not wire data.
        let latest = |remote: &str| {
            self.result.pages.iter().rev().find(|prior| {
                prior
                    .messages()
                    .iter()
                    .any(|old| old.remote_id.as_deref() == Some(remote))
                    || prior
                        .tombstones()
                        .iter()
                        .any(|old| old.remote_id() == remote)
            })
        };
        let repeated_terminal = !more
            && new == 0
            && !ids.is_empty()
            && page.skipped() == 0
            && page.messages().iter().all(|row| {
                row.remote_id
                    .as_deref()
                    .and_then(latest)
                    .is_some_and(|prior| {
                        prior.messages().iter().any(|old| {
                            old.remote_id == row.remote_id
                                && *old
                                    == crate::Message {
                                        id: old.id,
                                        ..row.clone()
                                    }
                        })
                    })
            })
            && page.tombstones().iter().all(|tombstone| {
                latest(tombstone.remote_id())
                    .is_some_and(|prior| prior.tombstones().contains(tombstone))
            });
        self.result.pages.push(page);
        if !more {
            // An explicitly terminal window need not contain new rows, but
            // a wholly repeated nonempty continuation is not proof of a
            // completed scan. Preserve its observations and stop without
            // following another cursor or inferring missing coverage.
            if repeated_terminal {
                self.gap(HistoryGap::RepeatedPage);
            }
            self.finished = true;
            return Ok(None);
        }
        let Some(opaque) = next else {
            self.gap(HistoryGap::MissingForwardCursor);
            self.finished = true;
            return Ok(None);
        };
        if !self.used.insert(opaque.clone()) {
            self.gap(HistoryGap::CursorLoop);
            self.finished = true;
            return Ok(None);
        }
        if new == 0 && !ids.is_empty() {
            self.gap(HistoryGap::RepeatedPage);
            self.finished = true;
            return Ok(None);
        }
        if self.result.pages.len() == MAX_FORWARD_PAGES {
            self.gap(HistoryGap::PageBudget);
            self.finished = true;
            return Ok(None);
        }
        let token = ForwardToken {
            account: self.result.account.clone(),
            generation: self.result.generation,
            opaque,
        };
        self.expected = Some(token.stamp());
        Ok(Some(token))
    }
    pub(crate) fn finish(self) -> Result<HistoryCatchUp> {
        if !self.finished || self.result.pages.is_empty() {
            return Err(Error::Conflict);
        }
        Ok(self.result)
    }
}
