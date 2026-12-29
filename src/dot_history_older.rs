//! Explicit one-page older direct Dot history. Independent wire evidence:
//! Beeper chatgpt-dots a0b5a40f client.go MessagesBefore/messagesPage and
//! connector/backfill.go fetchHistoryPage use an observed message anchor
//! with the fixed before query. BotArk MIT currently reads recent/after.
//! Only explicitly requested, server-observed previous cursors may continue.
//! No arbitrary cursor, auto fetch, reconciliation or group projection.
use crate::{
    Account, Credentials, Delivery, Error, Id, Message, Provider, Result, Role, Snapshot,
    active_route::RouteUse,
    dot::{HistoryPage, Merge, valid_id},
    dot_history_cursor::HistoryCredential,
};
use serde::Serialize;
use std::collections::BTreeSet;
use zeroize::Zeroizing;

pub const MAX_OLDER_PAGES: usize = 4;
type ObservationKey = [u8; 32];
fn key(domain: &[u8], value: &str) -> ObservationKey {
    let mut digest = ring::digest::Context::new(&ring::digest::SHA256);
    digest.update(domain);
    digest.update(value.as_bytes());
    digest.finish().as_ref().try_into().expect("SHA256")
}
fn cursor_key(value: &str) -> ObservationKey {
    key(b"conclave.older-cursor.v1\0", value)
}
fn row_key(value: &str) -> ObservationKey {
    key(b"conclave.older-row.v1\0", value)
}
#[derive(Clone, Default)]
struct OlderChain {
    pages: usize,
    requested: BTreeSet<ObservationKey>,
    observed: BTreeSet<ObservationKey>,
}

/// Oldest known live accepted direct row, without fabricating a timestamp
/// or guessing precedence among undated observations. Local ordering is
/// retained on equal known timestamps; no claim of full remote history.
fn oldest_anchor(state: &Snapshot, account: Id) -> Result<&Message> {
    let active = state.active_account(account, RouteUse::Direct)?;
    let a = active.account();
    if a.provider != Provider::Dot || a.remote_profile.is_none() || a.remote_room.is_none() {
        return Err(Error::Invalid("select exact Dot room"));
    }
    let room = a.remote_room.as_deref().ok_or(Error::Conflict)?;
    let mut remote_ids = BTreeSet::new();
    let mut oldest: Option<(&Message, u64)> = None;
    for row in state.messages(account) {
        let Some(remote) = row.remote_id.as_deref() else {
            continue;
        };
        if !remote_ids.insert(remote) {
            return Err(Error::Conflict);
        }
        if row.member.is_some()
            || row.delivery != Delivery::Accepted
            || !matches!(row.role, Role::User | Role::Assistant)
            || state.dot_message_deleted_at(account, remote).is_some()
        {
            continue;
        }
        if !valid_id(remote) {
            return Err(Error::Conflict);
        }
        let ns =
            crate::dot_observation::verified_created_at_ns(row, room).ok_or(Error::Invalid(
                "older history requires verified native creation dates; refresh history",
            ))?;
        if oldest.is_none_or(|(_, known)| ns < known) {
            oldest = Some((row, ns));
        }
    }
    oldest.map(|(row, _)| row).ok_or(Error::NotFound)
}

/// UI/CLI preview only, no read or send. Returns a local UUID, not a remote
/// provider cursor. The actual admission captures a new exact scope.
pub fn oldest_direct_history_anchor(state: &Snapshot, account: Id) -> Result<Id> {
    oldest_anchor(state, account).map(|row| row.id)
}

/// Ephemeral digest of the exact verified anchor row displayed when opening
/// an older read. The GUI retains neither its full text nor a provider cursor.
pub fn oldest_direct_history_anchor_revision(state: &Snapshot, account: Id) -> Result<[u8; 32]> {
    let row = oldest_anchor(state, account)?;
    let bytes = serde_json::to_vec(row).map_err(|_| Error::Local)?;
    let mut digest = ring::digest::Context::new(&ring::digest::SHA256);
    digest.update(b"conclave.older-action-anchor.v1\0");
    digest.update(&bytes);
    Ok(digest.finish().as_ref().try_into().expect("SHA256"))
}

/// Ephemeral exact local anchor and credential-generation pin. It is
/// constructed only from the selected active direct-owned history; raw
/// provider cursors cannot be supplied by callers.
pub struct OlderHistoryScope {
    account: Account,
    generation: Id,
    lifecycle_revision: Option<Id>,
    anchor: Message,
    request: Zeroizing<String>,
    chain: OlderChain,
}

/// A terminal session is not a claim of complete server history.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OlderHistoryStop {
    NoPreviousCursor,
    RepeatedCursor,
    RepeatedPage,
    PageLimit,
    ReadInterrupted,
}
impl OlderHistoryStop {
    pub fn label(self) -> &'static str {
        match self {
            Self::NoPreviousCursor => "No previous cursor observed.",
            Self::RepeatedCursor => "Repeated previous cursor; stopped.",
            Self::RepeatedPage => "Repeated page; stopped.",
            Self::PageLimit => "Explicit older page budget reached.",
            Self::ReadInterrupted => "Older read interrupted or failed.",
        }
    }
}

/// Session-only previous cursor from one successfully merged verified page.
/// Never serializable, printable, or constructible from a caller string.
pub struct OlderHistoryProgress {
    revision: Id,
    account: Account,
    generation: Id,
    lifecycle_revision: Option<Id>,
    anchor: Message,
    chain: OlderChain,
    next: Option<Zeroizing<String>>,
    stop: Option<OlderHistoryStop>,
    pending: Option<Id>,
}
impl OlderHistoryProgress {
    /// Local-only identity of this exact continuation or terminal step. It
    /// changes on every successful page and does not reveal its cursor.
    pub fn revision(&self) -> Id {
        self.revision
    }
    pub fn matches(&self, state: &Snapshot, credentials: &Credentials, account: Id) -> bool {
        account == self.account.id
            && state
                .active_account_for(&self.account, RouteUse::Direct)
                .is_ok()
            && credentials.generation(account) == Some(self.generation)
            && state
                .account_lifecycle_revision(account)
                .is_ok_and(|r| r == self.lifecycle_revision)
            && oldest_anchor(state, account).is_ok_and(|anchor| anchor == &self.anchor)
    }
    pub fn can_continue(&self) -> bool {
        self.stop.is_none() && self.pending.is_none() && self.next.is_some()
    }
    pub fn stop_reason(&self) -> Option<OlderHistoryStop> {
        self.stop
    }
    pub fn pending_id(&self) -> Option<Id> {
        self.pending
    }
    /// Consume exactly one observed continuation for the same current route.
    pub fn claim(
        mut self,
        state: &Snapshot,
        credentials: &Credentials,
    ) -> Result<(OlderHistoryScope, HistoryCredential)> {
        if !self.matches(state, credentials, self.account.id)
            || !self.can_continue()
            || self.chain.pages >= MAX_OLDER_PAGES
        {
            return Err(Error::Conflict);
        }
        let request = self.next.take().ok_or(Error::Conflict)?;
        if !self.chain.requested.insert(cursor_key(request.as_str())) {
            return Err(Error::Conflict);
        }
        let credential =
            HistoryCredential::capture(state, credentials, self.account.id, RouteUse::Direct)?;
        let (_, generation) = credential.for_account(&self.account)?;
        if generation != self.generation {
            return Err(Error::Conflict);
        }
        Ok((
            OlderHistoryScope {
                account: self.account,
                generation,
                lifecycle_revision: self.lifecycle_revision,
                anchor: self.anchor,
                request,
                chain: self.chain,
            },
            credential,
        ))
    }
}
impl OlderHistoryScope {
    pub fn capture(
        state: &Snapshot,
        credentials: &Credentials,
        account: Id,
    ) -> Result<(Self, HistoryCredential)> {
        let a = state
            .active_account(account, RouteUse::Direct)?
            .account()
            .clone();
        let anchor = oldest_anchor(state, account)?.clone();
        let credential = HistoryCredential::capture(state, credentials, account, RouteUse::Direct)?;
        let (_, generation) = credential.for_account(&a)?;
        let request = Zeroizing::new(anchor.remote_id.clone().ok_or(Error::Conflict)?);
        let mut chain = OlderChain::default();
        chain.requested.insert(cursor_key(request.as_str()));
        Ok((
            Self {
                account: a,
                generation,
                lifecycle_revision: state.account_lifecycle_revision(account)?,
                anchor,
                request,
                chain,
            },
            credential,
        ))
    }
    pub fn account(&self) -> &Account {
        &self.account
    }
    pub(crate) fn lifecycle_revision(&self) -> Option<Id> {
        self.lifecycle_revision
    }
    pub(crate) fn before(&self, a: &Account, generation: Id) -> Result<&str> {
        if a != &self.account || generation != self.generation || generation.is_nil() {
            return Err(Error::Conflict);
        }
        // Initial request is the known live message ID; continuations are
        // bounded opaque strings exclusively from PageCursors::previous.
        Ok(self.request.as_str())
    }
    /// A one-shot pending marker for the actual UI lease. If the worker
    /// fails, this marker remains terminal instead of permitting a retry.
    pub fn pending_progress(&self, request_id: Id) -> OlderHistoryProgress {
        OlderHistoryProgress {
            revision: Id::new_v4(),
            account: self.account.clone(),
            generation: self.generation,
            lifecycle_revision: self.lifecycle_revision,
            anchor: self.anchor.clone(),
            chain: self.chain.clone(),
            next: None,
            stop: Some(OlderHistoryStop::ReadInterrupted),
            pending: Some(request_id),
        }
    }
    fn validate_current(&self, state: &Snapshot, credentials: &Credentials) -> Result<()> {
        state.active_account_for(&self.account, RouteUse::Direct)?;
        if credentials.generation(self.account.id) != Some(self.generation)
            || state.account_lifecycle_revision(self.account.id)? != self.lifecycle_revision
            || oldest_anchor(state, self.account.id)? != &self.anchor
        {
            return Err(Error::Conflict);
        }
        Ok(())
    }
    fn validate_page(&self, page: &HistoryPage) -> Result<()> {
        let anchor_id = self
            .anchor
            .remote_id
            .as_deref()
            .filter(|id| valid_id(id))
            .ok_or(Error::Conflict)?;
        if !page.matches_account(&self.account) || page.after().is_some() {
            return Err(Error::Conflict);
        }
        // This read has one precise direction. Reject missing or malformed
        // normal rows rather than importing an uncertain chronological window.
        if page.skipped() != 0 {
            return Err(Error::Protocol);
        }
        let room = self.account.remote_room.as_deref().ok_or(Error::Conflict)?;
        let anchor_ns = crate::dot_observation::verified_created_at_ns(&self.anchor, room)
            .ok_or(Error::Conflict)?;
        for row in page.messages() {
            let row_ns =
                crate::dot_observation::verified_created_at_ns(row, room).ok_or(Error::Protocol)?;
            if row.remote_id.as_deref() == Some(anchor_id) || row_ns > anchor_ns {
                return Err(Error::Conflict);
            }
        }
        // A tombstone for the anchor invalidates the one-page boundary.
        // Other exact-room tombstones are monotonic deletion observations;
        // they do not supply message creation times.
        if page.tombstones().iter().any(|t| t.remote_id() == anchor_id) {
            return Err(Error::Conflict);
        }
        Ok(())
    }
}

/// One verified read only. A usable continuation can arise only after
/// an atomic merge into the same current direct route and anchor.
pub struct OlderHistoryPage {
    scope: OlderHistoryScope,
    page: HistoryPage,
}
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub struct OlderHistoryReport {
    pub merged: Merge,
    pub returned_rows: usize,
    pub previous_cursor_present: bool,
    pub oldest_anchor_advanced: bool,
    pub pages_read: usize,
    pub stop: Option<OlderHistoryStop>,
}
impl OlderHistoryPage {
    pub(crate) fn from_verified(scope: OlderHistoryScope, page: HistoryPage) -> Result<Self> {
        scope.validate_page(&page)?;
        Ok(Self { scope, page })
    }
    /// Atomically merge only into the current exact direct transcript.
    /// Intentionally use normal history merge, not reply correlation,
    /// group projection, send receipt inference or forward catch-up.
    pub fn merge_direct(
        self,
        state: &mut Snapshot,
        credentials: &Credentials,
    ) -> Result<OlderHistoryReport> {
        self.merge_direct_with_progress(state, credentials)
            .map(|(report, _)| report)
    }
    pub fn merge_direct_with_progress(
        self,
        state: &mut Snapshot,
        credentials: &Credentials,
    ) -> Result<(OlderHistoryReport, OlderHistoryProgress)> {
        self.scope.validate_current(state, credentials)?;
        self.scope.validate_page(&self.page)?;
        let id = self.scope.account.id;
        let previous = self
            .page
            .cursors()
            .previous()
            .map(|value| Zeroizing::new(value.to_owned()));
        let previous_cursor_present = previous.is_some();
        let returned_rows = self.page.messages().len() + self.page.tombstones().len();
        let observed: BTreeSet<_> = self
            .page
            .messages()
            .iter()
            .filter_map(|row| row.remote_id.as_deref())
            .map(row_key)
            .chain(
                self.page
                    .tombstones()
                    .iter()
                    .map(|t| row_key(t.remote_id())),
            )
            .collect();
        let mut chain = self.scope.chain;
        let repeated_page =
            !observed.is_empty() && observed.iter().all(|key| chain.observed.contains(key));
        chain.observed.extend(observed);
        chain.pages += 1;
        let stop = if repeated_page {
            Some(OlderHistoryStop::RepeatedPage)
        } else if let Some(cursor) = previous.as_ref() {
            if chain.requested.contains(&cursor_key(cursor.as_str())) {
                Some(OlderHistoryStop::RepeatedCursor)
            } else if chain.pages >= MAX_OLDER_PAGES {
                Some(OlderHistoryStop::PageLimit)
            } else {
                None
            }
        } else {
            Some(OlderHistoryStop::NoPreviousCursor)
        };
        let pages_read = chain.pages;
        // An already known later row returned in the older page would
        // contradict this local boundary even if the new payload gives an
        // earlier timestamp. Never reorder that row by guessed chronology.
        let room = self
            .scope
            .account
            .remote_room
            .as_deref()
            .ok_or(Error::Conflict)?;
        let anchor_ns = crate::dot_observation::verified_created_at_ns(&self.scope.anchor, room)
            .ok_or(Error::Conflict)?;
        for row in self.page.messages() {
            if state.messages(id).iter().any(|known| {
                known.remote_id == row.remote_id
                    && crate::dot_observation::verified_created_at_ns(known, room)
                        .is_none_or(|ns| ns > anchor_ns)
            }) {
                return Err(Error::Conflict);
            }
        }
        let mut next = state.clone();
        let merged = next.merge_dot_page(id, self.page)?;
        let anchor = oldest_anchor(&next, id)?.clone();
        let oldest_anchor_advanced = crate::dot_observation::verified_created_at_ns(&anchor, room)
            .ok_or(Error::Conflict)?
            < anchor_ns;
        let progress = OlderHistoryProgress {
            revision: Id::new_v4(),
            account: self.scope.account,
            generation: self.scope.generation,
            lifecycle_revision: self.scope.lifecycle_revision,
            anchor,
            chain,
            next: if stop.is_none() { previous } else { None },
            stop,
            pending: None,
        };
        *state = next;
        Ok((
            OlderHistoryReport {
                merged,
                returned_rows,
                previous_cursor_present,
                oldest_anchor_advanced,
                pages_read,
                stop,
            },
            progress,
        ))
    }
}
