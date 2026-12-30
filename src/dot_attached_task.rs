//! Explicit, read-only inspection of one background task attached to a verified
//! current Dot DM message. Independent wire facts: Beeper chatgpt-dots
//! a0b5a40f pkg/chatgpt/thread.go:29-100 and client.go:367-377.
//! No task content, polling, execution, raw thread IDs or durable task state.
use crate::{
    Account, Adapter, Credentials, Delivery, Error, Id, Message, Provider, Result, Role, Snapshot,
    active_route::RouteUse, dot::valid_id, dot_room_proof::DotRoomProof, provider::path,
};
use serde::{Deserialize, de::IgnoredAny};
use serde_json::Value;
use std::{
    collections::BTreeSet,
    io::Read,
    sync::atomic::{AtomicBool, Ordering},
};
use url::Url;
use zeroize::Zeroizing;

const MAX_TASK_RESPONSE: u64 = 128 * 1024;
const MAX_TITLE: usize = 256;
const TASK_ORIGIN: &str = "https://codex-cloud-backend.chatgpt.com/";
const TASK_PRODUCT_SKU: &str = "unknown";

/// Cheap row-only affordance. Never an admission, route or task identity
/// witness: prepare rechecks the actual current Snapshot and credential.
pub fn task_inspect_candidate(account: &Account, row: &Message) -> bool {
    let Some(room) = account.remote_room.as_deref().filter(|room| valid_id(room)) else {
        return false;
    };
    account.provider == Provider::Dot
        && account.remote_profile.as_deref().is_some_and(valid_id)
        && account.dot_account_id.as_deref().is_some_and(valid_id)
        && !row.id.is_nil()
        && row.role == Role::Assistant
        && row.delivery == Delivery::Accepted
        && row.member.is_none()
        && !row.text.trim().is_empty()
        && row.text != crate::export::REMOTE_DELETED_NOTICE
        && row.text.len() <= crate::MAX_TEXT
        && row.dot_observation.as_ref().is_some_and(|observation| {
            observation.validate().is_ok()
                && observation
                    .non_file_attachments
                    .is_some_and(|counts| counts.threads == 1)
        })
        && crate::dot_observation::verified_created_at_ns(row, room).is_some()
}

/// An exact session-only local review witness. It contains no discovered
/// task ID or credential bytes and is never serialized or logged.
#[derive(PartialEq, Eq)]
struct TaskPin {
    account: Account,
    row: Message,
    lifecycle: Option<Id>,
    credential_generation: Id,
    credential_sha256: [u8; 32],
}

fn credential_sha256(secret: &str) -> [u8; 32] {
    ring::digest::digest(&ring::digest::SHA256, secret.as_bytes())
        .as_ref()
        .try_into()
        .expect("SHA256")
}

impl TaskPin {
    fn capture(
        state: &Snapshot,
        credentials: &Credentials,
        account_id: Id,
        message_id: Id,
    ) -> Result<Self> {
        let active = state.active_account(account_id, RouteUse::Direct)?;
        let account = active.account();
        // Beeper's task HTTP request supplies this exact workspace header.
        // No JWT/response-derived workspace selection or unproven fallback.
        if account.provider != Provider::Dot
            || account
                .dot_account_id
                .as_deref()
                .is_none_or(|id| !valid_id(id))
        {
            return Err(Error::Invalid(
                "explicit Dot workspace required for task inspection",
            ));
        }
        let conversation = state
            .conversations
            .get(&account_id)
            .ok_or(Error::NotFound)?;
        if conversation.account != account_id || conversation.messages.len() > 10_000 {
            return Err(Error::Conflict);
        }
        let mut local_ids = BTreeSet::new();
        let mut remote_ids = BTreeSet::new();
        let mut row = None;
        for message in &conversation.messages {
            if message.id.is_nil() || !local_ids.insert(message.id) {
                return Err(Error::Conflict);
            }
            if let Some(remote) = message.remote_id.as_deref()
                && (!valid_id(remote) || !remote_ids.insert(remote))
            {
                return Err(Error::Conflict);
            }
            if message.id == message_id {
                row = Some(message);
            }
        }
        let row = row.ok_or(Error::NotFound)?;
        if !task_inspect_candidate(account, row)
            || state
                .dot_message_deleted_at(
                    account_id,
                    row.remote_id.as_deref().ok_or(Error::Conflict)?,
                )
                .is_some()
        {
            return Err(Error::Conflict);
        }
        let secret = credentials
            .get(account_id)
            .ok_or(Error::MissingCredential)?;
        crate::dot_room_proof::check_account_hint(account, &secret)?;
        Ok(Self {
            account: account.clone(),
            row: row.clone(),
            lifecycle: state.account_lifecycle_revision(account_id)?,
            credential_generation: credentials.generation(account_id).ok_or(Error::Conflict)?,
            credential_sha256: credential_sha256(&secret),
        })
    }

    fn matches_current(&self, state: &Snapshot, credentials: &Credentials) -> bool {
        Self::capture(state, credentials, self.account.id, self.row.id)
            .is_ok_and(|current| current == *self)
    }
}

pub struct TaskInspectReview {
    nonce: Id,
    pin: TaskPin,
}

impl TaskInspectReview {
    pub fn prepare(
        state: &Snapshot,
        credentials: &Credentials,
        account_id: Id,
        message_id: Id,
    ) -> Result<Self> {
        Ok(Self {
            nonce: Id::new_v4(),
            pin: TaskPin::capture(state, credentials, account_id, message_id)?,
        })
    }

    pub fn id(&self) -> Id {
        self.nonce
    }

    pub fn account_id(&self) -> Id {
        self.pin.account.id
    }

    pub fn message_id(&self) -> Id {
        self.pin.row.id
    }

    pub fn matches_current(&self, state: &Snapshot, credentials: &Credentials) -> bool {
        self.pin.matches_current(state, credentials)
    }

    /// Consume the exact explicitly approved local review; no network yet.
    pub fn confirm(
        self,
        state: &Snapshot,
        credentials: &Credentials,
        expected_id: Id,
        explicit: bool,
    ) -> Result<ConfirmedTaskInspect> {
        if !explicit || expected_id != self.nonce || !self.matches_current(state, credentials) {
            return Err(Error::Conflict);
        }
        Ok(ConfirmedTaskInspect { pin: self.pin })
    }
}

pub struct ConfirmedTaskInspect {
    pin: TaskPin,
}

impl ConfirmedTaskInspect {
    /// Recheck on the live owner immediately before dispatch. A worker
    /// receives only this exact row/account and the selected Zeroizing secret;
    /// no unrelated workspace or credentials are copied. The owner must
    /// invalidate its cancellation lease on any route/row/credential change.
    pub fn into_worker(
        self,
        state: &Snapshot,
        credentials: &Credentials,
    ) -> Result<TaskInspectWorker> {
        if !self.pin.matches_current(state, credentials) {
            return Err(Error::Conflict);
        }
        let secret = credentials
            .get(self.pin.account.id)
            .ok_or(Error::MissingCredential)?;
        if credential_sha256(&secret) != self.pin.credential_sha256 {
            return Err(Error::Conflict);
        }
        Ok(TaskInspectWorker {
            pin: self.pin,
            secret,
        })
    }
}

pub struct TaskInspectWorker {
    pin: TaskPin,
    secret: Zeroizing<String>,
}

impl TaskInspectWorker {
    /// The caller must hold its exact worker lease and signal cancellation
    /// on invalidation. In-flight read may finish, but no further request
    /// follows cancellation and the observation must be checked on receipt.
    pub fn read(self, cancel: &AtomicBool) -> Result<TaskInspectObservation> {
        let guard = || {
            if cancel.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            if credential_sha256(&self.secret) != self.pin.credential_sha256 {
                return Err(Error::Conflict);
            }
            crate::dot_room_proof::check_account_hint(&self.pin.account, &self.secret)
        };
        guard()?;
        let adapter = Adapter::for_account(&self.pin.account)?;
        let details = crate::dot::read_attached_task(
            &adapter,
            &self.pin.account,
            &self.secret,
            &self.pin.row,
            cancel,
            &guard,
        )?;
        guard()?;
        Ok(TaskInspectObservation {
            pin: self.pin,
            details,
        })
    }
}

/// Separate observations, not a derived overall task-completion guarantee.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreadStatus {
    Unknown,
    Active,
    SystemError,
}

impl ThreadStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Unknown => "Unknown",
            Self::Active => "Active",
            Self::SystemError => "System error",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LatestTurnStatus {
    Unknown,
    Thinking,
    InProgress,
    NeedsInput,
    Completed,
    Failed,
    Interrupted,
}

impl LatestTurnStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Unknown => "Unknown",
            Self::Thinking => "Thinking",
            Self::InProgress => "In progress",
            Self::NeedsInput => "Needs input",
            Self::Completed => "Completed",
            Self::Failed => "Failed",
            Self::Interrupted => "Interrupted",
        }
    }

    fn parse(value: Option<&str>) -> Self {
        match value {
            Some("thinking") => Self::Thinking,
            Some("inProgress") => Self::InProgress,
            Some("needsInput") => Self::NeedsInput,
            Some("completed") => Self::Completed,
            Some("failed") => Self::Failed,
            Some("interrupted") => Self::Interrupted,
            _ => Self::Unknown,
        }
    }
}

pub(crate) struct TaskDetails {
    title: Option<String>,
    thread_status: ThreadStatus,
    latest_turn_status: LatestTurnStatus,
}

/// Ephemeral result, never serialize/persist or accept after its owner/row
/// or credential changed. No actual thread or turn identity is exposed.
pub struct TaskInspectObservation {
    pin: TaskPin,
    details: TaskDetails,
}

impl TaskInspectObservation {
    pub fn account_id(&self) -> Id {
        self.pin.account.id
    }

    pub fn message_id(&self) -> Id {
        self.pin.row.id
    }

    pub fn matches_current(&self, state: &Snapshot, credentials: &Credentials) -> bool {
        self.pin.matches_current(state, credentials)
    }

    pub fn title(&self) -> Option<&str> {
        self.details.title.as_deref()
    }

    pub fn thread_status(&self) -> ThreadStatus {
        self.details.thread_status
    }

    pub fn latest_turn_status(&self) -> LatestTurnStatus {
        self.details.latest_turn_status
    }
}

fn task_id(value: &str) -> bool {
    valid_id(value)
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

/// Only exact native thread refs in the verified raw attachment collection.
/// Count metadata is not a task identifier; invalid/multiple/contradictory
/// references fail closed instead of accepting the first candidate.
pub(crate) fn exact_thread_attachment(raw: &Value, fresh: &Message) -> Result<String> {
    if raw.get("id").and_then(Value::as_str) != fresh.remote_id.as_deref()
        || raw
            .get("message_id")
            .is_some_and(|alias| alias.as_str() != fresh.remote_id.as_deref())
        || fresh.role != Role::Assistant
        || fresh.delivery != Delivery::Accepted
        || fresh.dot_observation.as_ref().is_none_or(|observation| {
            observation
                .non_file_attachments
                .is_none_or(|counts| counts.threads != 1)
        })
    {
        return Err(Error::Conflict);
    }
    let rows = raw
        .pointer("/content/attachments")
        .and_then(Value::as_array)
        .ok_or(Error::Protocol)?;
    let mut found = None;
    for value in rows {
        if value.get("type").and_then(Value::as_str) != Some("thread") {
            continue;
        }
        let id = value
            .get("thread_id")
            .and_then(Value::as_str)
            .filter(|id| task_id(id))
            .ok_or(Error::Protocol)?;
        if value
            .get("threadId")
            .is_some_and(|alias| alias.as_str() != Some(id))
            || value
                .get("id")
                .is_some_and(|alias| alias.as_str() != Some(id))
            || value.get("file_id").is_some()
            || value.get("attachment_id").is_some()
            || found.replace(id).is_some()
        {
            return Err(Error::Conflict);
        }
    }
    found.map(str::to_owned).ok_or(Error::NotFound)
}

/// Proven message attachment and exact current transport scope. Only used
/// synchronously within the fixed-origin reader; never persisted or logged.
pub(crate) struct TaskStatusSource<'a> {
    pub account: &'a Account,
    pub secret: &'a str,
    pub proof: &'a DotRoomProof,
    pub row: &'a Message,
    pub thread_id: &'a str,
}

/// Private fixed-origin capability; no caller-controlled production URL.
pub(crate) struct TaskOrigin(Url);

impl TaskOrigin {
    pub(crate) fn production() -> Result<Self> {
        Ok(Self(Url::parse(TASK_ORIGIN).map_err(|_| Error::Local)?))
    }

    fn get<T: serde::de::DeserializeOwned>(
        &self,
        adapter: &Adapter,
        account: &Account,
        secret: &str,
        url: Url,
        guard: &impl Fn() -> Result<()>,
    ) -> Result<T> {
        // No redirect or arbitrary target. Adapter's explicit proxy policy
        // remains in effect, with no ambient proxy/cookie/direct fallback.
        guard()?;
        if url.scheme() != self.0.scheme()
            || url.host_str() != self.0.host_str()
            || url.port_or_known_default() != self.0.port_or_known_default()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
        {
            return Err(Error::Conflict);
        }
        adapter.check_route(account)?;
        if account.provider != Provider::Dot || account.dot_account_id.is_none() {
            return Err(Error::Conflict);
        }
        crate::dot_room_proof::check_account_hint(account, secret)?;
        let request = Adapter::dot_workspace_headers(
            adapter
                .client
                .get(url)
                .bearer_auth(secret)
                .header("Accept", "application/json")
                .header("Content-Type", "application/json")
                .header("X-OpenAI-Product-Sku", TASK_PRODUCT_SKU),
            account,
        );
        guard()?;
        let response = request.send();
        guard()?;
        let response = Adapter::checked_dot(response)?;
        if response
            .content_length()
            .is_some_and(|length| length > MAX_TASK_RESPONSE)
        {
            return Err(Error::Limit);
        }
        let mut body = Zeroizing::new(Vec::new());
        response
            .take(MAX_TASK_RESPONSE + 1)
            .read_to_end(&mut body)
            .map_err(|_| Error::Transport)?;
        guard()?;
        if body.len() as u64 > MAX_TASK_RESPONSE {
            return Err(Error::Limit);
        }
        // Unknown tool/content keys are ignored during typed decoding. No
        // provider response body or parse error text leaves this operation.
        serde_json::from_slice(&body).map_err(|_| Error::Protocol)
    }

    pub(crate) fn read_status(
        &self,
        adapter: &Adapter,
        source: TaskStatusSource<'_>,
        guard: &impl Fn() -> Result<()>,
    ) -> Result<TaskDetails> {
        let TaskStatusSource {
            account,
            secret,
            proof,
            row,
            thread_id,
        } = source;
        if !proof.matches(account, secret) || !task_id(thread_id) {
            return Err(Error::Conflict);
        }
        let workspace = account.dot_account_id.as_deref().ok_or(Error::Conflict)?;
        let metadata: MetadataEnvelope = self.get(
            adapter,
            account,
            secret,
            path(&self.0, &["v1", "threads", thread_id])?,
            guard,
        )?;
        if metadata.thread.id != thread_id
            || metadata
                .thread_id
                .as_deref()
                .is_some_and(|id| id != thread_id)
            || metadata
                .thread
                .thread_id
                .as_deref()
                .is_some_and(|id| id != thread_id)
            || metadata
                .account_id
                .as_deref()
                .is_some_and(|id| id != workspace)
            || metadata
                .thread
                .account_id
                .as_deref()
                .is_some_and(|id| id != workspace)
        {
            return Err(Error::Conflict);
        }
        let mut latest = path(&self.0, &["v2", "threads", thread_id, "turns"])?;
        latest
            .query_pairs_mut()
            .append_pair("limit", "1")
            .append_pair("sortDirection", "desc")
            .append_pair("itemsView", "notLoaded");
        let turns: TurnEnvelope = self.get(adapter, account, secret, latest, guard)?;
        if turns.thread_id.as_deref().is_some_and(|id| id != thread_id)
            || turns
                .account_id
                .as_deref()
                .is_some_and(|id| id != workspace)
        {
            return Err(Error::Conflict);
        }
        let turns = turns.data.unwrap_or_default();
        if turns.len() > 1 {
            return Err(Error::Limit);
        }
        let latest_turn = turns.first();
        if let Some(turn) = latest_turn
            && (!task_id(&turn.id)
                || turn.thread_id.as_deref().is_some_and(|id| id != thread_id)
                || turn.account_id.as_deref().is_some_and(|id| id != workspace))
        {
            return Err(Error::Conflict);
        }
        let latest_turn_status =
            LatestTurnStatus::parse(latest_turn.and_then(|turn| turn.status.as_deref()));
        let thread_status =
            metadata
                .thread
                .status
                .as_ref()
                .map_or(ThreadStatus::Unknown, |status| {
                    // Explicit observed thread state only. No fabricated default
                    // thinking/idle or inference from the latest turn.
                    match (
                        status.kind.as_deref(),
                        status.active_flags.as_ref().map(Vec::len),
                    ) {
                        (Some("active"), Some(0)) => ThreadStatus::Active,
                        // The observed source does not identify flag kinds.
                        // Do not promote arbitrary/malformed active flag
                        // contents to an input request or a known state.
                        (Some("systemError"), None | Some(0)) => ThreadStatus::SystemError,
                        _ => ThreadStatus::Unknown,
                    }
                });
        let account_id = account.id.to_string();
        let row_id = row.id.to_string();
        let forbidden = [
            thread_id,
            latest_turn.map_or("", |turn| turn.id.as_str()),
            proof.profile(),
            proof.room(),
            proof.human_member(),
            proof.dot_member(),
            workspace,
            account_id.as_str(),
            row_id.as_str(),
            row.remote_id.as_deref().unwrap_or(""),
        ];
        let title = metadata
            .thread
            .name
            .as_deref()
            .and_then(|name| safe_title(name, &forbidden, secret));
        guard()?;
        Ok(TaskDetails {
            title,
            thread_status,
            latest_turn_status,
        })
    }
}

#[derive(Deserialize)]
struct MetadataEnvelope {
    thread: MetadataThread,
    #[serde(alias = "accountId")]
    account_id: Option<String>,
    #[serde(rename = "threadId", alias = "thread_id")]
    thread_id: Option<String>,
}
#[derive(Deserialize)]
struct MetadataThread {
    id: String,
    name: Option<String>,
    status: Option<MetadataStatus>,
    #[serde(alias = "accountId")]
    account_id: Option<String>,
    #[serde(rename = "threadId", alias = "thread_id")]
    thread_id: Option<String>,
}
#[derive(Deserialize)]
struct MetadataStatus {
    #[serde(rename = "type")]
    kind: Option<String>,
    #[serde(rename = "activeFlags")]
    active_flags: Option<Vec<IgnoredAny>>,
}
#[derive(Deserialize)]
struct TurnEnvelope {
    data: Option<Vec<LatestTurn>>,
    #[serde(alias = "accountId")]
    account_id: Option<String>,
    #[serde(rename = "threadId", alias = "thread_id")]
    thread_id: Option<String>,
}
#[derive(Deserialize)]
struct LatestTurn {
    id: String,
    status: Option<String>,
    #[serde(rename = "threadId", alias = "thread_id")]
    thread_id: Option<String>,
    #[serde(alias = "accountId")]
    account_id: Option<String>,
}

fn safe_title(name: &str, forbidden: &[&str], secret: &str) -> Option<String> {
    let title = name.trim();
    if title.is_empty()
        || name.len() > MAX_TITLE
        || name.chars().any(char::is_control)
        || (!secret.is_empty()
            && title
                .as_bytes()
                .windows(secret.len())
                .any(|window| window.eq_ignore_ascii_case(secret.as_bytes())))
        || forbidden
            .iter()
            .any(|value| !value.is_empty() && title.contains(value))
        || !title.chars().all(|c| {
            c.is_alphanumeric()
                || matches!(
                    c,
                    ' ' | '-'
                        | '–'
                        | '—'
                        | '_'
                        | '.'
                        | ','
                        | ':'
                        | '!'
                        | '?'
                        | '('
                        | ')'
                        | '\''
                        | '"'
                        | '’'
                        | '‘'
                        | '“'
                        | '”'
                        | '«'
                        | '»'
                        | '…'
                )
        })
    {
        return None;
    }
    let lower = title.to_ascii_lowercase();
    if [
        "http",
        "www.",
        "bearer ",
        "sk-",
        "eyj",
        "token",
        "credential",
        "password",
        "api key",
        "secret key",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
        || forbidden
            .iter()
            .any(|value| !value.is_empty() && lower.contains(&value.to_ascii_lowercase()))
        || title.split_whitespace().any(|word| {
            let n = word
                .bytes()
                .filter(|byte| byte.is_ascii_alphanumeric())
                .count();
            n >= 28
                || (n >= 16
                    && word.bytes().any(|byte| byte.is_ascii_digit())
                    && word.bytes().any(|byte| byte.is_ascii_alphabetic()))
        })
    {
        return None;
    }
    Some(title.to_owned())
}
