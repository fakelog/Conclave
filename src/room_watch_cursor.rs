//! A bounded observation-cycle tracker for group-owned Dot room history.
//!
//! BotArk's fetchRoomHistory (dotClient.ts 608–623) accepts an exact
//! previously observed message ID in `after`, a limit of at most 32, and
//! normalizes `has_more` (dotNormalizers.ts 251–270). It does NOT document
//! which endpoint of an arbitrary returned page advances a cursor or prove
//! that response order is a stable pagination order. Thus no automatically
//! generated next cursor exists here. A reported gap is not silently hidden
//! by choosing the newest/oldest timestamp or a locally generated ID.
use crate::{
    Account, Delivery, Error, Id, MemberEpoch, Provider, Result, Role, Snapshot,
    dot::{HistoryPage, MAX_PAGE, valid_id},
    room_async_projection::{ProjectionMerge, RoomProjection},
};
use std::collections::BTreeSet;

pub const MAX_SCAN_PAGES: usize = 4;
pub const MAX_SCAN_IDS: usize = MAX_SCAN_PAGES * MAX_PAGE;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gap {
    /// Server says more but upstream does not establish next-cursor direction.
    UnprovenContinuation,
    EmptyPageWithMore,
    SkippedRows,
    RepeatedPageWithMore,
    UnknownTimestamps,
    PageBudget,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageReport {
    /// Number of newly observed distinct remote IDs in this scan, not messages
    /// appended to the group or correlated replies.
    pub new_ids: usize,
    pub repeated_ids: usize,
    pub observed_ids: usize,
    pub page_count: usize,
    pub skipped: usize,
    pub unknown_timestamps: usize,
    pub has_more: bool,
    /// Empty means no known gap in this response/scan; not a proof of complete
    /// server history. Prior gaps remain visible until a new explicit scan.
    pub gaps: Vec<Gap>,
}
#[derive(Debug, Clone)]
pub struct RoomWatchCursor {
    account: Account,
    owner: Id,
    epoch: MemberEpoch,
    boundary: Option<String>,
    projection: RoomProjection,
    pages: usize,
    seen: BTreeSet<String>,
    previous_page: Option<BTreeSet<String>>,
    gaps: Vec<Gap>,
}
#[derive(Debug)]
struct Summary {
    ids: BTreeSet<String>,
    has_more: bool,
    skipped: usize,
    unknown_timestamps: usize,
}
impl Summary {
    fn from_page(page: &HistoryPage) -> Result<Self> {
        let mut ids = BTreeSet::new();
        let mut unknown_timestamps = 0;
        if page
            .messages()
            .len()
            .saturating_add(page.tombstones().len())
            .saturating_add(page.skipped())
            > MAX_PAGE
        {
            return Err(Error::Limit);
        }
        for m in page.messages() {
            let remote = m.remote_id.as_deref().ok_or(Error::Protocol)?;
            if !valid_id(remote) || Some(remote) == page.after() || !ids.insert(remote.into()) {
                return Err(Error::Conflict);
            }
            if m.created_at_ms == 0 {
                unknown_timestamps += 1;
            }
        }
        for t in page.tombstones() {
            let remote = t.remote_id();
            if !valid_id(remote) || Some(remote) == page.after() || !ids.insert(remote.into()) {
                return Err(Error::Conflict);
            }
        }
        Ok(Self {
            ids,
            has_more: page.has_more(),
            skipped: page.skipped(),
            unknown_timestamps,
        })
    }
}

impl RoomWatchCursor {
    /// Start one bounded scan. Optional boundary must be an already observed,
    /// accepted group-owned user dispatch explicitly persisted for the epoch.
    /// This only establishes the requested observation anchor, not a reply ID.
    pub fn capture(
        state: &Snapshot,
        member: Id,
        owner: Id,
        boundary: Option<&str>,
    ) -> Result<Self> {
        state.require_group_owner(owner, member)?;
        let account = state.account(member)?.clone();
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
        let scan = Self {
            account,
            owner,
            epoch,
            boundary: boundary.map(str::to_owned),
            projection,
            pages: 0,
            seen: BTreeSet::new(),
            previous_page: None,
            gaps: Vec::new(),
        };
        scan.validate(state)?;
        Ok(scan)
    }
    pub fn member(&self) -> Id {
        self.account.id
    }
    pub fn owner(&self) -> Id {
        self.owner
    }
    pub fn epoch(&self) -> MemberEpoch {
        self.epoch
    }
    /// Only the original exact accepted group anchor; never returns a guessed
    /// continuation. Calling it again requests the same overlapping window.
    pub fn after(&self) -> Option<&str> {
        self.boundary.as_deref()
    }
    pub fn can_recheck(&self) -> bool {
        self.pages < MAX_SCAN_PAGES
    }
    pub fn validate(&self, state: &Snapshot) -> Result<()> {
        state.require_group_owner(self.owner, self.member())?;
        if state.account(self.member())? != &self.account
            || state
                .rooms
                .iter()
                .find(|r| r.id == self.owner)
                .ok_or(Error::Conflict)?
                .member_epoch(self.member())?
                != self.epoch
        {
            return Err(Error::Conflict);
        }
        if let Some(after) = self.after() {
            if !valid_id(after) {
                return Err(Error::Invalid("exact accepted group cursor"));
            }
            let delivery = state
                .rooms
                .iter()
                .find(|r| r.id == self.owner)
                .and_then(|r| r.member_deliveries.get(&self.member()))
                .filter(|d| d.epoch == self.epoch.id && d.remote_id == after)
                .ok_or(Error::Conflict)?;
            let mut candidates = state
                .messages(self.member())
                .iter()
                .filter(|m| m.remote_id.as_deref() == Some(after));
            let Some(m) = candidates.next() else {
                return Err(Error::Conflict);
            };
            if candidates.next().is_some()
                || m.role != Role::User
                || m.member != Some(self.member())
                || m.delivery != Delivery::Accepted
                || m.id != delivery.turn
            {
                return Err(Error::Conflict);
            }
        }
        Ok(())
    }
    /// Atomically apply the exact page through RoomProjection and update scan
    /// evidence. A failed page/ownership/merge does not advance the tracker or
    /// mutate source/group history. Persist the caller's new state only once.
    /// Validate and record only page identity/gap evidence. Caller may use
    /// the durable pending-observation ledger for actual source/group merge
    /// in the same scratch snapshot; do not publish this tracker by itself.
    pub fn inspect_page(&mut self, state: &Snapshot, page: &HistoryPage) -> Result<PageReport> {
        self.validate(state)?;
        if page.after() != self.after() || Some(page.room()) != self.account.remote_room.as_deref()
        {
            return Err(Error::Conflict);
        }
        self.record(Summary::from_page(page)?)
    }
    pub fn apply_page(
        &mut self,
        state: &mut Snapshot,
        page: HistoryPage,
    ) -> Result<(ProjectionMerge, PageReport)> {
        self.validate(state)?;
        if page.after() != self.after() || Some(page.room()) != self.account.remote_room.as_deref()
        {
            return Err(Error::Conflict);
        }
        let summary = Summary::from_page(&page)?;
        let mut next = self.clone();
        let report = next.record(summary)?;
        let merged = next.projection.merge_page(state, page)?;
        *self = next;
        Ok((merged, report))
    }
    fn note_gap(&mut self, gap: Gap) {
        if !self.gaps.contains(&gap) {
            self.gaps.push(gap);
        }
    }
    fn record(&mut self, summary: Summary) -> Result<PageReport> {
        if !self.can_recheck() || summary.ids.len().saturating_add(summary.skipped) > MAX_PAGE {
            return Err(Error::Limit);
        }
        let repeated_ids = summary.ids.intersection(&self.seen).count();
        let new_ids = summary.ids.len() - repeated_ids;
        if self.seen.len().saturating_add(new_ids) > MAX_SCAN_IDS {
            return Err(Error::Limit);
        }
        self.pages += 1;
        if summary.has_more {
            self.note_gap(Gap::UnprovenContinuation);
            if summary.ids.is_empty() {
                self.note_gap(Gap::EmptyPageWithMore);
            }
            if self.previous_page.as_ref() == Some(&summary.ids)
                || (new_ids == 0 && !summary.ids.is_empty())
            {
                self.note_gap(Gap::RepeatedPageWithMore);
            }
        }
        if summary.skipped > 0 {
            self.note_gap(Gap::SkippedRows);
        }
        if summary.unknown_timestamps > 0 && self.after().is_none() {
            self.note_gap(Gap::UnknownTimestamps);
        }
        self.seen.extend(summary.ids.iter().cloned());
        self.previous_page = Some(summary.ids);
        // An exhausted scan cannot continue to chase an unresolved gap.
        if self.pages == MAX_SCAN_PAGES && !self.gaps.is_empty() {
            self.note_gap(Gap::PageBudget);
        }
        Ok(PageReport {
            new_ids,
            repeated_ids,
            observed_ids: self.seen.len(),
            page_count: self.pages,
            skipped: summary.skipped,
            unknown_timestamps: summary.unknown_timestamps,
            has_more: summary.has_more,
            gaps: self.gaps.clone(),
        })
    }
}

// FUTURE durable pending projection ledger (proposed shape, not silently used):
// Key: (owner:Id, member:Id, epoch.id:Id, exact remote_id:String, profile:String,
//       remote_room:String, workspace:Option<String>).
// Value: source local message ID, first observed_at_ms, provenance (first
// observation captured within this exact epoch), status AwaitingTimestampOr
// AfterBoundary / Promoted / Rejected. No prompt/text/file bytes or credentials.
// A local prejoin baseline at membership start distinguishes old private
// records from rows first observed after join. Never register an already
// known prejoin remote ID as pending on a later poll. Promote only the same
// accepted assistant source ID with trustworthy post-cutoff timestamp, or an
// exact validated page member after an accepted group dispatch anchor. An
// unchanged previously unknown message can then promote; timestamp-less,
// unanchored rows stay private. Bounds (e.g. 512 pending per member+epoch),
// explicit overflow gap and atomic persistence with projection are needed.
// Clear/archive on epoch end; never promote candidates across a rejoin.
// Even promoted observations are not causal responses and do not finish turns.

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Message, Room, RoomMode};
    fn fixture() -> (Snapshot, Id, Id) {
        let mut s = Snapshot::default();
        let mut a =
            Account::new("fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some("profile".into());
        a.remote_room = Some("room".into());
        let member = a.id;
        s.add_account(a).unwrap();
        let room = Room::new("group", vec![member], RoomMode::Manual).unwrap();
        let owner = room.id;
        let joined = room.member_epoch(member).unwrap().joined_at_ms;
        s.rooms.push(room);
        let mut ack = Message::new(
            Role::User,
            "prompt".into(),
            Some(member),
            Delivery::Accepted,
        )
        .unwrap();
        ack.created_at_ms = joined.saturating_add(1);
        ack.remote_id = Some("accepted-anchor".into());
        let turn = ack.id;
        s.append(member, ack).unwrap();
        let epoch = s.rooms[0].member_epoch(member).unwrap().id;
        s.rooms[0].member_deliveries.insert(
            member,
            crate::MemberDelivery {
                epoch,
                turn,
                remote_id: "accepted-anchor".into(),
            },
        );
        (s, member, owner)
    }
    fn summary(ids: &[&str], more: bool, skipped: usize, unknown: usize) -> Summary {
        Summary {
            ids: ids.iter().map(|s| s.to_string()).collect(),
            has_more: more,
            skipped,
            unknown_timestamps: unknown,
        }
    }
    #[test]
    fn exact_anchor_scope_and_epoch() {
        let (mut s, member, owner) = fixture();
        assert!(RoomWatchCursor::capture(&s, member, owner, Some("random")).is_err());
        let scan = RoomWatchCursor::capture(&s, member, owner, Some("accepted-anchor")).unwrap();
        assert_eq!(scan.after(), Some("accepted-anchor"));
        assert!(scan.validate(&s).is_ok());
        s.rooms[0].member_epochs.get_mut(&member).unwrap().id = Id::new_v4();
        assert!(scan.validate(&s).is_err());
    }
    #[test]
    fn gap_repeated_empty_skipped_bounded_no_guessed_cursor() {
        let (s, member, owner) = fixture();
        let mut scan =
            RoomWatchCursor::capture(&s, member, owner, Some("accepted-anchor")).unwrap();
        let first = scan.record(summary(&["r1", "r2"], true, 0, 0)).unwrap();
        assert_eq!(first.gaps, vec![Gap::UnprovenContinuation]);
        assert_eq!(first.new_ids, 2);
        let repeated = scan.record(summary(&["r2", "r1"], true, 0, 0)).unwrap();
        assert_eq!(repeated.repeated_ids, 2);
        assert!(repeated.gaps.contains(&Gap::RepeatedPageWithMore));
        let empty = scan.record(summary(&[], true, 2, 0)).unwrap();
        assert!(empty.gaps.contains(&Gap::EmptyPageWithMore));
        assert!(empty.gaps.contains(&Gap::SkippedRows));
        let last = scan.record(summary(&["r3"], false, 0, 0)).unwrap();
        assert!(last.gaps.contains(&Gap::PageBudget));
        assert_eq!(last.observed_ids, 3);
        assert!(!scan.can_recheck());
        assert!(matches!(
            scan.record(summary(&["r4"], false, 0, 0)),
            Err(Error::Limit)
        ));
        assert_eq!(scan.after(), Some("accepted-anchor"));
    }
    #[test]
    fn unknown_time_without_boundary_and_complete_overlap_distinguished() {
        let (s, member, owner) = fixture();
        let mut scan = RoomWatchCursor::capture(&s, member, owner, None).unwrap();
        let report = scan.record(summary(&["r"], false, 0, 1)).unwrap();
        assert_eq!(report.gaps, vec![Gap::UnknownTimestamps]);
        let mut anchor =
            RoomWatchCursor::capture(&s, member, owner, Some("accepted-anchor")).unwrap();
        let a = anchor.record(summary(&["r"], false, 0, 1)).unwrap();
        assert!(a.gaps.is_empty()); // exact after boundary, not correlation
        let b = anchor.record(summary(&["r"], false, 0, 1)).unwrap();
        assert!(b.gaps.is_empty()); // repeated stable page is not a gap by itself
        assert_eq!(b.new_ids, 0);
    }
}
