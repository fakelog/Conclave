//! Explicit one-page older direct Dot history. Independent wire evidence:
//! Beeper chatgpt-dots a0b5a40f client.go MessagesBefore/messagesPage and
//! connector/backfill.go fetchHistoryPage use an observed message anchor
//! with the fixed before query. BotArk MIT currently reads recent/after.
//! No arbitrary cursor, automatic continuation, reconciliation or group projection.
use crate::{
    Account, Credentials, Delivery, Error, Id, Message, Provider, Result, Role, Snapshot,
    active_route::RouteUse,
    dot::{HistoryPage, Merge, valid_id},
    dot_history_cursor::HistoryCredential,
};
use serde::Serialize;
use std::collections::BTreeSet;

/// Oldest known live accepted direct row, without fabricating a timestamp
/// or guessing precedence among undated observations. Local ordering is
/// retained on equal known timestamps; no claim of full remote history.
fn oldest_anchor(state: &Snapshot, account: Id) -> Result<&Message> {
    let active = state.active_account(account, RouteUse::Direct)?;
    let a = active.account();
    if a.provider != Provider::Dot || a.remote_profile.is_none() || a.remote_room.is_none() {
        return Err(Error::Invalid("select exact Dot room"));
    }
    let mut remote_ids = BTreeSet::new();
    let mut oldest: Option<&Message> = None;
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
        if !valid_id(remote) || row.created_at_ms == 0 {
            return Err(Error::Conflict);
        }
        if oldest.is_none_or(|known| row.created_at_ms < known.created_at_ms) {
            oldest = Some(row);
        }
    }
    oldest.ok_or(Error::NotFound)
}

/// UI/CLI preview only, no read or send. Returns a local UUID, not a remote
/// provider cursor. The actual admission captures a new exact scope.
pub fn oldest_direct_history_anchor(state: &Snapshot, account: Id) -> Result<Id> {
    oldest_anchor(state, account).map(|row| row.id)
}

/// Ephemeral exact local anchor and credential-generation pin. It is
/// constructed only from the selected active direct-owned history; raw
/// provider cursors cannot be supplied by callers.
pub struct OlderHistoryScope {
    account: Account,
    generation: Id,
    anchor: Message,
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
        let credential = HistoryCredential::capture(credentials, account)?;
        let (_, generation) = credential.for_account(&a)?;
        Ok((
            Self {
                account: a,
                generation,
                anchor,
            },
            credential,
        ))
    }
    pub fn account(&self) -> &Account {
        &self.account
    }
    pub(crate) fn before(&self, a: &Account, generation: Id) -> Result<&str> {
        if a != &self.account || generation != self.generation || generation.is_nil() {
            return Err(Error::Conflict);
        }
        self.anchor
            .remote_id
            .as_deref()
            .filter(|value| valid_id(value))
            .ok_or(Error::Conflict)
    }
    fn validate_current(&self, state: &Snapshot, credentials: &Credentials) -> Result<()> {
        state.active_account_for(&self.account, RouteUse::Direct)?;
        if credentials.generation(self.account.id) != Some(self.generation)
            || oldest_anchor(state, self.account.id)? != &self.anchor
        {
            return Err(Error::Conflict);
        }
        Ok(())
    }
    fn validate_page(&self, page: &HistoryPage) -> Result<()> {
        let before = self.before(&self.account, self.generation)?;
        if !page.matches_account(&self.account) || page.after().is_some() {
            return Err(Error::Conflict);
        }
        // This read has one precise direction. Reject missing or malformed
        // normal rows rather than importing an uncertain chronological window.
        if page.skipped() != 0 {
            return Err(Error::Protocol);
        }
        for row in page.messages() {
            if row.created_at_ms == 0 {
                return Err(Error::Protocol);
            }
            if row.remote_id.as_deref() == Some(before)
                || row.created_at_ms > self.anchor.created_at_ms
            {
                return Err(Error::Conflict);
            }
        }
        // A tombstone for the anchor invalidates the one-page boundary.
        // Other exact-room tombstones are monotonic deletion observations;
        // they do not supply message creation times.
        if page.tombstones().iter().any(|t| t.remote_id() == before) {
            return Err(Error::Conflict);
        }
        Ok(())
    }
}

/// One verified read only. No continuation token is persisted or returned
/// as a usable cursor; an explicit future read must capture its exact anchor.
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
        self.scope.validate_current(state, credentials)?;
        self.scope.validate_page(&self.page)?;
        let id = self.scope.account.id;
        let previous_cursor_present = self.page.has_previous_cursor();
        let returned_rows = self.page.messages().len() + self.page.tombstones().len();
        // An already known later row returned in the older page would
        // contradict this local boundary even if the new payload gives an
        // earlier timestamp. Never reorder that row by guessed chronology.
        for row in self.page.messages() {
            if state.messages(id).iter().any(|known| {
                known.remote_id == row.remote_id
                    && (known.created_at_ms == 0
                        || known.created_at_ms > self.scope.anchor.created_at_ms)
            }) {
                return Err(Error::Conflict);
            }
        }
        let mut next = state.clone();
        let merged = next.merge_dot_page(id, self.page)?;
        let oldest_anchor_advanced = oldest_anchor(&next, id)
            .is_ok_and(|anchor| anchor.created_at_ms < self.scope.anchor.created_at_ms);
        *state = next;
        Ok(OlderHistoryReport {
            merged,
            returned_rows,
            previous_cursor_present,
            oldest_anchor_advanced,
        })
    }
}
