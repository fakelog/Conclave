//! Local-only, durable one-shot reservation for an explicitly chosen native
//! Dot option. No transport, ordinary message, automated selection, approval,
//! replay or reconciliation. A reservation is not evidence of delivery.
use crate::{
    Account, Credentials, Error, Id, Message, Provider, Result, Snapshot, Store,
    active_route::RouteUse,
    dot_option_inspect::{OptionInspectReview, option_inspect_candidate},
    dot_option_picker::{ObservedSelection, PassiveOptionPicker, current_direct_picker},
    room_dispatch_fence::{dot_alias, pending_account_without_option, require_direct_write_idle},
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, io::Write};
use zeroize::Zeroizing;

pub const MAX_OPTION_ATTEMPTS: usize = 4096;
pub const MAX_OPTION_JOURNAL_BYTES: usize = 2 * 1024 * 1024;

fn hash<T: Serialize>(value: &T) -> Result<String> {
    let bytes = serde_json::to_vec(value).map_err(|_| Error::Local)?;
    Ok(ring::digest::digest(&ring::digest::SHA256, &bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}
fn valid_hash(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OptionSendState {
    Claimed,
    Unknown,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    request: Id,
    account: Id,
    target: Id,
    lifecycle: Option<Id>,
    room_question: String,
    profile_question: String,
    route_sha256: String,
    row_sha256: String,
    definition_sha256: String,
    selected: u8,
    native_created_ns: u64,
    claimed_at_ms: u64,
    state: OptionSendState,
}

fn identities(account: &Account, row: &Message) -> Result<(String, String)> {
    let room = account.remote_room.as_deref().ok_or(Error::Conflict)?;
    let profile = account.remote_profile.as_deref().ok_or(Error::Conflict)?;
    let remote = row.remote_id.as_deref().ok_or(Error::Conflict)?;
    if account.provider != Provider::Dot
        || ![room, profile, remote]
            .into_iter()
            .all(crate::dot::valid_id)
    {
        return Err(Error::Conflict);
    }
    // Neither local UUID, workspace, revision, label nor selection changes
    // these reservations. Room OR profile aliases fail closed.
    Ok((
        hash(&("conclave.option-room-question.v1", room, remote))?,
        hash(&("conclave.option-profile-question.v1", profile, remote))?,
    ))
}

fn choice<'a>(
    state: &'a Snapshot,
    account: &Account,
    row: Id,
    selected: u8,
) -> Result<(&'a Message, &'a [String], &'a str)> {
    let Some(PassiveOptionPicker::Observed {
        labels,
        selection: ObservedSelection::NoSelectionObserved,
    }) = current_direct_picker(state, account.id, row)
    else {
        return Err(Error::Conflict);
    };
    let message = state
        .messages(account.id)
        .iter()
        .find(|m| m.id == row)
        .ok_or(Error::NotFound)?;
    if !option_inspect_candidate(account, message)
        || message
            .dot_observation
            .as_ref()
            .is_none_or(|o| o.unsupported_widget_entries.is_some_and(|count| count != 0))
    {
        return Err(Error::Conflict);
    }
    let literal = labels
        .get(usize::from(selected))
        .ok_or(Error::Invalid("option index"))?;
    Ok((message, labels, literal))
}

impl Record {
    fn capture(
        state: &Snapshot,
        account: &Account,
        target: Id,
        selected: u8,
        request: Id,
        now: u64,
    ) -> Result<Self> {
        let (row, labels, literal) = choice(state, account, target, selected)?;
        let (room_question, profile_question) = identities(account, row)?;
        let room = account.remote_room.as_deref().ok_or(Error::Conflict)?;
        let native_created_ns =
            crate::dot_observation::verified_created_at_ns(row, room).ok_or(Error::Conflict)?;
        let record = Self {
            request,
            account: account.id,
            target,
            lifecycle: state.account_lifecycle_revision(account.id)?,
            room_question,
            profile_question,
            route_sha256: hash(&("conclave.option-route.v1", account))?,
            row_sha256: hash(&("conclave.option-row.v1", row))?,
            definition_sha256: hash(&(
                "conclave.option-definition.v1",
                &row.text,
                labels,
                selected,
                literal,
                native_created_ns,
            ))?,
            selected,
            native_created_ns,
            claimed_at_ms: now,
            state: OptionSendState::Claimed,
        };
        record.validate()?;
        Ok(record)
    }
    fn validate(&self) -> Result<()> {
        if self.request.is_nil()
            || self.account.is_nil()
            || self.target.is_nil()
            || self.request == self.target
            || self.lifecycle.is_some_and(|id| id.is_nil())
            || usize::from(self.selected) >= crate::dot_elicitation::MAX_CHOICES
            || self.native_created_ns < 1_000_000
            || self.claimed_at_ms == 0
            || ![
                &self.room_question,
                &self.profile_question,
                &self.route_sha256,
                &self.row_sha256,
                &self.definition_sha256,
            ]
            .into_iter()
            .all(|s| valid_hash(s))
        {
            return Err(Error::Conflict);
        }
        Ok(())
    }
    fn matches_current(&self, state: &Snapshot) -> bool {
        let Ok(active) = state.active_account(self.account, RouteUse::Direct) else {
            return false;
        };
        let account = active.account();
        !state.accounts.iter().any(|other| dot_alias(account, other))
            && Self::capture(
                state,
                account,
                self.target,
                self.selected,
                self.request,
                self.claimed_at_ms,
            )
            .is_ok_and(|current| current == *self)
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OptionSendJournal {
    records: Vec<Record>,
}
impl std::fmt::Debug for OptionSendJournal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OptionSendJournal")
            .field("records", &self.records.len())
            .finish()
    }
}
struct ByteCap(usize);
impl Write for ByteCap {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 = self
            .0
            .checked_add(bytes.len())
            .filter(|n| *n <= MAX_OPTION_JOURNAL_BYTES)
            .ok_or_else(|| std::io::Error::other("option journal size limit"))?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
impl OptionSendJournal {
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }
    pub fn len(&self) -> usize {
        self.records.len()
    }
    pub fn active_account(&self, account: Id) -> bool {
        self.records
            .iter()
            .any(|r| r.account == account && r.state == OptionSendState::Claimed)
    }
    pub(crate) fn has_account(&self, account: Id) -> bool {
        self.records.iter().any(|r| r.account == account)
    }
    pub(crate) fn contains_request(&self, request: Id) -> bool {
        self.records.iter().any(|r| r.request == request)
    }
    fn reserved(&self, room: &str, profile: &str) -> bool {
        self.records
            .iter()
            .any(|r| r.room_question == room || r.profile_question == profile)
    }
    /// A historical attempt is local evidence only; never interpreted as
    /// a selected option, a provider reply or eligibility to send again.
    pub fn recorded_state(&self, account: &Account, row: &Message) -> Option<OptionSendState> {
        let (room, profile) = identities(account, row).ok()?;
        let mut records = self
            .records
            .iter()
            .filter(|r| r.room_question == room || r.profile_question == profile);
        let first = records.next()?;
        Some(if records.next().is_some() {
            OptionSendState::Unknown
        } else {
            first.state
        })
    }
    fn reserve(&mut self, record: Record) -> Result<()> {
        if self.records.len() >= MAX_OPTION_ATTEMPTS {
            return Err(Error::Limit);
        }
        if self.reserved(&record.room_question, &record.profile_question)
            || self.contains_request(record.request)
        {
            return Err(Error::Conflict);
        }
        self.records.push(record);
        Ok(())
    }
    pub(crate) fn recover_after_restart(&mut self) {
        for r in &mut self.records {
            if r.state == OptionSendState::Claimed {
                r.state = OptionSendState::Unknown;
            }
        }
    }
    fn validate_shape(&self) -> Result<()> {
        if self.records.is_empty() {
            return Ok(());
        }
        if self.records.len() > MAX_OPTION_ATTEMPTS {
            return Err(Error::Limit);
        }
        serde_json::to_writer_pretty(ByteCap(0), self).map_err(|_| Error::Limit)?;
        let mut requests = BTreeSet::new();
        let mut rooms = BTreeSet::new();
        let mut profiles = BTreeSet::new();
        let mut active = BTreeSet::new();
        for record in &self.records {
            record.validate()?;
            if !requests.insert(record.request)
                || !rooms.insert(&record.room_question)
                || !profiles.insert(&record.profile_question)
                || (record.state == OptionSendState::Claimed && !active.insert(record.account))
            {
                return Err(Error::Conflict);
            }
        }
        Ok(())
    }

    /// Every metadata save checks the actual prior journal under the Store
    /// commit lock. Only the special claim transaction may append a record;
    /// no old attempt can be removed, reordered, rewritten or rearmed.
    pub(crate) fn require_successor(&self, next: &Self, append: bool) -> Result<()> {
        self.validate_shape()?;
        if next.len() != self.len() + usize::from(append) {
            return Err(Error::Conflict);
        }
        for (prior, current) in self.records.iter().zip(&next.records) {
            if prior == current {
                continue;
            }
            if prior.state != OptionSendState::Claimed || current.state != OptionSendState::Unknown
            {
                return Err(Error::Conflict);
            }
            let mut recovered = prior.clone();
            recovered.state = OptionSendState::Unknown;
            if recovered != *current {
                return Err(Error::Conflict);
            }
        }
        if append
            && next
                .records
                .last()
                .is_none_or(|r| r.state != OptionSendState::Claimed)
        {
            return Err(Error::Conflict);
        }
        Ok(())
    }

    pub(crate) fn validate_for_snapshot(&self, state: &Snapshot) -> Result<()> {
        if self.records.is_empty() {
            return Ok(());
        }
        self.validate_shape()?;
        let mut requests = BTreeSet::new();
        for record in &self.records {
            if state.account(record.account)?.provider != Provider::Dot {
                return Err(Error::Conflict);
            }
            requests.insert(record.request);
            if record.state == OptionSendState::Claimed
                && (!record.matches_current(state)
                    || pending_account_without_option(state, record.account))
            {
                return Err(Error::Conflict);
            }
        }
        // The reservation is never a local Message or generic reply request.
        if state
            .conversations
            .values()
            .chain(state.saved_sessions.values())
            .flat_map(|c| &c.messages)
            .chain(state.rooms.iter().flat_map(|r| &r.messages))
            .any(|m| requests.contains(&m.id))
        {
            return Err(Error::Conflict);
        }
        Ok(())
    }
}

/// Immutable explicit local choice, with the same exact current row and
/// credential fence as the read-only inspector. No preselected index.
pub struct OptionSendReview {
    inspect: OptionInspectReview,
    selected: u8,
    literal: String,
}
impl OptionSendReview {
    pub fn prepare(
        state: &Snapshot,
        credentials: &Credentials,
        account: Id,
        target: Id,
        selected: u8,
    ) -> Result<Self> {
        require_direct_write_idle(state, account)?;
        let active = state.active_account(account, RouteUse::Direct)?;
        let a = active.account();
        if state.accounts.iter().any(|other| dot_alias(a, other)) {
            return Err(Error::Conflict);
        }
        let inspect = OptionInspectReview::prepare(state, credentials, account, target)?;
        let (row, _, literal) = choice(state, a, target, selected)?;
        if state.option_send_journal.len() >= MAX_OPTION_ATTEMPTS {
            return Err(Error::Limit);
        }
        if state.option_send_journal.recorded_state(a, row).is_some() {
            return Err(Error::Conflict);
        }
        Ok(Self {
            inspect,
            selected,
            literal: literal.to_owned(),
        })
    }
    pub fn id(&self) -> Id {
        self.inspect.id()
    }
    pub fn literal(&self) -> &str {
        &self.literal
    }
    pub fn selected(&self) -> u8 {
        self.selected
    }
    fn current(&self, state: &Snapshot, credentials: &Credentials) -> bool {
        self.inspect.matches_current(state, credentials)
            && state
                .account(self.inspect.account_id())
                .is_ok_and(|account| {
                    !state.accounts.iter().any(|other| dot_alias(account, other))
                        && choice(state, account, self.inspect.message_id(), self.selected)
                            .is_ok_and(|(_, _, literal)| literal == self.literal)
                })
    }
}

/// Opaque, consumed local durable reservation. Not a transport capability;
/// only a future separately reviewed transport implementation may use it.
pub struct OptionSendClaim {
    review: OptionSendReview,
    record: Record,
    credential: Zeroizing<String>,
    store: Id,
}
impl OptionSendClaim {
    pub fn request_id(&self) -> Id {
        self.record.request
    }
    pub fn matches_current(&self, state: &Snapshot, credentials: &Credentials) -> bool {
        state
            .option_send_journal
            .records
            .iter()
            .any(|r| r == &self.record)
            && self.record.matches_current(state)
            && self.review.current(state, credentials)
            && credentials
                .get(self.record.account)
                .is_some_and(|s| s.as_str() == self.credential.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OptionSendCompletion {
    pub state: OptionSendState,
    /// Local scope equality only, never a provider acknowledgment.
    pub current_scope: bool,
}

impl Store {
    /// Durably reserve exactly one reviewed literal choice. No transport
    /// happens in this phase. The caller owns all current worker leases.
    pub fn claim_option_selection(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        review: OptionSendReview,
        expected: Id,
        explicit: bool,
        blocked: &BTreeSet<Id>,
    ) -> Result<OptionSendClaim> {
        let id = review.inspect.account_id();
        if !explicit
            || expected != review.id()
            || blocked.contains(&id)
            || !review.current(state, credentials)
        {
            return Err(Error::Conflict);
        }
        require_direct_write_idle(state, id)?;
        let account = state.active_account(id, RouteUse::Direct)?.account();
        let credential = credentials.get(id).ok_or(Error::MissingCredential)?;
        crate::dot_room_proof::check_account_hint(account, &credential)?;
        let record = Record::capture(
            state,
            account,
            review.inspect.message_id(),
            review.selected,
            Id::new_v4(),
            crate::now_ms(),
        )?;
        let mut next = state.clone();
        next.option_send_journal.reserve(record.clone())?;
        let store = self.option_claim_store_identity()?;
        self.save_option_claim(state, &next)?;
        *state = next;
        Ok(OptionSendClaim {
            review,
            record,
            credential,
            store,
        })
    }
    /// Retire only this exact reservation, even if its local scope is stale.
    /// No successful receipt can be manufactured by a local caller.
    pub fn finish_option_selection_unknown(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        claim: OptionSendClaim,
    ) -> Result<OptionSendCompletion> {
        if self.option_claim_store_identity()? != claim.store {
            return Err(Error::Conflict);
        }
        let current_scope = claim.matches_current(state, credentials);
        let mut next = state.clone();
        let record = next
            .option_send_journal
            .records
            .iter_mut()
            .find(|record| **record == claim.record)
            .ok_or(Error::Conflict)?;
        if record.state != OptionSendState::Claimed {
            return Err(Error::Conflict);
        }
        record.state = OptionSendState::Unknown;
        self.save_option_finish(state, &next)?;
        *state = next;
        Ok(OptionSendCompletion {
            state: OptionSendState::Unknown,
            current_scope,
        })
    }
}
