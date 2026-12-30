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

/// Synthetic desktop event/lease tests exercise the real transport parsers
/// without access to a provider endpoint. This capability is absent from the
/// default desktop build; even smoke builds require the exact fixture
/// account route, credential and two private loopback roots.
#[cfg(feature = "desktop-smoke")]
impl TaskInspectWorker {
    #[doc(hidden)]
    pub fn read_for_desktop_fixture(
        self,
        room_root: Url,
        task_root: Url,
        cancel: &AtomicBool,
    ) -> Result<TaskInspectObservation> {
        if self.secret.as_str() != "synthetic-attached-task-token"
            || self.pin.account.dot_account_id.as_deref() != Some("fixture-task-workspace")
            || self.pin.account.remote_profile.as_deref() != Some("fixture-profile")
            || self.pin.account.remote_room.as_deref() != Some("fixture-room")
            || self.pin.account.proxy.is_some()
        {
            return Err(Error::Conflict);
        }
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
        let details = crate::dot::read_attached_task_loopback_fixture(
            &adapter,
            &self.pin.account,
            &self.secret,
            &self.pin.row,
            cancel,
            &guard,
            (room_root, task_root),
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

#[cfg(any(test, feature = "desktop-smoke"))]
impl TaskOrigin {
    pub(crate) fn loopback_fixture(root: Url) -> Result<Self> {
        if root.scheme() != "http"
            || root.host_str() != Some("127.0.0.1")
            || root.port().is_none()
            || root.path() != "/"
            || !root.username().is_empty()
            || root.password().is_some()
            || root.query().is_some()
            || root.fragment().is_some()
        {
            return Err(Error::Invalid("local task fixture endpoint"));
        }
        Ok(Self(root))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{
        collections::BTreeMap,
        io::{BufRead, BufReader, Write},
        net::{TcpListener, TcpStream},
        sync::Arc,
        thread,
        time::{Duration, Instant},
    };

    const SECRET: &str = "synthetic-attached-task-token";
    const WORKSPACE: &str = "fixture-task-workspace";
    const PROFILE: &str = "/backend-api/tbo/fixture-profile";
    const ROOM: &str = "/backend-api/messaging/rooms/fixture-room";
    const AROUND: &str =
        "/backend-api/messaging/rooms/fixture-room/messages?limit=32&around=fixture-message";
    const TASK: &str = "/v1/threads/task-thread-private";
    const TURN: &str =
        "/v2/threads/task-thread-private/turns?limit=1&sortDirection=desc&itemsView=notLoaded";

    fn profile() -> Value {
        json!({"id":"fixture-profile","display_name":"Fixture","messaging_room_id":"fixture-room","status":"active"})
    }
    fn room() -> Value {
        json!({"id":"fixture-room","type":"DM","app_source":"chatgpt:messaging","aeon_id":"fixture-profile",
            "members":[{"account_user_id":"fixture-dot-member","aeon_id":"fixture-profile"},{"account_user_id":"fixture-human"}]})
    }
    fn message_wire() -> Value {
        json!({"id":"fixture-message","room_id":"fixture-room","account_id":WORKSPACE,
            "account_user_id":"fixture-dot-member",
            "created_at":"2026-01-01T00:00:03.000000001Z",
            "updated_at":"2026-01-01T00:00:04.000000001Z",
            "content":{"text":"A task was attached","attachments":[{"type":"thread","thread_id":"task-thread-private"}]}})
    }
    fn fixture() -> (Snapshot, Credentials, Account, Id) {
        let mut account =
            Account::new("Fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        account.remote_profile = Some("fixture-profile".into());
        account.remote_room = Some("fixture-room".into());
        account.dot_account_id = Some(WORKSPACE.into());
        let proof = crate::dot_room_proof::live_fixture(&account);
        let message = crate::dot::verified_live_message(&proof, &message_wire()).unwrap();
        assert!(task_inspect_candidate(&account, &message));
        let id = message.id;
        let mut state = Snapshot::default();
        state.add_account(account.clone()).unwrap();
        state.append(account.id, message).unwrap();
        state.validate().unwrap();
        let mut credentials = Credentials::default();
        credentials.set(account.id, SECRET.into()).unwrap();
        (state, credentials, account, id)
    }

    fn worker(
        state: &Snapshot,
        credentials: &Credentials,
        account: Id,
        row: Id,
    ) -> TaskInspectWorker {
        let review = TaskInspectReview::prepare(state, credentials, account, row).unwrap();
        let nonce = review.id();
        review
            .confirm(state, credentials, nonce, true)
            .unwrap()
            .into_worker(state, credentials)
            .unwrap()
    }
    fn row_mut(state: &mut Snapshot, account: Id) -> &mut Message {
        &mut state.conversations.get_mut(&account).unwrap().messages[0]
    }

    struct Step {
        path: &'static str,
        status: &'static str,
        body: Vec<u8>,
        redirect: Option<String>,
        cancel: Option<Arc<AtomicBool>>,
    }
    impl Step {
        fn json(path: &'static str, body: Value) -> Self {
            Self {
                path,
                status: "200 OK",
                body: serde_json::to_vec(&body).unwrap(),
                redirect: None,
                cancel: None,
            }
        }
    }

    struct Server {
        url: Url,
        done: Arc<AtomicBool>,
        worker: thread::JoinHandle<()>,
    }

    fn serve_request(mut stream: TcpStream, step: &Step, task_headers: bool) {
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut reader = BufReader::new(&mut stream);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert_eq!(line.trim(), format!("GET {} HTTP/1.1", step.path));
        let mut headers = BTreeMap::new();
        loop {
            line.clear();
            reader.read_line(&mut line).unwrap();
            if line == "\r\n" {
                break;
            }
            let (name, value) = line.split_once(':').expect("HTTP header");
            assert!(
                headers
                    .insert(name.to_ascii_lowercase(), value.trim().to_owned())
                    .is_none()
            );
        }
        assert_eq!(
            headers.get("authorization").map(String::as_str),
            Some("Bearer synthetic-attached-task-token")
        );
        assert_eq!(
            headers.get("chatgpt-account-id").map(String::as_str),
            Some(WORKSPACE)
        );
        assert_eq!(
            headers
                .get("x-openai-expected-account-id")
                .map(String::as_str),
            Some(WORKSPACE)
        );
        assert!(!headers.contains_key("cookie"));
        assert!(
            headers
                .get("content-length")
                .is_none_or(|value| value == "0")
        );
        if task_headers {
            assert_eq!(
                headers.get("x-openai-product-sku").map(String::as_str),
                Some("unknown")
            );
            assert_eq!(
                headers.get("content-type").map(String::as_str),
                Some("application/json")
            );
        } else {
            assert!(!headers.contains_key("x-openai-product-sku"));
        }
        if let Some(cancel) = &step.cancel {
            cancel.store(true, Ordering::Release);
        }
        write!(stream, "HTTP/1.1 {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n", step.status, step.body.len()).unwrap();
        if let Some(location) = &step.redirect {
            write!(stream, "Location: {location}\r\n").unwrap();
        }
        write!(stream, "\r\n").unwrap();
        if let Err(error) = stream.write_all(&step.body) {
            assert!(
                (step.body.len() as u64 > MAX_TASK_RESPONSE || step.cancel.is_some())
                    && matches!(
                        error.kind(),
                        std::io::ErrorKind::BrokenPipe | std::io::ErrorKind::ConnectionReset
                    ),
                "unexpected fixture write failure: {error}"
            );
        }
    }

    impl Server {
        fn start(steps: Vec<Step>, task_headers: bool, backend: bool) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let url = Url::parse(&format!(
                "http://{}{}",
                listener.local_addr().unwrap(),
                if backend { "/backend-api" } else { "/" }
            ))
            .unwrap();
            let done = Arc::new(AtomicBool::new(false));
            let done_worker = done.clone();
            let worker = thread::spawn(move || {
                let mut steps = steps.iter();
                let mut next = steps.next();
                let deadline = Instant::now() + Duration::from_secs(20);
                loop {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let step = next.expect("unexpected or repeated network request");
                            serve_request(stream, step, task_headers);
                            next = steps.next();
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            if done_worker.load(Ordering::Acquire) {
                                assert!(next.is_none(), "expected request did not occur");
                                break;
                            }
                            assert!(Instant::now() < deadline, "fixture deadline");
                            thread::sleep(Duration::from_millis(2));
                        }
                        Err(error) => panic!("{error}"),
                    }
                }
            });
            Self { url, done, worker }
        }

        fn finish(self) {
            self.done.store(true, Ordering::Release);
            self.worker.join().unwrap();
        }
    }

    fn room_steps(target: Value) -> Vec<Step> {
        vec![
            Step::json(PROFILE, profile()),
            Step::json(ROOM, room()),
            Step::json(AROUND, target),
        ]
    }
    fn around(row: Value) -> Value {
        json!({"room_id":"fixture-room","account_id":WORKSPACE,"items":[row]})
    }
    fn metadata() -> Value {
        json!({"account_id":WORKSPACE,"thread":{"id":"task-thread-private","name":"Build package Ω",
            "status":{"type":"active","activeFlags":[{"arbitrary":"NEVER DISCLOSE TASK TOOL PAYLOAD"}]},
            "account_id":WORKSPACE,"content":"PRIVATE TASK CONTENT"}})
    }
    fn latest_turn() -> Value {
        json!({"threadId":"task-thread-private","account_id":WORKSPACE,"data":[{
            "id":"task-turn-private","status":"completed","threadId":"task-thread-private",
            "items":[{"type":"functionCallOutput","output":"NEVER DISCLOSE OUTPUT"}]
        }]})
    }

    /// Test-only loopback injection at the two private transport origins.
    /// All request/parsing guards below are the production implementation.
    fn read_fixture(
        worker: TaskInspectWorker,
        room_server: &Server,
        task_server: &Server,
        cancel: &AtomicBool,
    ) -> Result<TaskInspectObservation> {
        let guard = || {
            if cancel.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            if credential_sha256(&worker.secret) != worker.pin.credential_sha256 {
                return Err(Error::Conflict);
            }
            crate::dot_room_proof::check_account_hint(&worker.pin.account, &worker.secret)
        };
        guard()?;
        let adapter = Adapter::for_account(&worker.pin.account)?;
        let details = crate::dot::read_attached_task_loopback_fixture(
            &adapter,
            &worker.pin.account,
            &worker.secret,
            &worker.pin.row,
            cancel,
            &guard,
            (room_server.url.clone(), task_server.url.clone()),
        )?;
        guard()?;
        Ok(TaskInspectObservation {
            pin: worker.pin,
            details,
        })
    }

    fn run(
        state: &Snapshot,
        credentials: &Credentials,
        account: Id,
        row: Id,
        room_steps: Vec<Step>,
        task_steps: Vec<Step>,
        cancel: &AtomicBool,
    ) -> Result<TaskInspectObservation> {
        let room_server = Server::start(room_steps, false, true);
        let task_server = Server::start(task_steps, true, false);
        let result = read_fixture(
            worker(state, credentials, account, row),
            &room_server,
            &task_server,
            cancel,
        );
        room_server.finish();
        task_server.finish();
        result
    }

    #[cfg(feature = "desktop-smoke")]
    #[test]
    fn desktop_task_fixture_uses_only_exact_synthetic_route_and_real_loopback_parsers() {
        let (state, credentials, account, row) = fixture();
        let loop_room = Url::parse("http://127.0.0.1:1/backend-api").unwrap();
        let loop_task = Url::parse("http://127.0.0.1:1/").unwrap();
        let cancelled = AtomicBool::new(true);
        assert!(matches!(
            worker(&state, &credentials, account.id, row).read_for_desktop_fixture(
                loop_room.clone(),
                loop_task.clone(),
                &cancelled
            ),
            Err(Error::Cancelled)
        ));
        let cancel = AtomicBool::new(false);
        // Neither public origin can be substituted, even in a smoke build;
        // both fail before the first room request.
        for (bad_room, bad_task) in [
            (
                Url::parse("https://chatgpt.com/backend-api").unwrap(),
                loop_task.clone(),
            ),
            (
                loop_room.clone(),
                Url::parse("https://codex-cloud-backend.chatgpt.com/").unwrap(),
            ),
            (
                Url::parse("http://localhost:1/backend-api").unwrap(),
                loop_task.clone(),
            ),
            (
                loop_room.clone(),
                Url::parse("http://127.0.0.1:1/not-root").unwrap(),
            ),
        ] {
            assert!(
                worker(&state, &credentials, account.id, row)
                    .read_for_desktop_fixture(bad_room, bad_task, &cancel)
                    .is_err()
            );
        }
        let mut other_credentials = credentials.clone();
        other_credentials
            .set(account.id, "not-the-fixture-token".into())
            .unwrap();
        assert!(
            worker(&state, &other_credentials, account.id, row)
                .read_for_desktop_fixture(loop_room.clone(), loop_task.clone(), &cancel)
                .is_err()
        );
        for mutation in 0..3 {
            let mut changed = state.clone();
            let changed_account = changed.account_mut(account.id).unwrap();
            match mutation {
                0 => changed_account.dot_account_id = Some("other-workspace".into()),
                1 => changed_account.remote_profile = Some("other-profile".into()),
                2 => changed_account.proxy = Some("http://127.0.0.1:1".into()),
                _ => unreachable!(),
            }
            assert!(
                worker(&changed, &credentials, account.id, row)
                    .read_for_desktop_fixture(loop_room.clone(), loop_task.clone(), &cancel)
                    .is_err()
            );
        }
        let room_server = Server::start(room_steps(around(message_wire())), false, true);
        let task_server = Server::start(
            vec![
                Step::json(TASK, metadata()),
                Step::json(TURN, latest_turn()),
            ],
            true,
            false,
        );
        let observation = worker(&state, &credentials, account.id, row)
            .read_for_desktop_fixture(room_server.url.clone(), task_server.url.clone(), &cancel)
            .unwrap();
        room_server.finish();
        task_server.finish();
        assert_eq!(observation.title(), Some("Build package Ω"));
        assert_eq!(observation.thread_status(), ThreadStatus::Unknown);
        assert_eq!(
            observation.latest_turn_status(),
            LatestTurnStatus::Completed
        );
        assert!(observation.matches_current(&state, &credentials));
    }

    #[test]
    fn attached_task_review_exact_read_only_result_and_stale_acceptance() {
        let (state, credentials, account, row) = fixture();
        let before = serde_json::to_vec(&state).unwrap();
        let result = run(
            &state,
            &credentials,
            account.id,
            row,
            room_steps(around(message_wire())),
            vec![
                Step::json(TASK, metadata()),
                Step::json(TURN, latest_turn()),
            ],
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(result.account_id(), account.id);
        assert_eq!(result.message_id(), row);
        assert_eq!(result.title(), Some("Build package Ω"));
        assert_eq!(result.thread_status(), ThreadStatus::Unknown);
        assert_eq!(result.latest_turn_status(), LatestTurnStatus::Completed);
        assert!(result.matches_current(&state, &credentials));
        assert_eq!(serde_json::to_vec(&state).unwrap(), before);
        let mut changed = state.clone();
        row_mut(&mut changed, account.id).text.push_str(" changed");
        assert!(!result.matches_current(&changed, &credentials));
        let mut changed = state.clone();
        changed.account_mut(account.id).unwrap().remote_room = Some("other-room".into());
        assert!(!result.matches_current(&changed, &credentials));
        let mut changed = state.clone();
        changed
            .create_owned_room("Other owner", vec![account.id], crate::RoomMode::Manual)
            .unwrap();
        assert!(!result.matches_current(&changed, &credentials));
        let mut rotated = credentials.clone();
        rotated
            .set(account.id, "different synthetic-token".replace(' ', "-"))
            .unwrap();
        assert!(!result.matches_current(&state, &rotated));
        rotated.set(account.id, SECRET.into()).unwrap();
        assert!(!result.matches_current(&state, &rotated)); // generation ABA
    }

    #[test]
    fn attached_task_review_requires_explicit_exact_current_proof_before_handoff() {
        let (state, credentials, account, row) = fixture();
        let review = TaskInspectReview::prepare(&state, &credentials, account.id, row).unwrap();
        assert!(
            review
                .confirm(&state, &credentials, Id::new_v4(), true)
                .is_err()
        );
        let review = TaskInspectReview::prepare(&state, &credentials, account.id, row).unwrap();
        let nonce = review.id();
        assert!(review.confirm(&state, &credentials, nonce, false).is_err());
        let review = TaskInspectReview::prepare(&state, &credentials, account.id, row).unwrap();
        let nonce = review.id();
        let confirmed = review.confirm(&state, &credentials, nonce, true).unwrap();
        let mut changed = state.clone();
        row_mut(&mut changed, account.id).text.push('!');
        assert!(confirmed.into_worker(&changed, &credentials).is_err());
        let mut changed = state.clone();
        changed.account_mut(account.id).unwrap().dot_account_id = None;
        assert!(TaskInspectReview::prepare(&changed, &credentials, account.id, row).is_err());
        assert!(
            TaskInspectReview::prepare(&state, &Credentials::default(), account.id, row).is_err()
        );
        for mutation in 0..5 {
            let mut changed = state.clone();
            let m = row_mut(&mut changed, account.id);
            match mutation {
                0 => m.role = Role::User,
                1 => m.delivery = Delivery::Unknown,
                2 => m.member = Some(account.id),
                3 => m.dot_observation.as_mut().unwrap().verified_created_at = None,
                4 => {
                    m.dot_observation
                        .as_mut()
                        .unwrap()
                        .non_file_attachments
                        .as_mut()
                        .unwrap()
                        .threads = 2
                }
                _ => unreachable!(),
            }
            assert!(TaskInspectReview::prepare(&changed, &credentials, account.id, row).is_err());
        }
        let mut duplicate = state.clone();
        let mut second = row_mut(&mut duplicate, account.id).clone();
        second.id = Id::new_v4();
        second.delivery = Delivery::Unknown;
        duplicate
            .conversations
            .get_mut(&account.id)
            .unwrap()
            .messages
            .push(second);
        assert!(TaskInspectReview::prepare(&duplicate, &credentials, account.id, row).is_err());
        let mut deleted = state.clone();
        let tombstone = crate::dot_tombstone::RemoteTombstone::from_wire(
            &account,
            &json!({
                "id":"fixture-message","room_id":"fixture-room","deleted_at":"2026-01-01T00:00:06Z"
            }),
        )
        .unwrap()
        .unwrap();
        deleted.dot_tombstones.insert(&account, tombstone).unwrap();
        assert!(TaskInspectReview::prepare(&deleted, &credentials, account.id, row).is_err());
        // Public fixed-origin worker is safe to test with cancellation
        // already signalled: it must not open a single network connection.
        assert!(matches!(
            worker(&state, &credentials, account.id, row).read(&AtomicBool::new(true)),
            Err(Error::Cancelled)
        ));
    }

    #[test]
    fn attached_task_fresh_bad_attachment_or_identity_never_contacts_task_backend() {
        let (state, credentials, account, row) = fixture();
        let mut bad = Vec::new();
        for mutation in 0..12 {
            let mut wire = message_wire();
            match mutation {
                0 => {
                    wire["content"]["attachments"] = json!([{"type":"thread","thread_id":"task-thread-private"},{"type":"thread","thread_id":"another-thread"}])
                }
                1 => wire["content"]["attachments"][0]["thread_id"] = json!("%2F.."),
                2 => wire["content"]["attachments"][0]["threadId"] = json!("different-thread"),
                3 => wire["content"]["attachments"][0]["file_id"] = json!("file"),
                4 => wire["content"]["attachments"][0]["thread_id"] = Value::Null,
                5 => wire["room_id"] = json!("foreign-room"),
                6 => wire["account_id"] = json!("foreign-workspace"),
                7 => wire["account_user_id"] = json!("fixture-human"),
                8 => wire["content"]["text"] = json!("Changed content"),
                9 => wire["created_at"] = json!("2026-01-01T00:00:05Z"),
                10 => wire["updated_at"] = json!("2026-01-01T00:00:07Z"),
                11 => wire["deleted_at"] = json!("2026-01-01T00:00:07Z"),
                _ => unreachable!(),
            }
            bad.push(around(wire));
        }
        let mut contradictory = message_wire();
        contradictory["message_id"] = json!("other-message");
        bad.push(around(contradictory));
        bad.push(json!({"items":[message_wire(),message_wire()]}));
        bad.push(json!({"items":[]}));
        for wire in bad {
            let result = run(
                &state,
                &credentials,
                account.id,
                row,
                room_steps(wire),
                vec![],
                &AtomicBool::new(false),
            );
            assert!(
                result.is_err(),
                "unverified attachment must not inspect task"
            );
        }
    }

    #[test]
    fn attached_task_foreign_or_oversized_responses_and_redirect_fail_closed() {
        let (state, credentials, account, row) = fixture();
        for mutation in 0..8 {
            let mut bad = metadata();
            match mutation {
                0 => bad["thread"]["id"] = json!("foreign-thread"),
                1 => bad["account_id"] = json!("foreign-workspace"),
                2 => bad["thread"]["account_id"] = json!("foreign-workspace"),
                3 => bad["accountId"] = json!("foreign-workspace"),
                4 => {
                    bad.as_object_mut().unwrap().remove("account_id");
                    bad["accountId"] = json!("foreign-workspace");
                }
                5 => {
                    bad["thread"].as_object_mut().unwrap().remove("account_id");
                    bad["thread"]["accountId"] = json!("foreign-workspace");
                }
                6 => bad["threadId"] = json!("foreign-thread"),
                7 => bad["thread"]["thread_id"] = json!("foreign-thread"),
                _ => unreachable!(),
            }
            let result = run(
                &state,
                &credentials,
                account.id,
                row,
                room_steps(around(message_wire())),
                vec![Step::json(TASK, bad)],
                &AtomicBool::new(false),
            );
            assert!(result.is_err());
        }
        let huge = Step {
            path: TASK,
            status: "200 OK",
            body: vec![b' '; MAX_TASK_RESPONSE as usize + 1],
            redirect: None,
            cancel: None,
        };
        assert!(matches!(
            run(
                &state,
                &credentials,
                account.id,
                row,
                room_steps(around(message_wire())),
                vec![huge],
                &AtomicBool::new(false)
            ),
            Err(Error::Limit)
        ));
        for mutation in 0..8 {
            let mut bad = latest_turn();
            match mutation {
                0 => bad["threadId"] = json!("other-thread"),
                1 => bad["data"][0]["threadId"] = json!("other-thread"),
                2 => bad["data"][0]["id"] = json!("../invalid"),
                3 => {
                    bad["data"] =
                        json!([{"id":"one","status":"completed"},{"id":"two","status":"completed"}])
                }
                4 => bad["accountId"] = json!("foreign-workspace"),
                5 => {
                    bad.as_object_mut().unwrap().remove("account_id");
                    bad["accountId"] = json!("foreign-workspace");
                }
                6 => bad["data"][0]["accountId"] = json!("foreign-workspace"),
                7 => bad["data"][0]["thread_id"] = json!("other-thread"),
                _ => unreachable!(),
            }
            assert!(
                run(
                    &state,
                    &credentials,
                    account.id,
                    row,
                    room_steps(around(message_wire())),
                    vec![Step::json(TASK, metadata()), Step::json(TURN, bad)],
                    &AtomicBool::new(false)
                )
                .is_err()
            );
        }
        let foreign = Server::start(vec![], false, false);
        let redirect = Step {
            path: TASK,
            status: "302 Found",
            body: vec![],
            redirect: Some(format!("{}steal", foreign.url)),
            cancel: None,
        };
        let result = run(
            &state,
            &credentials,
            account.id,
            row,
            room_steps(around(message_wire())),
            vec![redirect],
            &AtomicBool::new(false),
        );
        foreign.finish(); // no cross-origin credential request
        assert!(result.is_err());
    }

    #[test]
    fn attached_task_known_latest_turn_does_not_promote_unknown_active_flags() {
        let (state, credentials, account, row) = fixture();
        for flags in [
            json!([null]),
            json!([{}]),
            json!([123]),
            json!(["unknown"]),
            json!([{"type":"future-flag"}]),
        ] {
            let mut doc = metadata();
            doc["thread"]["status"]["activeFlags"] = flags;
            let result = run(
                &state,
                &credentials,
                account.id,
                row,
                room_steps(around(message_wire())),
                vec![Step::json(TASK, doc), Step::json(TURN, latest_turn())],
                &AtomicBool::new(false),
            )
            .unwrap();
            assert_eq!(result.thread_status(), ThreadStatus::Unknown);
            assert_eq!(result.latest_turn_status(), LatestTurnStatus::Completed);
        }
        let mut doc = metadata();
        doc["thread"]["status"]["activeFlags"] = json!([]);
        let mut latest = latest_turn();
        latest["data"][0]["status"] = json!("needsInput");
        let result = run(
            &state,
            &credentials,
            account.id,
            row,
            room_steps(around(message_wire())),
            vec![Step::json(TASK, doc), Step::json(TURN, latest)],
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(result.thread_status(), ThreadStatus::Active);
        assert_eq!(result.latest_turn_status(), LatestTurnStatus::NeedsInput);
        let mut malformed = metadata();
        malformed["thread"]["status"]["activeFlags"] = json!({"invalid":true});
        assert!(
            run(
                &state,
                &credentials,
                account.id,
                row,
                room_steps(around(message_wire())),
                vec![Step::json(TASK, malformed)],
                &AtomicBool::new(false)
            )
            .is_err()
        );
    }

    #[test]
    fn attached_task_unknown_and_hidden_title_omitted_and_cancellation_stops_next_get() {
        let (state, credentials, account, row) = fixture();
        let unknown = json!({"thread":{"id":"task-thread-private","name":"task-thread-private","status":{"type":"active"}}});
        let result = run(
            &state,
            &credentials,
            account.id,
            row,
            room_steps(around(message_wire())),
            vec![
                Step::json(TASK, unknown),
                Step::json(TURN, json!({"data":[]})),
            ],
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(result.title(), None);
        assert_eq!(result.thread_status(), ThreadStatus::Unknown);
        assert_eq!(result.latest_turn_status(), LatestTurnStatus::Unknown);
        for title in [
            "control\nname",
            "https://external.invalid",
            "Bearer synthetic-secret",
            "fixture-message",
            "SECRET token",
            "task-turn-private",
            "file/path",
            "visible\u{202e}hidden",
            SECRET,
        ] {
            assert!(
                safe_title(title, &["fixture-message", "task-turn-private"], SECRET).is_none(),
                "{title}"
            );
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let mut rooms = room_steps(around(message_wire()));
        rooms.last_mut().unwrap().cancel = Some(cancel.clone());
        assert!(matches!(
            run(
                &state,
                &credentials,
                account.id,
                row,
                rooms,
                vec![],
                &cancel
            ),
            Err(Error::Cancelled)
        ));
        let cancel = Arc::new(AtomicBool::new(false));
        let mut task = Step::json(TASK, metadata());
        task.cancel = Some(cancel.clone());
        assert!(matches!(
            run(
                &state,
                &credentials,
                account.id,
                row,
                room_steps(around(message_wire())),
                vec![task],
                &cancel
            ),
            Err(Error::Cancelled)
        ));
    }
}
