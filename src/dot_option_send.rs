//! Durable one-shot reservation and consumed transport for an explicitly
//! chosen native Dot option. No ordinary message, automated selection,
//! approval, replay or reconciliation. A reservation is not delivery evidence.
use crate::{
    Account, Credentials, Error, Id, Message, Provider, Result, Snapshot, Store,
    active_route::RouteUse,
    dot_option_inspect::{OptionInspectReview, option_inspect_candidate},
    dot_option_picker::{ObservedSelection, PassiveOptionPicker, current_direct_picker},
    room_dispatch_fence::{dot_alias, pending_account_without_option, require_direct_write_idle},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    io::Write,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use zeroize::Zeroizing;

pub const MAX_OPTION_ATTEMPTS: usize = 4096;
pub const MAX_OPTION_JOURNAL_BYTES: usize = 2 * 1024 * 1024;

mod cards;
pub use cards::{DirectOptionCards, OptionSendCardState, direct_option_cards};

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
    if !cards::candidate(account, message) {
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
    pub(crate) fn state_for_request(&self, request: Id) -> Option<OptionSendState> {
        self.records
            .iter()
            .find(|r| r.request == request)
            .map(|r| r.state)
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
        // Durable worker admission relies on the Linux directory/lock
        // identity checks; do not reserve a choice on unsupported hosts.
        if !cfg!(target_os = "linux") {
            return Err(Error::Unsupported);
        }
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

/// Opaque local durable reservation. Only admission to the exact locked
/// workspace can confer a consumed transport capability.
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
    pub(crate) fn belongs_to_store(&self, store: Id) -> bool {
        self.store == store
    }
    pub(crate) fn matches_persisted_journal(&self, journal: &OptionSendJournal) -> bool {
        self.record.state == OptionSendState::Claimed
            && journal.records.iter().any(|record| record == &self.record)
    }
    pub(crate) fn matches_persisted_snapshot(&self, state: &Snapshot) -> bool {
        self.matches_persisted_journal(&state.option_send_journal)
            && self.record.matches_current(state)
            && !pending_account_without_option(state, self.record.account)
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

/// Consumed, one-shot worker admission for the same local durable claim.
/// The private Store mirror keeps the workspace lock alive and fences
/// recovery until the lease is retired.
pub struct OptionSendAdmission {
    claim: OptionSendClaim,
    worker: crate::store::OptionWorkerLease,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum OptionTransportObservation {
    Receipt,
    Challenge,
    Unconfirmed,
}
impl OptionTransportObservation {
    fn from_result(result: Result<()>) -> Self {
        match result {
            Ok(()) => Self::Receipt,
            Err(Error::DotChallenge) => Self::Challenge,
            Err(_) => Self::Unconfirmed,
        }
    }
}

impl OptionSendAdmission {
    pub fn request_id(&self) -> Id {
        self.claim.request_id()
    }

    /// Recheck actual durable claim and lease, not just a retained local
    /// Snapshot. The caller still owns its local UI/credential cancellation
    /// guard. This is not a provider request or receipt.
    pub fn check_durable(&self) -> Result<()> {
        self.worker.check_durable(&self.claim)
    }

    /// Consume the sole admitted lease. Every failure and cancellation
    /// returns an opaque completion owning that same reservation. No retry.
    pub fn send(self, cancel: Arc<AtomicBool>) -> OptionSendTransportCompletion {
        let observation = {
            let request = OptionTransportRequest {
                admission: &self,
                cancel: &cancel,
            };
            OptionTransportObservation::from_result(crate::dot::send_option_selection(&request))
        };
        OptionSendTransportCompletion {
            admission: self,
            cancel,
            observation,
        }
    }

    /// Test-only exact synthetic origin. Missing/invalid root never falls
    /// back to a production call, even when cancellation is not signalled.
    #[cfg(any(test, feature = "desktop-smoke"))]
    #[doc(hidden)]
    pub fn send_for_desktop_fixture(
        self,
        root: Option<url::Url>,
        cancel: Arc<AtomicBool>,
    ) -> OptionSendTransportCompletion {
        let observation = {
            let request = OptionTransportRequest {
                admission: &self,
                cancel: &cancel,
            };
            root.map_or(OptionTransportObservation::Unconfirmed, |root| {
                OptionTransportObservation::from_result(crate::dot::send_option_selection_fixture(
                    &request, root,
                ))
            })
        };
        OptionSendTransportCompletion {
            admission: self,
            cancel,
            observation,
        }
    }
}

/// Private construction from a previously consumed, exact durable lease.
/// No other review, generic adapter or local Message can mint this request.
pub(crate) struct OptionTransportRequest<'a> {
    admission: &'a OptionSendAdmission,
    cancel: &'a AtomicBool,
}
impl OptionTransportRequest<'_> {
    pub(crate) fn account(&self) -> &Account {
        self.admission.claim.review.inspect.transport_target().0
    }
    pub(crate) fn row(&self) -> &Message {
        self.admission.claim.review.inspect.transport_target().1
    }
    pub(crate) fn secret(&self) -> &str {
        &self.admission.claim.credential
    }
    pub(crate) fn request_id(&self) -> Id {
        self.admission.request_id()
    }
    pub(crate) fn index(&self) -> u8 {
        self.admission.claim.review.selected
    }
    pub(crate) fn literal(&self) -> &str {
        &self.admission.claim.review.literal
    }
    pub(crate) fn guard(&self) -> Result<()> {
        if self.cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        self.admission.check_durable()?;
        crate::dot_room_proof::check_account_hint(self.account(), self.secret())?;
        if self.cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        Ok(())
    }
}

/// No public receipt or replayable admission until the precise Store lease
/// is retired. The correlation observation is session-only, not answered.
pub struct OptionSendTransportCompletion {
    admission: OptionSendAdmission,
    cancel: Arc<AtomicBool>,
    observation: OptionTransportObservation,
}
impl OptionSendTransportCompletion {
    pub fn account_id(&self) -> Id {
        self.admission.claim.record.account
    }
    pub fn request_id(&self) -> Id {
        self.admission.request_id()
    }

    /// Current in-memory challenge evidence for the captured UI worker before
    /// retirement. The actual transport guard verified the durable lease
    /// after the response; the registered nonce, current claim and same
    /// uncancelled UI lease must still match. This is not a durable report.
    /// The caller must also verify its original WorkerRoutePin and UI scope.
    pub fn current_dot_challenge_account(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        live_cancel: Option<&Arc<AtomicBool>>,
    ) -> Option<Id> {
        (self.observation == OptionTransportObservation::Challenge
            && live_cancel.is_some_and(|current| Arc::ptr_eq(current, &self.cancel))
            && !self.cancel.load(Ordering::Acquire)
            && self.admission.claim.matches_current(state, credentials)
            && self
                .admission
                .worker
                .check_current_admission(&self.admission.claim)
                .is_ok())
        .then_some(self.account_id())
    }
}
pub struct OptionSendTransportResult {
    pub completion: OptionSendCompletion,
    receipt: bool,
    challenge_account: Option<Id>,
}
impl OptionSendTransportResult {
    /// Only an exact correlated request echo on the same live UI scope;
    /// durable attempt remains Unknown and the question is not confirmed.
    pub fn receipt_observed(&self) -> bool {
        self.receipt
    }

    /// Exact current challenge and its same-account future pause were
    /// committed with the Unknown reservation. Never an answer receipt.
    pub fn challenge_account(&self) -> Option<Id> {
        self.challenge_account
    }
}

fn unknown_successor(state: &Snapshot, claim: &OptionSendClaim) -> Result<Snapshot> {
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
    Ok(next)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OptionSendCompletion {
    pub state: OptionSendState,
    /// Local scope equality only, never a provider acknowledgment.
    pub current_scope: bool,
}

impl Store {
    /// Retire the exact admitted lease even after cancellation or stale UI
    /// scope. No successful state is added to the durable journal. Expose
    /// the coarse session-only echo only after successful atomic retirement,
    /// exact current claim and the original live uncancelled UI lease.
    pub fn finish_option_transport(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        transport: OptionSendTransportCompletion,
        live_cancel: Option<&Arc<AtomicBool>>,
    ) -> Result<OptionSendTransportResult> {
        let challenge_account =
            transport.current_dot_challenge_account(state, credentials, live_cancel);
        let OptionSendTransportCompletion {
            admission,
            cancel,
            observation,
        } = transport;
        let same = live_cancel.is_some_and(|current| Arc::ptr_eq(current, &cancel));
        let challenge_account = challenge_account.filter(|_| !cancel.load(Ordering::Acquire));
        let completion = self.finish_admitted_option_selection(
            state,
            credentials,
            admission,
            challenge_account.is_some(),
        )?;
        let receipt = observation == OptionTransportObservation::Receipt
            && same
            && completion.current_scope
            && !cancel.load(Ordering::Acquire);
        Ok(OptionSendTransportResult {
            completion,
            receipt,
            challenge_account: challenge_account.filter(|_| completion.current_scope),
        })
    }

    /// Durably reserve exactly one reviewed literal choice. No transport
    /// happens during reservation. The caller owns all current worker leases.
    pub fn claim_option_selection(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        review: OptionSendReview,
        expected: Id,
        explicit: bool,
        blocked: &BTreeSet<Id>,
    ) -> Result<OptionSendClaim> {
        if !cfg!(target_os = "linux") {
            return Err(Error::Unsupported);
        }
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
    /// Consume exactly one local claim and register its durable worker
    /// lease. No remote access at admission; send consumes the result.
    /// The caller supplies current in-memory conflicting worker leases.
    pub fn admit_option_selection(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        claim: OptionSendClaim,
        blocked: &BTreeSet<Id>,
    ) -> Result<OptionSendAdmission> {
        if blocked.contains(&claim.record.account)
            || !claim.matches_current(state, credentials)
            || !claim.belongs_to_store(self.option_claim_store_identity()?)
        {
            return Err(Error::Conflict);
        }
        let worker = self.register_option_worker(state, &claim)?;
        Ok(OptionSendAdmission { claim, worker })
    }

    /// Consume the admitted lease and retire exactly its durable claim as
    /// Unknown. The special Store transition is atomic with lease retirement;
    /// failure leaves the durable reservation for conservative recovery.
    pub fn finish_admitted_option_selection_unknown(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        admission: OptionSendAdmission,
    ) -> Result<OptionSendCompletion> {
        self.finish_admitted_option_selection(state, credentials, admission, false)
    }

    fn finish_admitted_option_selection(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        admission: OptionSendAdmission,
        pause_current_challenge: bool,
    ) -> Result<OptionSendCompletion> {
        let current_scope = admission.claim.matches_current(state, credentials);
        let mut next = unknown_successor(state, &admission.claim)?;
        if pause_current_challenge && current_scope {
            let account = admission.claim.review.inspect.transport_target().0;
            next.pause_enabled_dot_schedules(account);
        }
        self.finish_option_worker(state, &next, &admission.worker)?;
        *state = next;
        Ok(OptionSendCompletion {
            state: OptionSendState::Unknown,
            current_scope,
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
        let next = unknown_successor(state, &claim)?;
        self.save_option_finish(state, &next)?;
        *state = next;
        Ok(OptionSendCompletion {
            state: OptionSendState::Unknown,
            current_scope,
        })
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use crate::{Delivery, Role};
    use serde_json::{Value, json};

    fn row(account: &Account, remote: &str, date: &str, options: &[&str]) -> Message {
        let proof = crate::dot_room_proof::live_fixture(account);
        crate::dot::verified_live_message(
            &proof,
            &json!({
                "id": remote, "room_id":account.remote_room,
                "account_id":account.dot_account_id, "account_user_id":"fixture-dot-member",
                "created_at":date, "updated_at":"2026-01-01T00:00:09Z",
                "content":{"text":"Literal private question"},
                "message_metadata":{"option_picker":{"options":options,"selected":null}}
            }),
        )
        .unwrap()
    }
    fn fixture() -> (Snapshot, Credentials, Account, Id) {
        let mut account =
            Account::new("Fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        account.remote_profile = Some("fixture-private-profile".into());
        account.remote_room = Some("fixture-private-room".into());
        account.dot_account_id = Some("fixture-private-workspace".into());
        let mut state = Snapshot::default();
        state.add_account(account.clone()).unwrap();
        let message = row(
            &account,
            "fixture-private-question",
            "2026-01-01T00:00:00Z",
            &["Alpha", "Literal option beta"],
        );
        let id = state.append(account.id, message).unwrap();
        let mut credentials = Credentials::default();
        credentials
            .set(account.id, "synthetic-private-choice-token".into())
            .unwrap();
        state.validate().unwrap();
        (state, credentials, account, id)
    }
    fn review(state: &Snapshot, creds: &Credentials, account: Id, row: Id) -> OptionSendReview {
        OptionSendReview::prepare(state, creds, account, row, 1).unwrap()
    }
    fn claim(
        store: &Store,
        state: &mut Snapshot,
        creds: &Credentials,
        account: Id,
        row: Id,
    ) -> OptionSendClaim {
        let r = review(state, creds, account, row);
        let nonce = r.id();
        store
            .claim_option_selection(state, creds, r, nonce, true, &BTreeSet::new())
            .unwrap()
    }
    fn bytes(state: &Snapshot) -> Vec<u8> {
        serde_json::to_vec(state).unwrap()
    }

    #[test]
    fn explicit_literal_review_local_claim_restart_and_no_fake_message() {
        let (mut state, creds, account, id) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        store.save(&state).unwrap();
        let original = bytes(&state);
        assert!(!String::from_utf8_lossy(&original).contains("option_send_journal"));
        assert!(OptionSendReview::prepare(&state, &creds, account.id, id, 2).is_err());
        for (explicit, wrong_nonce, blocked) in [
            (false, false, false),
            (true, true, false),
            (true, false, true),
        ] {
            let r = review(&state, &creds, account.id, id);
            assert_eq!(r.literal(), "Literal option beta");
            assert_eq!(r.selected(), 1);
            let nonce = if wrong_nonce { Id::new_v4() } else { r.id() };
            let leases = if blocked {
                BTreeSet::from([account.id])
            } else {
                BTreeSet::new()
            };
            assert!(
                store
                    .claim_option_selection(&mut state, &creds, r, nonce, explicit, &leases)
                    .is_err()
            );
            assert_eq!(bytes(&state), original);
        }
        let r = review(&state, &creds, account.id, id);
        let nonce = r.id();
        assert!(
            Store::new(path.clone())
                .claim_option_selection(&mut state, &creds, r, nonce, true, &BTreeSet::new())
                .is_err()
        );
        assert_eq!(bytes(&state), original);
        let old_messages = state.messages(account.id).to_vec();
        let c = claim(&store, &mut state, &creds, account.id, id);
        assert!(c.matches_current(&state, &creds));
        assert_eq!(state.messages(account.id), old_messages);
        assert!(state.option_send_journal.active_account(account.id));
        assert!(
            crate::account_lifecycle::LifecycleReview::prepare(
                &state,
                &creds,
                account.id,
                crate::account_lifecycle::LifecycleState::Archived,
                &BTreeSet::new()
            )
            .is_err()
        );
        let disk: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let journal = serde_json::to_string(&disk["option_send_journal"]).unwrap();
        for secret in [
            "Literal private question",
            "Literal option beta",
            "fixture-private-room",
            "fixture-private-profile",
            "fixture-private-workspace",
            "fixture-private-question",
            "synthetic-private-choice-token",
        ] {
            assert!(!journal.contains(secret));
        }
        assert!(journal.contains("claimed"));
        assert!(OptionSendReview::prepare(&state, &creds, account.id, id, 0).is_err());
        drop(c);
        drop(store);
        let store = Store::new(path).lock().unwrap();
        let loaded = store.load().unwrap();
        assert_eq!(loaded.messages(account.id), old_messages);
        assert!(!loaded.option_send_journal.active_account(account.id));
        assert_eq!(
            loaded
                .option_send_journal
                .recorded_state(&account, &old_messages[0]),
            Some(OptionSendState::Unknown)
        );
        store.save(&loaded).unwrap();
        assert!(OptionSendReview::prepare(&loaded, &creds, account.id, id, 1).is_err());
    }

    #[test]
    fn monotonic_store_rejects_stale_save_claim_and_terminal_regression() {
        let (mut state, creds, account, id) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(&state).unwrap();
        let mut forged = state.clone();
        let record =
            Record::capture(&state, &account, id, 0, Id::new_v4(), crate::now_ms()).unwrap();
        forged.option_send_journal.reserve(record).unwrap();
        forged.validate().unwrap();
        assert!(store.save(&forged).is_err()); // ordinary save cannot mint a claim
        let mut stale = state.clone();
        let old_review = review(&stale, &creds, account.id, id);
        let nonce = old_review.id();
        let c = claim(&store, &mut state, &creds, account.id, id);
        let durable = std::fs::read(store.path()).unwrap();
        assert!(store.save(&stale).is_err());
        assert!(
            store
                .claim_option_selection(
                    &mut stale,
                    &creds,
                    old_review,
                    nonce,
                    true,
                    &BTreeSet::new()
                )
                .is_err()
        );
        assert_eq!(std::fs::read(store.path()).unwrap(), durable);
        let claimed = state.clone();
        let completion = store
            .finish_option_selection_unknown(&mut state, &creds, c)
            .unwrap();
        assert!(completion.current_scope);
        assert_eq!(completion.state, OptionSendState::Unknown);
        assert!(store.save(&claimed).is_err());
        let mut rewritten = state.clone();
        rewritten.option_send_journal.records[0].definition_sha256 = "f".repeat(64);
        assert!(store.save(&rewritten).is_err());
        let mut erased = state.clone();
        erased.option_send_journal = OptionSendJournal::default();
        assert!(store.save(&erased).is_err());
        store.save(&state).unwrap();
    }

    #[test]
    fn stale_workspace_claim_and_completion_compare_actual_prior_and_exact_store() {
        let (mut state, creds, account, id) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(&state).unwrap();
        let mut stale = state.clone();
        let r = review(&stale, &creds, account.id, id);
        let nonce = r.id();
        let unrelated =
            Account::new("Unrelated", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        state.add_account(unrelated).unwrap();
        store.save(&state).unwrap();
        assert!(
            store
                .claim_option_selection(&mut stale, &creds, r, nonce, true, &BTreeSet::new())
                .is_err()
        );
        let c = claim(&store, &mut state, &creds, account.id, id);
        let mut stale = state.clone();
        state
            .add_account(
                Account::new("Another", Provider::Dot, Provider::Dot.default_url(), "").unwrap(),
            )
            .unwrap();
        store.save(&state).unwrap();
        let durable = std::fs::read(store.path()).unwrap();
        assert!(
            store
                .finish_option_selection_unknown(&mut stale, &creds, c)
                .is_err()
        );
        assert_eq!(std::fs::read(store.path()).unwrap(), durable);
        let recovered = store.load().unwrap();
        assert_eq!(recovered.accounts.len(), state.accounts.len());
        assert_eq!(
            recovered.option_send_journal.records[0].state,
            OptionSendState::Unknown
        );
        store.save(&recovered).unwrap();

        // A different workspace/Store cannot retire this claim.
        let (mut state, creds, account, id) = fixture();
        let other = Store::new(dir.path().join("other.json")).lock().unwrap();
        let third = Store::new(dir.path().join("third.json")).lock().unwrap();
        let c = claim(&other, &mut state, &creds, account.id, id);
        assert!(
            third
                .finish_option_selection_unknown(&mut state, &creds, c)
                .is_err()
        );
        assert!(state.option_send_journal.active_account(account.id));
        assert!(!third.path().exists());
    }

    #[test]
    fn same_store_recovery_does_not_revive_live_in_memory_claim() {
        let (mut state, creds, account, id) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let c = claim(&store, &mut state, &creds, account.id, id);
        let recovered = store.load().unwrap();
        store.save(&recovered).unwrap();
        let durable = std::fs::read(store.path()).unwrap();
        // This old memory clone still has its own Claimed record, but the
        // exact disk CAS vetoes its completion and any resurrection.
        assert!(c.matches_current(&state, &creds));
        assert!(
            store
                .finish_option_selection_unknown(&mut state, &creds, c)
                .is_err()
        );
        assert!(store.save(&state).is_err());
        assert!(OptionSendReview::prepare(&recovered, &creds, account.id, id, 0).is_err());
        assert_eq!(std::fs::read(store.path()).unwrap(), durable);
    }

    #[test]
    fn same_store_concurrent_stale_claims_are_serialized() {
        let (state, creds, account, id) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(&state).unwrap();
        let barrier = std::sync::Barrier::new(2);
        let outcomes = std::thread::scope(|scope| {
            let run = || {
                let mut clone = state.clone();
                let r = review(&clone, &creds, account.id, id);
                let nonce = r.id();
                barrier.wait();
                store
                    .claim_option_selection(&mut clone, &creds, r, nonce, true, &BTreeSet::new())
                    .is_ok()
            };
            let a = scope.spawn(run);
            let b = scope.spawn(run);
            [a.join().unwrap(), b.join().unwrap()]
        });
        assert_eq!(outcomes.into_iter().filter(|x| *x).count(), 1);
        let loaded = store.load().unwrap();
        assert_eq!(loaded.option_send_journal.len(), 1);
        assert_eq!(
            loaded.option_send_journal.records[0].state,
            OptionSendState::Unknown
        );
    }

    #[test]
    fn active_fences_and_stale_credential_completion() {
        let (mut state, mut creds, account, id) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let schedule = crate::schedule::Schedule::new(
            account.clone(),
            "Fixture schedule",
            "Literal",
            1000,
            1,
            None,
        )
        .unwrap();
        let sid = schedule.id;
        state.schedules.push(schedule);
        store.save(&state).unwrap();
        let c = claim(&store, &mut state, &creds, account.id, id);
        assert!(crate::room_dispatch_fence::active_wire_claim(
            &state, account.id
        ));
        assert!(crate::room_dispatch_fence::require_direct_write_idle(&state, account.id).is_err());
        assert!(state.account_mut(account.id).is_err());
        assert!(
            state
                .switch_remote(account.id, account.remote_room.as_deref(), "other-room")
                .is_err()
        );
        assert!(
            state
                .append(
                    account.id,
                    Message::new(Role::User, "other".into(), None, Delivery::Sending).unwrap()
                )
                .is_err()
        );
        assert!(
            state
                .create_owned_room("Group", vec![account.id], crate::RoomMode::Manual)
                .is_err()
        );
        let mut alias = account.clone();
        alias.id = Id::new_v4();
        assert!(state.add_account(alias).is_err());
        assert!(
            crate::account_rename::AccountRenameReview::prepare(
                &state,
                account.id,
                "Changed",
                &BTreeSet::new()
            )
            .is_err()
        );
        assert!(
            crate::account_lifecycle::LifecycleReview::prepare(
                &state,
                &creds,
                account.id,
                crate::account_lifecycle::LifecycleState::Archived,
                &BTreeSet::new()
            )
            .is_err()
        );
        assert!(
            crate::dot_profile_switch::ProfileSwitchPlan::new(
                &state,
                account.id,
                "new-profile",
                None,
                &BTreeSet::new()
            )
            .is_err()
        );
        assert!(
            store
                .claim_native_turn(
                    &mut state,
                    crate::dot_native_commit::NativeClaimSpec {
                        account: &account,
                        thread: "fixture-thread",
                        mode: crate::dot_native_journal::NativeMode::ExistingThread,
                        model: "fixture-model",
                        effort: "high",
                        prompt: "Literal"
                    },
                    2000
                )
                .is_err()
        );
        let mut replacement = creds.clone();
        replacement
            .set(account.id, "other-fixture-token".into())
            .unwrap();
        assert!(
            store
                .replace_credentials_fenced(
                    &mut state,
                    &mut creds,
                    replacement,
                    std::slice::from_ref(&account),
                    &BTreeSet::new()
                )
                .is_err()
        );
        assert!(
            store
                .claim_due(&mut state, sid, 61_000, false, true)
                .unwrap()
                .is_none()
        );
        // A bypassed session-local change cannot make the receipt current.
        creds
            .set(account.id, "different-fixture-token".into())
            .unwrap();
        assert!(!c.matches_current(&state, &creds));
        let completion = store
            .finish_option_selection_unknown(&mut state, &creds, c)
            .unwrap();
        assert!(!completion.current_scope);
        assert_eq!(completion.state, OptionSendState::Unknown);
        assert!(!crate::room_dispatch_fence::active_wire_claim(
            &state, account.id
        ));
    }

    #[test]
    fn identity_reservation_survives_new_definition_date_uuid_workspace_profile_room_and_archive() {
        let (mut state, creds, account, id) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let c = claim(&store, &mut state, &creds, account.id, id);
        store
            .finish_option_selection_unknown(&mut state, &creds, c)
            .unwrap();
        use crate::account_lifecycle::{LifecycleReview, LifecycleState};
        for target in [LifecycleState::Archived, LifecycleState::Active] {
            let r = LifecycleReview::prepare(&state, &creds, account.id, target, &BTreeSet::new())
                .unwrap();
            let nonce = r.id();
            store
                .confirm_account_lifecycle(&mut state, &creds, r, nonce, &BTreeSet::new())
                .unwrap();
            assert!(OptionSendReview::prepare(&state, &creds, account.id, id, 0).is_err());
        }
        for (profile, room) in [
            ("new-profile", "fixture-private-room"),
            ("fixture-private-profile", "new-room"),
        ] {
            let current = state.account_mut(account.id).unwrap();
            current.remote_profile = Some(profile.into());
            current.remote_room = Some(room.into());
            current.dot_account_id = Some("new-workspace".into());
            let current = current.clone();
            let revised = row(
                &current,
                "fixture-private-question",
                "2026-01-01T00:00:04Z",
                &["New alpha", "New beta"],
            );
            let new_id = revised.id;
            state.conversations.get_mut(&account.id).unwrap().messages = vec![revised];
            store.save(&state).unwrap();
            assert!(OptionSendReview::prepare(&state, &creds, account.id, new_id, 0).is_err());
        }
        // A genuinely distinct question on the same current route can be reviewed.
        let current = state.account(account.id).unwrap().clone();
        let distinct = row(
            &current,
            "different-question",
            "2026-01-01T00:00:05Z",
            &["Alpha", "Beta"],
        );
        let new_id = state.append(account.id, distinct).unwrap();
        assert!(OptionSendReview::prepare(&state, &creds, account.id, new_id, 1).is_ok());
        assert_eq!(state.option_send_journal.len(), 1);
    }

    #[test]
    fn shape_bounds_corruption_and_generic_history_never_reconcile_option() {
        let (mut state, creds, account, id) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let c = claim(&store, &mut state, &creds, account.id, id);
        let request = c.request_id();
        let proof = crate::dot_room_proof::live_fixture(&account);
        let mut raw = json!({"id":"fixture-human-reply","room_id":account.remote_room,
            "account_user_id":"fixture-human","created_at":"2026-01-01T00:00:10Z",
            "request_id":request.to_string(),"reply_to":{"message_id":"fixture-private-question"},
            "content":{"text":"Literal option beta","attachments":[]}});
        let message = crate::dot::verified_live_message(&proof, &raw).unwrap();
        assert!(
            crate::dot_reply_send::ReplyHistoryEvidence::from_verified_row(
                &raw,
                "fixture-private-room",
                &message
            )
            .is_some()
        );
        raw["message_metadata"] = json!({"option_picker":{"selection":1}});
        let message = crate::dot::verified_live_message(&proof, &raw).unwrap();
        assert!(
            crate::dot_reply_send::ReplyHistoryEvidence::from_verified_row(
                &raw,
                "fixture-private-room",
                &message
            )
            .is_none()
        );
        store
            .finish_option_selection_unknown(&mut state, &creds, c)
            .unwrap();
        let mut duplicate = state.clone();
        duplicate
            .option_send_journal
            .records
            .push(duplicate.option_send_journal.records[0].clone());
        assert!(duplicate.validate().is_err());
        let mut collision = state.clone();
        let mut m = Message::new(Role::User, "Unrelated".into(), None, Delivery::Accepted).unwrap();
        m.id = request;
        collision.append(account.id, m).unwrap();
        assert!(collision.validate().is_err());
        let mut malformed = state.clone();
        malformed.option_send_journal.records[0].room_question = "invalid".into();
        assert!(malformed.validate().is_err());
        let record = state.option_send_journal.records[0].clone();
        let too_many = OptionSendJournal {
            records: vec![record.clone(); MAX_OPTION_ATTEMPTS + 1],
        };
        assert!(matches!(too_many.validate_shape(), Err(Error::Limit)));
        let too_large = OptionSendJournal {
            records: (0..MAX_OPTION_ATTEMPTS)
                .map(|i| {
                    let mut r = record.clone();
                    r.request = Id::new_v4();
                    r.room_question = format!("{i:064x}");
                    r.profile_question = format!("{i:064x}");
                    r
                })
                .collect(),
        };
        assert!(serde_json::to_vec_pretty(&too_large).unwrap().len() > MAX_OPTION_JOURNAL_BYTES);
        assert!(matches!(too_large.validate_shape(), Err(Error::Limit)));
        let malformed_raw =
            b"{\"option_send_journal\":{\"records\":[]},\"option_send_journal\":{\"records\":[]}}";
        std::fs::write(store.path(), malformed_raw).unwrap();
        assert!(store.save(&state).is_err());
        assert_eq!(std::fs::read(store.path()).unwrap(), malformed_raw);
    }
    /// Synthetic duplicate of private session state only to exercise the
    /// durable guard under concurrency. The public claim is non-cloneable.
    #[cfg(target_os = "linux")]
    fn duplicate_claim(
        state: &Snapshot,
        creds: &Credentials,
        claim: &OptionSendClaim,
    ) -> OptionSendClaim {
        OptionSendClaim {
            review: OptionSendReview {
                inspect: OptionInspectReview::prepare(
                    state,
                    creds,
                    claim.record.account,
                    claim.record.target,
                )
                .unwrap(),
                selected: claim.review.selected,
                literal: claim.review.literal.clone(),
            },
            record: claim.record.clone(),
            credential: creds.get(claim.record.account).unwrap(),
            store: claim.store,
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn admitted_option_blocks_recovery_and_allows_unrelated_exact_saves() {
        let (mut state, creds, account, id) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let c = claim(&store, &mut state, &creds, account.id, id);
        let request = c.request_id();
        let duplicate = duplicate_claim(&state, &creds, &c);
        let admitted = store
            .admit_option_selection(&state, &creds, c, &BTreeSet::new())
            .unwrap();
        assert_eq!(admitted.request_id(), request);
        admitted.check_durable().unwrap();
        let recovered = store.load().unwrap();
        assert_eq!(
            recovered.option_send_journal.state_for_request(request),
            Some(OptionSendState::Unknown)
        );
        let durable = std::fs::read(store.path()).unwrap();
        assert!(store.save(&recovered).is_err());
        assert!(
            store
                .finish_option_selection_unknown(&mut state, &creds, duplicate)
                .is_err()
        );
        assert_eq!(std::fs::read(store.path()).unwrap(), durable);
        assert_eq!(
            state.option_send_journal.state_for_request(request),
            Some(OptionSendState::Claimed)
        );
        state
            .add_account(
                Account::new("Unrelated", Provider::Dot, Provider::Dot.default_url(), "").unwrap(),
            )
            .unwrap();
        store.save(&state).unwrap();
        admitted.check_durable().unwrap();
        let completion = store
            .finish_admitted_option_selection_unknown(&mut state, &creds, admitted)
            .unwrap();
        assert!(completion.current_scope);
        assert_eq!(completion.state, OptionSendState::Unknown);
        assert_eq!(
            state.option_send_journal.state_for_request(request),
            Some(OptionSendState::Unknown)
        );
        store.save(&state).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn stale_or_recovered_claim_cannot_admit_and_wrong_store_fails() {
        let (mut state, creds, account, id) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let wrong = Store::new(dir.path().join("wrong.json")).lock().unwrap();
        let c = claim(&store, &mut state, &creds, account.id, id);
        let wrong_claim = duplicate_claim(&state, &creds, &c);
        assert!(
            wrong
                .admit_option_selection(&state, &creds, wrong_claim, &BTreeSet::new())
                .is_err()
        );
        assert!(!wrong.path().exists());
        let stale = state.clone();
        let stale_claim = duplicate_claim(&state, &creds, &c);
        state
            .add_account(
                Account::new("Other", Provider::Dot, Provider::Dot.default_url(), "").unwrap(),
            )
            .unwrap();
        store.save(&state).unwrap();
        assert!(stale_claim.matches_current(&stale, &creds));
        assert!(
            store
                .admit_option_selection(&stale, &creds, stale_claim, &BTreeSet::new())
                .is_err()
        );
        let recovered = store.load().unwrap();
        store.save(&recovered).unwrap();
        let durable = std::fs::read(store.path()).unwrap();
        assert!(c.matches_current(&state, &creds));
        assert!(
            store
                .admit_option_selection(&state, &creds, c, &BTreeSet::new())
                .is_err()
        );
        assert_eq!(std::fs::read(store.path()).unwrap(), durable);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn concurrent_admit_same_durable_request_only_once_and_retired_never_readmits() {
        let (mut state, creds, account, id) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let c = claim(&store, &mut state, &creds, account.id, id);
        let second = duplicate_claim(&state, &creds, &c);
        let after = duplicate_claim(&state, &creds, &c);
        let barrier = std::sync::Barrier::new(2);
        let (a, b) = std::thread::scope(|scope| {
            let first = scope.spawn(|| {
                barrier.wait();
                store.admit_option_selection(&state, &creds, c, &BTreeSet::new())
            });
            let second = scope.spawn(|| {
                barrier.wait();
                store.admit_option_selection(&state, &creds, second, &BTreeSet::new())
            });
            (first.join().unwrap(), second.join().unwrap())
        });
        let admitted = match (a, b) {
            (Ok(a), Err(_)) | (Err(_), Ok(a)) => a,
            _ => panic!("exactly one admission must succeed"),
        };
        admitted.check_durable().unwrap();
        // Drop retires the in-memory nonce, but makes no disk change.
        let before = std::fs::read(store.path()).unwrap();
        drop(admitted);
        assert_eq!(std::fs::read(store.path()).unwrap(), before);
        assert!(
            store
                .admit_option_selection(&state, &creds, after, &BTreeSet::new())
                .is_err()
        );
        let recovered = store.load().unwrap();
        store.save(&recovered).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn admission_holds_exact_workspace_os_lock_after_original_store_drop() {
        let (mut state, creds, account, id) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let c = claim(&store, &mut state, &creds, account.id, id);
        let request = c.request_id();
        let admitted = store
            .admit_option_selection(&state, &creds, c, &BTreeSet::new())
            .unwrap();
        drop(store);
        assert!(matches!(
            Store::new(path.clone()).lock(),
            Err(Error::WorkspaceLocked)
        ));
        admitted.check_durable().unwrap();
        drop(admitted);
        let reopened = Store::new(path).lock().unwrap();
        let recovered = reopened.load().unwrap();
        assert_eq!(
            recovered.option_send_journal.state_for_request(request),
            Some(OptionSendState::Unknown)
        );
        reopened.save(&recovered).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn moved_workspace_invalidates_worker_and_cannot_affect_replacement() {
        let (mut state, creds, account, id) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let live = dir.path().join("live");
        let backup = dir.path().join("backup");
        let path = live.join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let c = claim(&store, &mut state, &creds, account.id, id);
        let request = c.request_id();
        let admitted = store
            .admit_option_selection(&state, &creds, c, &BTreeSet::new())
            .unwrap();
        let durable = std::fs::read(&path).unwrap();
        std::fs::rename(&live, &backup).unwrap();
        let replacement = Store::new(path.clone()).lock().unwrap();
        replacement.save(&Snapshot::default()).unwrap();
        let replacement_bytes = std::fs::read(&path).unwrap();
        assert!(admitted.check_durable().is_err());
        drop(store);
        assert!(matches!(
            Store::new(backup.join("workspace.json")).lock(),
            Err(Error::WorkspaceLocked)
        ));
        assert!(
            replacement
                .finish_admitted_option_selection_unknown(&mut state, &creds, admitted)
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), replacement_bytes);
        assert_eq!(
            std::fs::read(backup.join("workspace.json")).unwrap(),
            durable
        );
        let reopened = Store::new(backup.join("workspace.json")).lock().unwrap();
        assert_eq!(
            reopened
                .load()
                .unwrap()
                .option_send_journal
                .state_for_request(request),
            Some(OptionSendState::Unknown)
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn unwinding_or_stale_completion_retires_exact_admission_without_replay() {
        let (mut state, creds, account, id) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let c = claim(&store, &mut state, &creds, account.id, id);
        let duplicate = duplicate_claim(&state, &creds, &c);
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let admitted = store
                .admit_option_selection(&state, &creds, c, &BTreeSet::new())
                .unwrap();
            admitted.check_durable().unwrap();
            panic!("synthetic worker unwind");
        }));
        assert!(outcome.is_err());
        assert!(
            store
                .admit_option_selection(&state, &creds, duplicate, &BTreeSet::new())
                .is_err()
        );
        let recovered = store.load().unwrap();
        store.save(&recovered).unwrap();
        state = recovered;
        let distinct = row(
            &account,
            "another-question",
            "2026-01-01T00:00:01Z",
            &["Alpha", "Beta"],
        );
        let second = state.append(account.id, distinct).unwrap();
        store.save(&state).unwrap();
        let c = claim(&store, &mut state, &creds, account.id, second);
        let duplicate = duplicate_claim(&state, &creds, &c);
        let admitted = store
            .admit_option_selection(&state, &creds, c, &BTreeSet::new())
            .unwrap();
        let mut stale = state.clone();
        state
            .add_account(
                Account::new("Another", Provider::Dot, Provider::Dot.default_url(), "").unwrap(),
            )
            .unwrap();
        store.save(&state).unwrap();
        let prior = std::fs::read(store.path()).unwrap();
        assert!(
            store
                .finish_admitted_option_selection_unknown(&mut stale, &creds, admitted)
                .is_err()
        );
        assert_eq!(std::fs::read(store.path()).unwrap(), prior);
        assert!(
            store
                .admit_option_selection(&state, &creds, duplicate, &BTreeSet::new())
                .is_err()
        );
        let recovered = store.load().unwrap();
        store.save(&recovered).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn exact_finish_only_retires_own_admission_when_another_is_active() {
        let (mut state, mut creds, account, id) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut second =
            Account::new("Second", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        second.remote_profile = Some("second-profile".into());
        second.remote_room = Some("second-room".into());
        second.dot_account_id = Some("second-workspace".into());
        state.add_account(second.clone()).unwrap();
        creds
            .set(second.id, "synthetic-second-token".into())
            .unwrap();
        let second_id = state
            .append(
                second.id,
                row(
                    &second,
                    "second-question",
                    "2026-01-01T00:00:00Z",
                    &["Alpha", "Beta"],
                ),
            )
            .unwrap();
        let c = claim(&store, &mut state, &creds, account.id, id);
        let first = store
            .admit_option_selection(&state, &creds, c, &BTreeSet::new())
            .unwrap();
        let c = claim(&store, &mut state, &creds, second.id, second_id);
        let second = store
            .admit_option_selection(&state, &creds, c, &BTreeSet::new())
            .unwrap();
        first.check_durable().unwrap();
        second.check_durable().unwrap();
        let recovered = store.load().unwrap();
        assert!(store.save(&recovered).is_err());
        let rid = second.request_id();
        store
            .finish_admitted_option_selection_unknown(&mut state, &creds, first)
            .unwrap();
        assert_eq!(
            state.option_send_journal.state_for_request(rid),
            Some(OptionSendState::Claimed)
        );
        second.check_durable().unwrap();
        store
            .finish_admitted_option_selection_unknown(&mut state, &creds, second)
            .unwrap();
        assert_eq!(
            state.option_send_journal.state_for_request(rid),
            Some(OptionSendState::Unknown)
        );
    }
}

#[cfg(all(test, target_os = "linux"))]
mod transport_tests;

#[cfg(all(test, not(target_os = "linux")))]
mod unsupported_platform_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn unsupported_platform_never_reserves_but_passive_attempt_remains_visible() {
        let mut account =
            Account::new("Fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        account.remote_profile = Some("fixture-profile".into());
        account.remote_room = Some("fixture-room".into());
        account.dot_account_id = Some("fixture-workspace".into());
        let proof = crate::dot_room_proof::live_fixture(&account);
        let message=crate::dot::verified_live_message(&proof,&json!({
            "id":"fixture-question","room_id":"fixture-room","account_user_id":"fixture-dot-member",
            "created_at":"2026-01-01T00:00:00Z","content":{"text":"Choose a shade"},
            "message_metadata":{"option_picker":{"options":["Blue","Green"]}}
        })).unwrap();
        let id = message.id;
        let mut state = Snapshot::default();
        state.add_account(account.clone()).unwrap();
        state.append(account.id, message).unwrap();
        let mut creds = Credentials::default();
        creds.set(account.id, "fixture-token".into()).unwrap();
        assert!(matches!(
            OptionSendReview::prepare(&state, &creds, account.id, id, 0),
            Err(Error::Unsupported)
        ));
        let (pickers, states) = direct_option_cards(&state, account.id).into_parts();
        assert_eq!(pickers, BTreeSet::from([id]));
        assert!(states.is_empty());

        // Private synthetic review bypass only to prove the consuming
        // preclaim gate independently rejects before Store access.
        let inspect = OptionInspectReview::prepare(&state, &creds, account.id, id).unwrap();
        let nonce = inspect.id();
        let review = OptionSendReview {
            inspect,
            selected: 0,
            literal: "Blue".into(),
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone());
        assert!(matches!(
            store.claim_option_selection(&mut state, &creds, review, nonce, true, &BTreeSet::new()),
            Err(Error::Unsupported)
        ));
        assert!(!path.exists());
        assert!(state.option_send_journal.is_empty());

        // A historical reservation from a Linux workspace stays readable;
        // the affordance is never revived by opening it on another host.
        let mut record = Record::capture(&state, &account, id, 0, Id::new_v4(), 1).unwrap();
        record.state = OptionSendState::Unknown;
        state.option_send_journal.records.push(record);
        state.validate().unwrap();
        let (pickers, states) = direct_option_cards(&state, account.id).into_parts();
        assert_eq!(pickers, BTreeSet::from([id]));
        assert_eq!(
            states.get(&id),
            Some(&OptionSendCardState::Recorded(OptionSendState::Unknown))
        );
    }
}
