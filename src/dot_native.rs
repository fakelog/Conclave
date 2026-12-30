//! Source-derived, explicit Dot App-Server thread and text-turn operations.
//! MIT BotArk dotClient.ts: initialize, thread/start, thread/resume, thread/read,
//! turn/start, turn/interrupt and notifications. No implicit thread creation,
//! fallback, approval overrides, local tool execution, credential retrieval or retry.
use crate::{
    Account, Adapter, Error, Id, Provider, Result,
    dot::valid_id,
    websocket::{Endpoint, Incoming, Socket},
};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

const MAX_FRAMES: usize = 4096;
const MAX_EARLY: usize = 32;
const MAX_EARLY_BYTES: usize = 2 * 1024 * 1024;
const MAX_ITEMS: usize = 128;
const MAX_TEXT: usize = 256 * 1024;
const DEADLINE: Duration = Duration::from_secs(120);
const INTERRUPT_DEADLINE: Duration = Duration::from_secs(20);

fn valid_option(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.len() <= max
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// Explicit account-local native thread selection. Never infer from a Calpico room.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NativeThreadTarget {
    account: Id,
    thread: String,
}
impl NativeThreadTarget {
    pub fn new(a: &Account, thread: &str) -> Result<Self> {
        Self::validate_account(a)?;
        if !valid_id(thread)
            || a.remote_room.as_deref() == Some(thread)
            || a.remote_profile.as_deref() == Some(thread)
        {
            return Err(Error::Invalid("explicit native thread ID"));
        }
        Ok(Self {
            account: a.id,
            thread: thread.into(),
        })
    }
    fn validate_account(a: &Account) -> Result<()> {
        if a.provider != Provider::Dot || a.proxy.is_some() || a.dot_account_id.is_some() {
            return Err(Error::Unsupported);
        }
        Ok(())
    }
    pub fn account(&self) -> Id {
        self.account
    }
    pub fn thread(&self) -> &str {
        &self.thread
    }
    fn verify(&self, a: &Account) -> Result<()> {
        if &Self::new(a, self.thread())? != self {
            return Err(Error::Conflict);
        }
        Ok(())
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NativeThreadObservation {
    pub target: NativeThreadTarget,
    /// Raw observed status from thread.status.type, not a local prediction.
    pub status: String,
}
pub struct NativeTurnDraft {
    target: NativeThreadTarget,
    model: String,
    effort: String,
    text: String,
}
impl NativeTurnDraft {
    pub fn new(target: NativeThreadTarget, model: &str, effort: &str, text: &str) -> Result<Self> {
        if !valid_option(model, 160) || !valid_option(effort, 64) {
            return Err(Error::Invalid("explicit native model and effort"));
        }
        if text.trim().is_empty()
            || text.len() > MAX_TEXT
            || text
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\t' | '\r'))
        {
            return Err(Error::Invalid("native turn text"));
        }
        Ok(Self {
            target,
            model: model.into(),
            effort: effort.into(),
            text: text.into(),
        })
    }
    pub fn target(&self) -> &NativeThreadTarget {
        &self.target
    }
    pub(crate) fn matches_literal(&self, model: &str, effort: &str, prompt: &str) -> bool {
        self.model == model && self.effort == effort && self.text == prompt
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NativeToolObservation {
    pub item_id: String,
    /// An untrusted remote item type or tool name. Never executed locally.
    pub name: String,
    /// Completion of an item does not establish tool success.
    pub completed: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NativeMessageObservation {
    pub item_id: String,
    pub text: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NativeTurnObservation {
    pub target: NativeThreadTarget,
    pub turn_id: String,
    pub messages: Vec<NativeMessageObservation>,
    pub tools: Vec<NativeToolObservation>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum NativeTurnEvent {
    /// Only emitted after the turn/start RPC returns an exact server ID.
    Accepted {
        turn_id: String,
    },
    /// Cumulative text for this exact assistant item (not combined with other items).
    Message(NativeMessageObservation),
    Tool(NativeToolObservation),
    /// Exact same-socket interrupt status; acknowledgement alone is not confirmation.
    InterruptStatus {
        turn_id: String,
        status: NativeInterruptStatus,
    },
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum NativeInterruptStatus {
    RequestSent,
    Acknowledged,
    ConfirmedInterrupted,
    RemoteCompleted,
    RemoteFailed,
}

struct Session {
    ws: Socket,
    deadline: Instant,
    remaining: usize,
}
impl Session {
    fn new(ws: Socket) -> Self {
        Self {
            ws,
            deadline: Instant::now() + DEADLINE,
            remaining: MAX_FRAMES,
        }
    }
    fn guard(&self, cancel: &AtomicBool) -> Result<()> {
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        if Instant::now() >= self.deadline {
            return Err(Error::Transport);
        }
        Ok(())
    }
    fn send(&mut self, value: Value, cancel: &AtomicBool) -> Result<()> {
        self.guard(cancel)?;
        self.ws.send_text(value.to_string())
    }
    fn read(&mut self, cancel: &AtomicBool) -> Result<Value> {
        loop {
            self.guard(cancel)?;
            if self.remaining == 0 {
                return Err(Error::Limit);
            }
            self.remaining -= 1;
            match self.ws.read()? {
                Incoming::Idle => continue,
                Incoming::Closed => return Err(Error::Transport),
                Incoming::Binary(_) => return Err(Error::Protocol),
                Incoming::Text(text) => {
                    let v: Value = serde_json::from_str(&text).map_err(|_| Error::Protocol)?;
                    if v.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
                        return Err(Error::Protocol);
                    }
                    // Server requests (including approvals) are never answered.
                    if v.get("id").is_some() && v.get("method").is_some() {
                        return Err(Error::Unsupported);
                    }
                    return Ok(v);
                }
            }
        }
    }
    fn request(&mut self, id: u64, method: &str, params: Value, cancel: &AtomicBool) -> Result<()> {
        self.send(
            json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}),
            cancel,
        )
    }
    fn response(v: &Value, expected: u64) -> Result<Option<Value>> {
        let Some(id) = v.get("id") else {
            return Ok(None);
        };
        if id.as_u64() != Some(expected) {
            return Err(Error::Conflict);
        }
        if let Some(err) = v.get("error") {
            return Err(remote_failure(Some(err)));
        }
        v.get("result").cloned().map(Some).ok_or(Error::Protocol)
    }
    fn call(&mut self, id: u64, method: &str, params: Value, cancel: &AtomicBool) -> Result<Value> {
        self.request(id, method, params, cancel)?;
        loop {
            if let Some(v) = Self::response(&self.read(cancel)?, id)? {
                return Ok(v);
            }
        }
    }
    fn initialize(&mut self, cancel: &AtomicBool) -> Result<()> {
        self.call(1, "initialize", json!({"clientInfo":{"name":"conclave","title":"Conclave","version":env!("CARGO_PKG_VERSION")},"capabilities":{"experimentalApi":true}}), cancel)?;
        self.send(json!({"jsonrpc":"2.0","method":"initialized"}), cancel)
    }
    fn read_bound(
        &mut self,
        id: u64,
        target: &NativeThreadTarget,
        cancel: &AtomicBool,
    ) -> Result<NativeThreadObservation> {
        let v = self.call(
            id,
            "thread/read",
            json!({"threadId":target.thread()}),
            cancel,
        )?;
        if observed_thread_id(&v)? != target.thread() {
            return Err(Error::Conflict);
        }
        let status = v
            .pointer("/thread/status/type")
            .and_then(Value::as_str)
            .filter(|s| valid_id(s))
            .ok_or(Error::Protocol)?;
        Ok(NativeThreadObservation {
            target: target.clone(),
            status: status.into(),
        })
    }
    fn thread_read(
        &mut self,
        target: &NativeThreadTarget,
        cancel: &AtomicBool,
    ) -> Result<NativeThreadObservation> {
        self.initialize(cancel)?;
        self.read_bound(2, target, cancel)
    }
    fn thread_start(
        &mut self,
        a: &Account,
        model: &str,
        cancel: &AtomicBool,
    ) -> Result<NativeThreadObservation> {
        NativeThreadTarget::validate_account(a)?;
        if !valid_option(model, 160) {
            return Err(Error::Invalid("explicit native model"));
        }
        self.initialize(cancel)?;
        // No approvalPolicy override; preserve server policy. Never retry creation.
        let created = self.call(
            2,
            "thread/start",
            json!({"model":model,"serviceTier":"fast"}),
            cancel,
        )?;
        let target = NativeThreadTarget::new(a, observed_thread_id(&created)?)?;
        self.read_bound(3, &target, cancel)
    }
    fn thread_resume(
        &mut self,
        target: &NativeThreadTarget,
        model: &str,
        cancel: &AtomicBool,
    ) -> Result<NativeThreadObservation> {
        if !valid_option(model, 160) {
            return Err(Error::Invalid("explicit native model"));
        }
        self.initialize(cancel)?;
        // Never substitute a different ID, read-only fallback, or silently start another thread.
        let resumed = self.call(
            2,
            "thread/resume",
            json!({"threadId":target.thread(),"model":model,"serviceTier":"fast"}),
            cancel,
        )?;
        if observed_thread_id(&resumed)? != target.thread() {
            return Err(Error::Conflict);
        }
        self.read_bound(3, target, cancel)
    }
    fn turn(
        &mut self,
        draft: &NativeTurnDraft,
        cancel: &AtomicBool,
        event: impl FnMut(NativeTurnEvent),
    ) -> Result<NativeTurnObservation> {
        let observed = self.thread_read(draft.target(), cancel)?;
        self.turn_bound(3, observed, draft, cancel, event)
    }
    fn turn_resumed(
        &mut self,
        draft: &NativeTurnDraft,
        cancel: &AtomicBool,
        event: impl FnMut(NativeTurnEvent),
    ) -> Result<NativeTurnObservation> {
        let observed = self.thread_resume(draft.target(), &draft.model, cancel)?;
        self.turn_bound(4, observed, draft, cancel, event)
    }
    fn turn_bound(
        &mut self,
        start_id: u64,
        observed: NativeThreadObservation,
        draft: &NativeTurnDraft,
        cancel: &AtomicBool,
        mut event: impl FnMut(NativeTurnEvent),
    ) -> Result<NativeTurnObservation> {
        if observed.target != draft.target
            || !matches!(observed.status.as_str(), "idle" | "ready" | "completed")
        {
            return Err(Error::Conflict);
        }
        // Existing thread only. Never disable approvals or set a sandbox policy.
        self.request(
            start_id,
            "turn/start",
            json!({
                "threadId": draft.target.thread(),
                "input":[{"type":"text","text":draft.text}],
                "model":draft.model,"effort":draft.effort,"serviceTier":"fast"
            }),
            cancel,
        )?;
        let mut early = Vec::new();
        let mut early_bytes = 0usize;
        let accepted = loop {
            let frame = self.read(cancel)?;
            if let Some(result) = Self::response(&frame, start_id)? {
                if result
                    .get("threadId")
                    .is_some_and(|v| v.as_str() != Some(draft.target.thread()))
                {
                    return Err(Error::Conflict);
                }
                break result
                    .pointer("/turn/id")
                    .and_then(Value::as_str)
                    .filter(|s| valid_id(s))
                    .ok_or(Error::Protocol)?
                    .to_owned();
            }
            // A bounded buffer handles notifications before the start response.
            // Do not treat unrelated 'started' as an accepted turn.
            let size = serde_json::to_vec(&frame)
                .map_err(|_| Error::Protocol)?
                .len();
            early_bytes = early_bytes.checked_add(size).ok_or(Error::Limit)?;
            if early.len() == MAX_EARLY || early_bytes > MAX_EARLY_BYTES {
                return Err(Error::Limit);
            }
            early.push(frame);
        };
        let mut state = TurnState::new(draft.target.clone(), accepted.clone());
        event(NativeTurnEvent::Accepted { turn_id: accepted });
        for frame in early {
            // Early frames were already received before acceptance; account for
            // an exact terminal signal before issuing a now-obsolete interrupt.
            if state.observe(frame, &mut event)? {
                return Ok(state.finish());
            }
        }
        loop {
            if cancel.load(Ordering::Acquire) {
                return self.interrupt(start_id + 1, &state, &mut event);
            }
            let frame = match self.read(cancel) {
                Err(Error::Cancelled) => return self.interrupt(start_id + 1, &state, &mut event),
                other => other?,
            };
            if frame.get("id").is_some() {
                return Err(Error::Conflict);
            }
            if state.observe(frame, &mut event)? {
                return Ok(state.finish());
            }
        }
    }
    /// Only called after the exact start response was accepted on this socket.
    /// Local cancellation disarms ordinary reads, not this bounded, single
    /// interrupt. An ack alone is not a confirmed remote terminal transition.
    fn interrupt<F: FnMut(NativeTurnEvent)>(
        &mut self,
        id: u64,
        state: &TurnState,
        event: &mut F,
    ) -> Result<NativeTurnObservation> {
        let cancel_interrupt = AtomicBool::new(false);
        self.deadline = self.deadline.min(Instant::now() + INTERRUPT_DEADLINE);
        let target = &state.result.target;
        let turn_id = &state.result.turn_id;
        let emit = |event: &mut F, status| {
            event(NativeTurnEvent::InterruptStatus {
                turn_id: turn_id.clone(),
                status,
            })
        };
        self.request(
            id,
            "turn/interrupt",
            json!({"threadId":target.thread(),"turnId":turn_id}),
            &cancel_interrupt,
        )?;
        emit(event, NativeInterruptStatus::RequestSent);
        let mut acknowledged = false;
        loop {
            let frame = self.read(&cancel_interrupt)?;
            if let Some(result) = Self::response(&frame, id)? {
                if acknowledged {
                    return Err(Error::Conflict);
                }
                if result
                    .get("threadId")
                    .is_some_and(|v| v.as_str() != Some(target.thread()))
                    || result
                        .get("turnId")
                        .is_some_and(|v| v.as_str() != Some(turn_id))
                    || result
                        .pointer("/turn/id")
                        .is_some_and(|v| v.as_str() != Some(turn_id))
                {
                    return Err(Error::Conflict);
                }
                if !result.is_null() && !result.is_object() {
                    return Err(Error::Protocol);
                }
                acknowledged = true;
                emit(event, NativeInterruptStatus::Acknowledged);
                continue;
            }
            if let Some(terminal) = interrupt_terminal(&frame, target, turn_id)? {
                emit(event, terminal);
                // Preserve the local cancellation result; status event distinguishes
                // confirmed interrupted from a completion/failure racing the stop.
                return Err(Error::Cancelled);
            }
        }
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        self.ws.close();
    }
}
fn observed_thread_id(v: &Value) -> Result<&str> {
    let id = v
        .pointer("/thread/id")
        .and_then(Value::as_str)
        .filter(|s| valid_id(s))
        .ok_or(Error::Protocol)?;
    if v.get("threadId").is_some_and(|x| x.as_str() != Some(id)) {
        return Err(Error::Conflict);
    }
    Ok(id)
}
fn interrupt_terminal(
    frame: &Value,
    target: &NativeThreadTarget,
    turn_id: &str,
) -> Result<Option<NativeInterruptStatus>> {
    let method = frame
        .get("method")
        .and_then(Value::as_str)
        .ok_or(Error::Protocol)?;
    if !matches!(method, "turn/completed" | "turn/failed" | "error") {
        return Ok(None);
    }
    let p = frame
        .get("params")
        .and_then(Value::as_object)
        .ok_or(Error::Protocol)?;
    if p.get("threadId").and_then(Value::as_str) != Some(target.thread()) {
        return Ok(None);
    }
    let direct = p.get("turnId").and_then(Value::as_str);
    let nested = p
        .get("turn")
        .and_then(|v| v.get("id"))
        .and_then(Value::as_str);
    if direct.is_some() && nested.is_some() && direct != nested {
        return Err(Error::Conflict);
    }
    if direct.or(nested) != Some(turn_id) {
        return Ok(None);
    }
    Ok(match method {
        "turn/completed" => {
            let turn = p.get("turn").ok_or(Error::Protocol)?;
            Some(if turn.get("error").is_some_and(|v| !v.is_null()) {
                NativeInterruptStatus::RemoteFailed
            } else {
                match turn.get("status").and_then(Value::as_str) {
                    Some("interrupted" | "cancelled" | "canceled") => {
                        NativeInterruptStatus::ConfirmedInterrupted
                    }
                    Some("completed") => NativeInterruptStatus::RemoteCompleted,
                    Some("failed") => NativeInterruptStatus::RemoteFailed,
                    _ => return Err(Error::Protocol),
                }
            })
        }
        "turn/failed" => Some(NativeInterruptStatus::RemoteFailed),
        "error"
            if p.get("willRetry").and_then(Value::as_bool) == Some(false)
                || p.get("will_retry").and_then(Value::as_bool) == Some(false) =>
        {
            Some(NativeInterruptStatus::RemoteFailed)
        }
        _ => None,
    })
}
fn remote_failure(error: Option<&Value>) -> Error {
    // Classify, never expose potentially sensitive raw remote errors.
    let Some(e) = error else {
        return Error::Http(502);
    };
    let info = e
        .get("codexErrorInfo")
        .or_else(|| e.get("codex_error_info"))
        .or_else(|| e.get("code"));
    let text = e
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_ascii_lowercase();
    let info = info
        .map(Value::to_string)
        .unwrap_or_default()
        .to_ascii_lowercase();
    if ["rate_limit", "usage_limit", "quota", "insufficient", "429"]
        .iter()
        .any(|x| info.contains(x))
        || ["429", "rate limit", "usage limit"]
            .iter()
            .any(|x| text.contains(x))
    {
        Error::Http(429)
    } else {
        Error::Http(502)
    }
}

struct TurnState {
    result: NativeTurnObservation,
    messages: BTreeMap<String, usize>,
    tools: BTreeMap<String, usize>,
    total_text: usize,
}
impl TurnState {
    fn new(target: NativeThreadTarget, turn_id: String) -> Self {
        Self {
            result: NativeTurnObservation {
                target,
                turn_id,
                messages: Vec::new(),
                tools: Vec::new(),
            },
            messages: BTreeMap::new(),
            tools: BTreeMap::new(),
            total_text: 0,
        }
    }
    fn finish(self) -> NativeTurnObservation {
        self.result
    }
    fn observe(&mut self, frame: Value, event: &mut impl FnMut(NativeTurnEvent)) -> Result<bool> {
        let Some(method) = frame.get("method").and_then(Value::as_str) else {
            return Err(Error::Protocol);
        };
        if !matches!(
            method,
            "turn/started"
                | "item/started"
                | "item/agentMessage/delta"
                | "item/completed"
                | "turn/completed"
                | "turn/failed"
                | "error"
        ) {
            return Ok(false);
        }
        let p = frame
            .get("params")
            .and_then(Value::as_object)
            .ok_or(Error::Protocol)?;
        // Only exact thread AND turn correlation may affect this result.
        // Foreign or not-yet-known notifications have no effect.
        if p.get("threadId").and_then(Value::as_str) != Some(self.result.target.thread()) {
            return Ok(false);
        }
        let direct = p.get("turnId").and_then(Value::as_str);
        let nested = p
            .get("turn")
            .and_then(|v| v.get("id"))
            .and_then(Value::as_str);
        if direct.is_some() && nested.is_some() && direct != nested {
            return Err(Error::Conflict);
        }
        if direct.or(nested) != Some(self.result.turn_id.as_str()) {
            return Ok(false);
        }
        match method {
            "turn/started" => {}
            "turn/completed" => {
                let turn = p.get("turn").ok_or(Error::Protocol)?;
                if let Some(err) = turn.get("error").filter(|v| !v.is_null()) {
                    return Err(remote_failure(Some(err)));
                }
                match turn.get("status").and_then(Value::as_str) {
                    Some("completed") => return Ok(true),
                    Some("interrupted" | "cancelled" | "canceled") => return Err(Error::Cancelled),
                    Some("failed") => return Err(Error::Http(502)),
                    _ => return Err(Error::Protocol),
                }
            }
            "turn/failed" => return Err(remote_failure(p.get("error"))),
            "error" => {
                if p.get("willRetry").and_then(Value::as_bool) == Some(false)
                    || p.get("will_retry").and_then(Value::as_bool) == Some(false)
                {
                    return Err(remote_failure(p.get("error")));
                }
            }
            "item/started" | "item/completed" => {
                let item = p.get("item").ok_or(Error::Protocol)?;
                let kind = item
                    .get("type")
                    .and_then(Value::as_str)
                    .filter(|s| valid_id(s))
                    .ok_or(Error::Protocol)?;
                if matches!(kind, "userMessage" | "reasoning") {
                    return Ok(false);
                }
                let id = item
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|s| valid_id(s))
                    .ok_or(Error::Protocol)?;
                let completed = method == "item/completed";
                if kind == "agentMessage" {
                    if self.tools.contains_key(id) {
                        return Err(Error::Conflict);
                    }
                    let i = self.message_index(id)?;
                    if completed {
                        let final_text = item
                            .get("text")
                            .and_then(Value::as_str)
                            .ok_or(Error::Protocol)?;
                        let old = &self.result.messages[i].text;
                        if !final_text.starts_with(old) {
                            return Err(Error::Conflict);
                        }
                        let suffix = &final_text[old.len()..];
                        self.add(i, suffix, event)?;
                    }
                } else {
                    if self.messages.contains_key(id) {
                        return Err(Error::Conflict);
                    }
                    let i = if let Some(&i) = self.tools.get(id) {
                        i
                    } else {
                        self.item_limit()?;
                        let name = item
                            .get("tool")
                            .and_then(Value::as_str)
                            .filter(|s| {
                                s.len() <= 128 && !s.chars().any(char::is_control) && !s.is_empty()
                            })
                            .unwrap_or(kind);
                        let i = self.result.tools.len();
                        self.tools.insert(id.into(), i);
                        self.result.tools.push(NativeToolObservation {
                            item_id: id.into(),
                            name: name.into(),
                            completed: false,
                        });
                        i
                    };
                    let tool = &mut self.result.tools[i];
                    tool.completed |= completed;
                    event(NativeTurnEvent::Tool(tool.clone()));
                }
            }
            "item/agentMessage/delta" => {
                let id = p
                    .get("itemId")
                    .and_then(Value::as_str)
                    .filter(|s| valid_id(s))
                    .ok_or(Error::Protocol)?;
                if self.tools.contains_key(id) {
                    return Err(Error::Conflict);
                }
                let delta = p
                    .get("delta")
                    .and_then(Value::as_str)
                    .ok_or(Error::Protocol)?;
                let i = self.message_index(id)?;
                self.add(i, delta, event)?;
            }
            _ => unreachable!(),
        }
        Ok(false)
    }
    fn item_limit(&self) -> Result<()> {
        if self.messages.len() + self.tools.len() >= MAX_ITEMS {
            return Err(Error::Limit);
        }
        Ok(())
    }
    fn message_index(&mut self, id: &str) -> Result<usize> {
        if let Some(&i) = self.messages.get(id) {
            return Ok(i);
        }
        self.item_limit()?;
        let i = self.result.messages.len();
        self.messages.insert(id.into(), i);
        self.result.messages.push(NativeMessageObservation {
            item_id: id.into(),
            text: String::new(),
        });
        Ok(i)
    }
    fn add(
        &mut self,
        i: usize,
        delta: &str,
        event: &mut impl FnMut(NativeTurnEvent),
    ) -> Result<()> {
        self.total_text = self
            .total_text
            .checked_add(delta.len())
            .ok_or(Error::Limit)?;
        if self.total_text > MAX_TEXT {
            return Err(Error::Limit);
        }
        self.result.messages[i].text.push_str(delta);
        event(NativeTurnEvent::Message(self.result.messages[i].clone()));
        Ok(())
    }
}

impl Adapter {
    fn native_session(
        a: &Account,
        secret: Option<&str>,
        target: &NativeThreadTarget,
        cancel: &AtomicBool,
    ) -> Result<Session> {
        target.verify(a)?;
        Self::native_account_session(a, secret, cancel)
    }
    fn native_account_session(
        a: &Account,
        secret: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<Session> {
        NativeThreadTarget::validate_account(a)?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        Ok(Session::new(Socket::connect(
            Endpoint::dot_app_server(Self::cred(a, secret)?)?,
            None,
        )?))
    }
    /// Read exactly the explicitly supplied existing native thread.
    pub fn dot_native_thread_read(
        &self,
        a: &Account,
        secret: Option<&str>,
        target: &NativeThreadTarget,
        cancel: &AtomicBool,
    ) -> Result<NativeThreadObservation> {
        Self::native_session(a, secret, target, cancel)?.thread_read(target, cancel)
    }
    /// Explicit fresh thread creation followed by exact ID readback. A lost
    /// response may leave an orphan remote thread; do not retry automatically.
    pub fn dot_native_thread_start(
        &self,
        a: &Account,
        secret: Option<&str>,
        model: &str,
        cancel: &AtomicBool,
    ) -> Result<NativeThreadObservation> {
        if !valid_option(model, 160) {
            return Err(Error::Invalid("explicit native model"));
        }
        Self::native_account_session(a, secret, cancel)?.thread_start(a, model, cancel)
    }
    /// Explicit existing-thread resume with matching server ID and same-socket readback.
    pub fn dot_native_thread_resume(
        &self,
        a: &Account,
        secret: Option<&str>,
        target: &NativeThreadTarget,
        model: &str,
        cancel: &AtomicBool,
    ) -> Result<NativeThreadObservation> {
        if !valid_option(model, 160) {
            return Err(Error::Invalid("explicit native model"));
        }
        Self::native_session(a, secret, target, cancel)?.thread_resume(target, model, cancel)
    }
    /// One explicitly requested text turn; after accepted remote ID only, a local
    /// stop requests one exact same-socket interrupt. See status event for certainty.
    pub fn dot_native_turn(
        &self,
        a: &Account,
        secret: Option<&str>,
        draft: &NativeTurnDraft,
        cancel: &AtomicBool,
        event: impl FnMut(NativeTurnEvent),
    ) -> Result<NativeTurnObservation> {
        Self::native_session(a, secret, draft.target(), cancel)?.turn(draft, cancel, event)
    }
    /// Resume, exact read and send on a single socket. Never falls back to thread creation.
    pub fn dot_native_turn_resumed(
        &self,
        a: &Account,
        secret: Option<&str>,
        draft: &NativeTurnDraft,
        cancel: &AtomicBool,
        event: impl FnMut(NativeTurnEvent),
    ) -> Result<NativeTurnObservation> {
        Self::native_session(a, secret, draft.target(), cancel)?.turn_resumed(draft, cancel, event)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        net::{TcpListener, TcpStream},
        thread,
    };
    use tungstenite::{
        Message, WebSocket,
        handshake::server::{Request, Response},
    };

    type Ws = WebSocket<TcpStream>;
    fn recv(ws: &mut Ws) -> Value {
        serde_json::from_str(&ws.read().unwrap().into_text().unwrap()).unwrap()
    }
    fn push(ws: &mut Ws, v: Value) {
        ws.send(Message::Text(v.to_string().into())).unwrap();
    }
    fn note(ws: &mut Ws, method: &str, params: Value) {
        push(ws, json!({"jsonrpc":"2.0","method":method,"params":params}));
    }
    fn result(ws: &mut Ws, id: u64, result: Value) {
        push(ws, json!({"jsonrpc":"2.0","id":id,"result":result}));
    }
    fn account() -> Account {
        Account::new(
            "native",
            Provider::Dot,
            "https://chatgpt.com/backend-api",
            "",
        )
        .unwrap()
    }
    fn draft() -> NativeTurnDraft {
        NativeTurnDraft::new(
            NativeThreadTarget::new(&account(), "th-native").unwrap(),
            "gpt-6-astra",
            "medium",
            "hello",
        )
        .unwrap()
    }
    fn spawn_initialized_fixture(
        run: impl FnOnce(&mut Ws) + Send + 'static,
    ) -> (std::net::SocketAddr, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (tcp, _) = listener.accept().unwrap();
            tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            tcp.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut ws = tungstenite::accept_hdr_with_config(
                tcp,
                |req: &Request, mut resp: Response| {
                    assert_eq!(req.headers()["origin"], "https://chatgpt.com");
                    assert_eq!(
                        req.headers()["sec-websocket-protocol"],
                        "codex-app-server, codex-client.browser, openai-bearer.fixture-token"
                    );
                    resp.headers_mut().insert(
                        "sec-websocket-protocol",
                        "codex-app-server".parse().unwrap(),
                    );
                    Ok(resp)
                },
                Some(crate::websocket::config()),
            )
            .unwrap();
            assert_eq!(
                recv(&mut ws),
                json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"clientInfo":{"name":"conclave","title":"Conclave","version":env!("CARGO_PKG_VERSION")},"capabilities":{"experimentalApi":true}}})
            );
            result(&mut ws, 1, json!({}));
            assert_eq!(
                recv(&mut ws),
                json!({"jsonrpc":"2.0","method":"initialized"})
            );
            run(&mut ws);
        });
        (addr, server)
    }
    fn connect_fixture(addr: std::net::SocketAddr) -> Session {
        Session::new(Socket::connect(Endpoint::dot_fixture(addr, "fixture-token"), None).unwrap())
    }
    fn initialized_fixture(
        run: impl FnOnce(&mut Ws) + Send + 'static,
    ) -> (Session, thread::JoinHandle<()>) {
        let (addr, server) = spawn_initialized_fixture(run);
        (connect_fixture(addr), server)
    }
    fn fixture(
        thread_id: &'static str,
        status: &'static str,
        run: impl FnOnce(&mut Ws) + Send + 'static,
    ) -> (Session, thread::JoinHandle<()>) {
        initialized_fixture(move |ws| {
            assert_eq!(
                recv(ws),
                json!({"jsonrpc":"2.0","id":2,"method":"thread/read","params":{"threadId":"th-native"}})
            );
            result(
                ws,
                2,
                json!({"thread":{"id":thread_id,"status":{"type":status}}}),
            );
            run(ws);
        })
    }
    fn start(ws: &mut Ws) {
        assert_eq!(
            recv(ws),
            json!({"jsonrpc":"2.0","id":3,"method":"turn/start","params":{"threadId":"th-native","input":[{"type":"text","text":"hello"}],"model":"gpt-6-astra","effort":"medium","serviceTier":"fast"}})
        );
    }
    fn close_only(ws: &mut Ws) {
        assert!(matches!(
            ws.read(),
            Ok(Message::Close(_))
                | Err(tungstenite::Error::ConnectionClosed)
                | Err(tungstenite::Error::AlreadyClosed)
        ));
    }
    #[test]
    fn explicit_thread_start_exact_readback_no_turn() {
        let a = account();
        let (mut rpc, server) = initialized_fixture(|ws| {
            assert_eq!(
                recv(ws),
                json!({"jsonrpc":"2.0","id":2,"method":"thread/start","params":{"model":"gpt-6-astra","serviceTier":"fast"}})
            );
            result(ws, 2, json!({"thread":{"id":"new-thread"}}));
            assert_eq!(
                recv(ws),
                json!({"jsonrpc":"2.0","id":3,"method":"thread/read","params":{"threadId":"new-thread"}})
            );
            result(
                ws,
                3,
                json!({"thread":{"id":"new-thread","status":{"type":"idle"}}}),
            );
            close_only(ws);
        });
        let observed = rpc
            .thread_start(&a, "gpt-6-astra", &AtomicBool::new(false))
            .unwrap();
        assert_eq!(observed.target.account(), a.id);
        assert_eq!(observed.target.thread(), "new-thread");
        assert_eq!(observed.status, "idle");
        drop(rpc);
        server.join().unwrap();
    }
    #[test]
    fn thread_start_missing_id_or_changed_readback_fails_without_retry() {
        for missing in [true, false] {
            let a = account();
            let (mut rpc, server) = initialized_fixture(move |ws| {
                assert_eq!(
                    recv(ws),
                    json!({"jsonrpc":"2.0","id":2,"method":"thread/start","params":{"model":"gpt-6-astra","serviceTier":"fast"}})
                );
                if missing {
                    result(ws, 2, json!({"thread":{}}));
                } else {
                    result(ws, 2, json!({"thread":{"id":"new-thread"}}));
                    assert_eq!(
                        recv(ws),
                        json!({"jsonrpc":"2.0","id":3,"method":"thread/read","params":{"threadId":"new-thread"}})
                    );
                    result(
                        ws,
                        3,
                        json!({"thread":{"id":"other-thread","status":{"type":"idle"}}}),
                    );
                }
                close_only(ws);
            });
            let e = rpc.thread_start(&a, "gpt-6-astra", &AtomicBool::new(false));
            if missing {
                assert!(matches!(e, Err(Error::Protocol)));
            } else {
                assert!(matches!(e, Err(Error::Conflict)));
            }
            drop(rpc);
            server.join().unwrap();
        }
    }
    fn resume(ws: &mut Ws, id: &str) {
        assert_eq!(
            recv(ws),
            json!({"jsonrpc":"2.0","id":2,"method":"thread/resume","params":{"threadId":"th-native","model":"gpt-6-astra","serviceTier":"fast"}})
        );
        result(ws, 2, json!({"thread":{"id":id}}));
    }
    fn resumed_read(ws: &mut Ws) {
        assert_eq!(
            recv(ws),
            json!({"jsonrpc":"2.0","id":3,"method":"thread/read","params":{"threadId":"th-native"}})
        );
        result(
            ws,
            3,
            json!({"thread":{"id":"th-native","status":{"type":"idle"}}}),
        );
    }
    #[test]
    fn exact_resume_and_read_no_fallback() {
        let draft = draft();
        for returned in ["th-native", "foreign"] {
            let (mut rpc, server) = initialized_fixture(move |ws| {
                resume(ws, returned);
                if returned == "th-native" {
                    resumed_read(ws);
                }
                close_only(ws);
            });
            let r = rpc.thread_resume(draft.target(), "gpt-6-astra", &AtomicBool::new(false));
            if returned == "th-native" {
                assert_eq!(r.unwrap().target, draft.target);
            } else {
                assert!(matches!(r, Err(Error::Conflict)));
            }
            drop(rpc);
            server.join().unwrap();
        }
    }
    #[test]
    fn exact_resumed_turn_and_interrupt_after_accepted_id() {
        let (mut rpc, server) = initialized_fixture(|ws| {
            resume(ws, "th-native");
            resumed_read(ws);
            assert_eq!(
                recv(ws),
                json!({"jsonrpc":"2.0","id":4,"method":"turn/start","params":{"threadId":"th-native","input":[{"type":"text","text":"hello"}],"model":"gpt-6-astra","effort":"medium","serviceTier":"fast"}})
            );
            result(ws, 4, json!({"turn":{"id":"u"}}));
            assert_eq!(
                recv(ws),
                json!({"jsonrpc":"2.0","id":5,"method":"turn/interrupt","params":{"threadId":"th-native","turnId":"u"}})
            );
            // Foreign transition is ignored; ack is intermediate only.
            note(
                ws,
                "turn/completed",
                json!({"threadId":"foreign","turn":{"id":"u","status":"interrupted"}}),
            );
            result(ws, 5, json!({}));
            note(
                ws,
                "turn/completed",
                json!({"threadId":"th-native","turn":{"id":"other","status":"interrupted"}}),
            );
            note(
                ws,
                "turn/completed",
                json!({"threadId":"th-native","turn":{"id":"u","status":"interrupted"}}),
            );
            close_only(ws);
        });
        let cancel = AtomicBool::new(false);
        let mut events = Vec::new();
        let r = rpc.turn_resumed(&draft(), &cancel, |e| {
            if matches!(e, NativeTurnEvent::Accepted { .. }) {
                cancel.store(true, Ordering::Release);
            }
            events.push(e);
        });
        assert!(matches!(r, Err(Error::Cancelled)));
        assert_eq!(
            events,
            vec![
                NativeTurnEvent::Accepted {
                    turn_id: "u".into()
                },
                NativeTurnEvent::InterruptStatus {
                    turn_id: "u".into(),
                    status: NativeInterruptStatus::RequestSent
                },
                NativeTurnEvent::InterruptStatus {
                    turn_id: "u".into(),
                    status: NativeInterruptStatus::Acknowledged
                },
                NativeTurnEvent::InterruptStatus {
                    turn_id: "u".into(),
                    status: NativeInterruptStatus::ConfirmedInterrupted
                },
            ]
        );
        drop(rpc);
        server.join().unwrap();
    }
    #[test]
    fn interrupt_ack_wrong_id_and_completion_race() {
        for wrong in [true, false] {
            let (mut rpc, server) = fixture("th-native", "idle", move |ws| {
                start(ws);
                result(ws, 3, json!({"turn":{"id":"u"}}));
                assert_eq!(
                    recv(ws),
                    json!({"jsonrpc":"2.0","id":4,"method":"turn/interrupt","params":{"threadId":"th-native","turnId":"u"}})
                );
                if wrong {
                    result(ws, 4, json!({"turnId":"wrong"}));
                } else {
                    note(
                        ws,
                        "turn/completed",
                        json!({"threadId":"th-native","turn":{"id":"u","status":"completed"}}),
                    );
                }
                close_only(ws);
            });
            let cancel = AtomicBool::new(false);
            let mut events = Vec::new();
            let r = rpc.turn(&draft(), &cancel, |e| {
                if matches!(e, NativeTurnEvent::Accepted { .. }) {
                    cancel.store(true, Ordering::Release);
                }
                events.push(e);
            });
            if wrong {
                assert!(matches!(r, Err(Error::Conflict)));
                assert_eq!(events.len(), 2);
            } else {
                assert!(matches!(r, Err(Error::Cancelled)));
                assert_eq!(
                    events.last(),
                    Some(&NativeTurnEvent::InterruptStatus {
                        turn_id: "u".into(),
                        status: NativeInterruptStatus::RemoteCompleted
                    })
                );
            }
            assert!(!events.iter().any(|e| matches!(
                e,
                NativeTurnEvent::InterruptStatus {
                    status: NativeInterruptStatus::ConfirmedInterrupted,
                    ..
                }
            )));
            drop(rpc);
            server.join().unwrap();
        }
    }
    #[test]
    fn interrupt_ack_without_terminal_is_not_confirmed() {
        let (mut rpc, server) = fixture("th-native", "idle", |ws| {
            start(ws);
            result(ws, 3, json!({"turn":{"id":"u"}}));
            assert_eq!(
                recv(ws),
                json!({"jsonrpc":"2.0","id":4,"method":"turn/interrupt","params":{"threadId":"th-native","turnId":"u"}})
            );
            result(ws, 4, json!({}));
            // Closing before an exact terminal event leaves remote status ambiguous.
            ws.close(None).unwrap();
        });
        let cancel = AtomicBool::new(false);
        let mut events = Vec::new();
        let r = rpc.turn(&draft(), &cancel, |e| {
            if matches!(e, NativeTurnEvent::Accepted { .. }) {
                cancel.store(true, Ordering::Release);
            }
            events.push(e);
        });
        assert!(matches!(r, Err(Error::Transport)));
        assert_eq!(
            events.last(),
            Some(&NativeTurnEvent::InterruptStatus {
                turn_id: "u".into(),
                status: NativeInterruptStatus::Acknowledged
            })
        );
        drop(rpc);
        server.join().unwrap();
    }
    #[test]
    fn cancel_before_acceptance_never_sends_interrupt() {
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let server_cancel = cancel.clone();
        let (mut rpc, server) = fixture("th-native", "idle", move |ws| {
            start(ws);
            server_cancel.store(true, Ordering::Release);
            // Wake the client without providing an accepted remote ID.
            note(
                ws,
                "turn/started",
                json!({"threadId":"th-native","turn":{"id":"not-acknowledged"}}),
            );
            close_only(ws);
        });
        let r = rpc.turn(&draft(), &cancel, |_| {
            panic!("no accepted ID or interrupt event")
        });
        assert!(matches!(r, Err(Error::Cancelled)));
        drop(rpc);
        server.join().unwrap();
    }
    #[test]
    fn real_loopback_native_turn_exact_scope_and_tools() {
        let (mut rpc, server) = fixture("th-native", "idle", |ws| {
            start(ws);
            // Early notifications must wait for matching RPC acceptance.
            note(
                ws,
                "turn/started",
                json!({"threadId":"th-native","turn":{"id":"other"}}),
            );
            note(
                ws,
                "turn/started",
                json!({"threadId":"th-native","turn":{"id":"u"}}),
            );
            note(
                ws,
                "item/started",
                json!({"threadId":"th-native","turnId":"u","item":{"id":"m1","type":"agentMessage"}}),
            );
            note(
                ws,
                "item/agentMessage/delta",
                json!({"threadId":"th-native","turnId":"u","itemId":"m1","delta":"one "}),
            );
            note(
                ws,
                "turn/completed",
                json!({"threadId":"foreign","turn":{"id":"u","status":"completed"}}),
            );
            result(ws, 3, json!({"turn":{"id":"u"}}));
            note(
                ws,
                "item/agentMessage/delta",
                json!({"threadId":"th-native","turnId":"other","itemId":"m1","delta":"bad"}),
            );
            note(
                ws,
                "item/started",
                json!({"threadId":"th-native","turnId":"u","item":{"id":"r","type":"reasoning","text":"hidden"}}),
            );
            note(
                ws,
                "item/started",
                json!({"threadId":"th-native","turnId":"u","item":{"id":"command","type":"commandExecution","command":"do-not-run"}}),
            );
            note(
                ws,
                "item/completed",
                json!({"threadId":"th-native","turnId":"u","item":{"id":"command","type":"commandExecution"}}),
            );
            note(
                ws,
                "item/completed",
                json!({"threadId":"th-native","turnId":"u","item":{"id":"m1","type":"agentMessage","text":"one final"}}),
            );
            note(
                ws,
                "item/started",
                json!({"threadId":"th-native","turnId":"u","item":{"id":"m2","type":"agentMessage"}}),
            );
            note(
                ws,
                "item/agentMessage/delta",
                json!({"threadId":"th-native","turnId":"u","itemId":"m2","delta":"two"}),
            );
            note(
                ws,
                "turn/completed",
                json!({"threadId":"th-native","turn":{"id":"other","status":"completed"}}),
            );
            note(
                ws,
                "turn/completed",
                json!({"threadId":"th-native","turn":{"id":"u","status":"completed"}}),
            );
            close_only(ws);
        });
        let mut events = Vec::new();
        let out = rpc
            .turn(&draft(), &AtomicBool::new(false), |e| events.push(e))
            .unwrap();
        assert_eq!(out.turn_id, "u");
        assert_eq!(
            out.messages
                .iter()
                .map(|m| m.text.as_str())
                .collect::<Vec<_>>(),
            vec!["one final", "two"]
        );
        assert_eq!(
            out.tools,
            vec![NativeToolObservation {
                item_id: "command".into(),
                name: "commandExecution".into(),
                completed: true
            }]
        );
        assert_eq!(
            events.first(),
            Some(&NativeTurnEvent::Accepted {
                turn_id: "u".into()
            })
        );
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(e, NativeTurnEvent::Accepted { .. }))
                .count(),
            1
        );
        drop(rpc);
        server.join().unwrap();
    }
    #[test]
    fn exact_thread_read_and_busy_refusal() {
        let (mut rpc, server) = fixture("th-native", "ready", close_only);
        let draft = draft();
        let observed = rpc
            .thread_read(draft.target(), &AtomicBool::new(false))
            .unwrap();
        assert_eq!(observed.status, "ready");
        drop(rpc);
        server.join().unwrap();
        for (id, status) in [("different", "idle"), ("th-native", "active")] {
            let (mut rpc, server) = fixture(id, status, close_only);
            assert!(matches!(
                rpc.turn(&draft, &AtomicBool::new(false), |_| panic!(
                    "unexpected event"
                )),
                Err(Error::Conflict)
            ));
            drop(rpc);
            server.join().unwrap();
        }
    }
    #[test]
    fn exact_terminal_failure_and_approval_refusal() {
        for error in [true, false] {
            let (mut rpc, server) = fixture("th-native", "idle", move |ws| {
                start(ws);
                result(ws, 3, json!({"turn":{"id":"u"}}));
                if error {
                    note(
                        ws,
                        "error",
                        json!({"threadId":"th-native","turnId":"u","willRetry":true,"error":{"message":"retrying"}}),
                    );
                    note(
                        ws,
                        "turn/completed",
                        json!({"threadId":"th-native","turn":{"id":"u","status":"failed","error":{"codexErrorInfo":"usage_limit_exceeded"}}}),
                    );
                } else {
                    push(
                        ws,
                        json!({"jsonrpc":"2.0","id":421,"method":"item/requestApproval","params":{}}),
                    );
                }
                close_only(ws);
            });
            let mut events = Vec::new();
            let r = rpc.turn(&draft(), &AtomicBool::new(false), |e| events.push(e));
            if error {
                assert!(matches!(r, Err(Error::Http(429))));
            } else {
                assert!(matches!(r, Err(Error::Unsupported)));
            }
            assert_eq!(
                events,
                vec![NativeTurnEvent::Accepted {
                    turn_id: "u".into()
                }]
            );
            drop(rpc);
            server.join().unwrap();
        }
    }
    #[test]
    fn missing_acceptance_no_retry_no_fake_event() {
        let (mut rpc, server) = fixture("th-native", "idle", |ws| {
            start(ws);
            note(
                ws,
                "turn/started",
                json!({"threadId":"th-native","turn":{"id":"u"}}),
            );
            result(ws, 3, json!({"turn":{}}));
            close_only(ws);
        });
        assert!(matches!(
            rpc.turn(&draft(), &AtomicBool::new(false), |_| panic!(
                "unexpected event"
            )),
            Err(Error::Protocol)
        ));
        drop(rpc);
        server.join().unwrap();
    }
    #[test]
    fn invalid_target_options_and_scope() {
        let mut a = account();
        a.remote_room = Some("room".into());
        assert!(NativeThreadTarget::new(&a, "room").is_err());
        let target = NativeThreadTarget::new(&a, "th-native").unwrap();
        assert!(matches!(target.verify(&account()), Err(Error::Conflict)));
        assert!(NativeTurnDraft::new(target.clone(), "", "medium", "hello").is_err());
        assert!(NativeTurnDraft::new(target.clone(), "gpt-6-astra", "medium", " ").is_err());
        assert!(
            NativeTurnDraft::new(target, "gpt-6-astra", "medium", &"x".repeat(MAX_TEXT + 1))
                .is_err()
        );
        a.dot_account_id = Some("workspace".into());
        assert!(matches!(
            NativeThreadTarget::new(&a, "th-native"),
            Err(Error::Unsupported)
        ));
    }
    #[test]
    fn state_rejects_oversize_and_wrong_terminal_id() {
        let mut s = TurnState::new(draft().target, "u".into());
        assert!(!s.observe(json!({"method":"turn/completed","params":{"threadId":"th-native","turn":{"id":"foreign","status":"completed"}}}), &mut |_|{}).unwrap());
        assert!(!s.observe(json!({"method":"turn/completed","params":{"turn":{"id":"u","status":"completed"}}}), &mut |_|{}).unwrap());
        assert!(matches!(s.observe(json!({"method":"item/agentMessage/delta","params":{"threadId":"th-native","turnId":"u","itemId":"m","delta":"x".repeat(MAX_TEXT+1)}}), &mut |_|{}), Err(Error::Limit)));
    }
    include!("dot_native_journal_e2e.rs");
}
