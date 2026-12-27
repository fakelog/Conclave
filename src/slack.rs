//! Slack Socket Mode with explicit app/bot credentials (BotArk slack routing MIT).
//! Incoming human messages are reviewed locally, not automatically dispatched
//! to agents. Ack only after durable inbox commit or deliberate ignore.
use crate::{
    Error, Id, MAX_TEXT, Result, Snapshot,
    websocket::{Endpoint, Incoming, Socket},
};
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeSet, io::Read, time::Duration};
use uuid::Uuid;
use zeroize::Zeroizing;
const MAX_BINDINGS: usize = 128;
const MAX_INBOX: usize = 200;
const MAX_RECEIPTS: usize = 1500;
const RECEIPT_TTL: u64 = 24 * 60 * 60 * 1000;
fn identifier(raw: &str, prefix: &[u8]) -> bool {
    raw.len() > 1
        && raw.len() <= 128
        && prefix.contains(&raw.as_bytes()[0])
        && raw
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}
fn timestamp(s: &str) -> bool {
    s.len() <= 32
        && s.split_once('.').is_some_and(|(a, b)| {
            !a.is_empty()
                && !b.is_empty()
                && a.bytes().all(|x| x.is_ascii_digit())
                && b.bytes().all(|x| x.is_ascii_digit())
        })
}
fn bounded_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 240 && !s.chars().any(char::is_control)
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Identity {
    pub team: String,
    pub bot_user: String,
}
impl Identity {
    pub fn validate(&self) -> Result<()> {
        if identifier(&self.team, b"T") && identifier(&self.bot_user, b"UW") {
            Ok(())
        } else {
            Err(Error::Invalid("Slack identity"))
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub id: Id,
    pub room: Id,
    pub channel: String,
    pub thread: Option<String>,
}
impl Binding {
    fn validate(&self) -> Result<()> {
        if !identifier(&self.channel, b"CG") || self.thread.as_ref().is_some_and(|s| !timestamp(s))
        {
            Err(Error::Invalid("Slack channel or thread"))
        } else {
            Ok(())
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inbox {
    pub id: String,
    pub room: Id,
    pub binding: Id,
    pub channel: String,
    pub thread: String,
    pub user: String,
    pub text: String,
    pub received_ms: u64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    id: String,
    received_ms: u64,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    pub identity: Option<Identity>,
    pub bindings: Vec<Binding>,
    pub inbox: Vec<Inbox>,
    receipts: Vec<Receipt>,
}
impl State {
    pub fn is_empty(&self) -> bool {
        self.identity.is_none()
            && self.bindings.is_empty()
            && self.inbox.is_empty()
            && self.receipts.is_empty()
    }
    pub fn validate(&self, rooms: &BTreeSet<Id>) -> Result<()> {
        if self.bindings.len() > MAX_BINDINGS
            || self.inbox.len() > MAX_INBOX
            || self.receipts.len() > MAX_RECEIPTS
        {
            return Err(Error::Limit);
        }
        if let Some(id) = &self.identity {
            id.validate()?;
        } else if !self.is_empty() {
            return Err(Error::Conflict);
        }
        let mut ids = BTreeSet::new();
        let mut room_ids = BTreeSet::new();
        for b in &self.bindings {
            b.validate()?;
            if !ids.insert(b.id) || !room_ids.insert(b.room) || !rooms.contains(&b.room) {
                return Err(Error::Conflict);
            }
            if self.bindings.iter().any(|other| {
                other.id != b.id
                    && other.channel == b.channel
                    && (other.thread.is_none() || b.thread.is_none() || other.thread == b.thread)
            }) {
                return Err(Error::Conflict);
            }
        }
        let mut inbox = BTreeSet::new();
        for m in &self.inbox {
            if !bounded_id(&m.id)
                || !inbox.insert(&m.id)
                || !rooms.contains(&m.room)
                || !identifier(&m.channel, b"CG")
                || !identifier(&m.user, b"UW")
                || !timestamp(&m.thread)
                || m.text.trim().is_empty()
                || m.text.len() > MAX_TEXT
            {
                return Err(Error::Conflict);
            }
        }
        let mut receipt = BTreeSet::new();
        for r in &self.receipts {
            if !bounded_id(&r.id) || !receipt.insert(&r.id) {
                return Err(Error::Conflict);
            }
        }
        Ok(())
    }
    pub fn attach_identity(&mut self, identity: Identity) -> Result<()> {
        identity.validate()?;
        if self.identity.as_ref().is_some_and(|old| old != &identity) {
            return Err(Error::Conflict);
        }
        self.identity = Some(identity);
        Ok(())
    }
    pub fn bind(&mut self, room: Id, channel: &str, thread: Option<&str>) -> Result<Id> {
        if self.identity.is_none() {
            return Err(Error::MissingCredential);
        }
        let b = Binding {
            id: Uuid::new_v4(),
            room,
            channel: channel.into(),
            thread: thread.map(str::to_owned),
        };
        b.validate()?;
        if self.bindings.iter().any(|other| {
            other.room != room
                && other.channel == b.channel
                && (other.thread.is_none() || b.thread.is_none() || other.thread == b.thread)
        }) {
            return Err(Error::Conflict);
        }
        if self.bindings.len() >= MAX_BINDINGS
            && !self.bindings.iter().any(|other| other.room == room)
        {
            return Err(Error::Limit);
        }
        let id = b.id;
        self.bindings.retain(|other| other.room != room);
        self.bindings.push(b);
        Ok(id)
    }
    pub fn unbind(&mut self, room: Id) {
        self.bindings.retain(|b| b.room != room);
    }
    pub fn dismiss(&mut self, id: &str) -> Result<()> {
        let before = self.inbox.len();
        self.inbox.retain(|m| m.id != id);
        if self.inbox.len() == before {
            Err(Error::NotFound)
        } else {
            Ok(())
        }
    }
    /// Caller must persist the enclosing snapshot before acknowledging Stored.
    pub fn accept(&mut self, identity: &Identity, message: &Event, now: u64) -> Result<Route> {
        if self.identity.as_ref() != Some(identity) {
            return Err(Error::Conflict);
        }
        if message.team != identity.team
            || !matches!(message.kind.as_str(), "message" | "app_mention")
            || message.bot
            || message.user == identity.bot_user
        {
            return Ok(Route::Ignore);
        }
        if !identifier(&message.channel, b"CG")
            || !identifier(&message.user, b"UW")
            || !timestamp(&message.ts)
            || !timestamp(&message.thread)
        {
            return Ok(Route::Ignore);
        }
        let Some(binding) = self.bindings.iter().find(|b| {
            b.channel == message.channel && b.thread.as_ref().is_none_or(|s| s == &message.thread)
        }) else {
            return Ok(Route::Ignore);
        };
        let key = format!("slack:{}:{}", message.channel, message.ts);
        if self.inbox.iter().any(|m| m.id == key)
            || self
                .receipts
                .iter()
                .any(|r| r.id == key && now.saturating_sub(r.received_ms) <= RECEIPT_TTL)
        {
            return Ok(Route::Duplicate);
        }
        let text = message
            .text
            .replace(&format!("<@{}>", identity.bot_user), "")
            .trim()
            .to_owned();
        if text.is_empty() {
            return Ok(Route::Ignore);
        }
        if text.len() > MAX_TEXT || self.inbox.len() >= MAX_INBOX {
            return Err(Error::Limit);
        }
        self.receipts
            .retain(|r| now.saturating_sub(r.received_ms) <= RECEIPT_TTL);
        if self.receipts.len() >= MAX_RECEIPTS {
            self.receipts.remove(0);
        }
        self.receipts.push(Receipt {
            id: key.clone(),
            received_ms: now,
        });
        self.inbox.push(Inbox {
            id: key,
            room: binding.room,
            binding: binding.id,
            channel: message.channel.clone(),
            thread: message.thread.clone(),
            user: message.user.clone(),
            text,
            received_ms: now,
        });
        Ok(Route::Stored)
    }
    pub fn current(&self, id: &str) -> Result<&Inbox> {
        let item = self
            .inbox
            .iter()
            .find(|m| m.id == id)
            .ok_or(Error::NotFound)?;
        if !self.bindings.iter().any(|b| {
            b.id == item.binding
                && b.room == item.room
                && b.channel == item.channel
                && b.thread.as_ref().is_none_or(|t| t == &item.thread)
        }) {
            return Err(Error::Conflict);
        }
        Ok(item)
    }
}
impl Snapshot {
    pub fn slack_bind(&mut self, room: Id, channel: &str, thread: Option<&str>) -> Result<Id> {
        if !self.rooms.iter().any(|r| r.id == room) {
            return Err(Error::NotFound);
        }
        self.slack.bind(room, channel, thread)
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Ignore,
    Duplicate,
    Stored,
}
#[derive(Debug, Clone)]
pub struct Event {
    pub team: String,
    pub kind: String,
    pub user: String,
    pub channel: String,
    pub ts: String,
    pub thread: String,
    pub text: String,
    pub bot: bool,
}
pub enum Envelope {
    Hello,
    Disconnect,
    Ignored { ack: String },
    Delivery { ack: String, event: Event },
}
pub fn parse_envelope(text: &str) -> Result<Envelope> {
    if text.len() > 2 * 1024 * 1024 {
        return Err(Error::Limit);
    }
    let value: Value = serde_json::from_str(text).map_err(|_| Error::Protocol)?;
    let kind = value
        .get("type")
        .and_then(Value::as_str)
        .ok_or(Error::Protocol)?;
    match kind {
        "hello" => return Ok(Envelope::Hello),
        "disconnect" => return Ok(Envelope::Disconnect),
        _ => {}
    }
    let ack = value
        .get("envelope_id")
        .and_then(Value::as_str)
        .filter(|s| bounded_id(s))
        .ok_or(Error::Protocol)?
        .to_owned();
    if kind != "events_api" {
        return Ok(Envelope::Ignored { ack });
    }
    let p = value.get("payload").ok_or(Error::Protocol)?;
    let e = p.get("event").ok_or(Error::Protocol)?;
    let field = |name: &str| e.get(name).and_then(Value::as_str).unwrap_or("").to_owned();
    let ts = field("ts");
    let thread = e
        .get("thread_ts")
        .and_then(Value::as_str)
        .unwrap_or(&ts)
        .to_owned();
    let event = Event {
        team: p
            .get("team_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .into(),
        kind: field("type"),
        user: field("user"),
        channel: field("channel"),
        ts,
        thread,
        text: field("text"),
        bot: e.get("subtype").is_some()
            || e.get("bot_id").is_some()
            || e.get("hidden").and_then(Value::as_bool) == Some(true),
    };
    Ok(Envelope::Delivery { ack, event })
}
pub fn acknowledgement(id: &str) -> Result<String> {
    if !bounded_id(id) {
        return Err(Error::Protocol);
    }
    Ok(json!({"envelope_id":id}).to_string())
}
pub struct Tokens {
    app: Zeroizing<String>,
    bot: Zeroizing<String>,
}
impl Tokens {
    pub fn new(app: String, bot: String) -> Result<Self> {
        let app = Zeroizing::new(app);
        let bot = Zeroizing::new(bot);
        let valid = |s: &str, p: &str| {
            s.starts_with(p)
                && s.len() > p.len()
                && s.len() <= 8192
                && s.bytes().all(|b| (0x21..=0x7e).contains(&b))
        };
        if !valid(&app, "xapp-") || !valid(&bot, "xoxb-") {
            return Err(Error::Invalid("Slack App and Bot tokens"));
        }
        Ok(Self { app, bot })
    }
}
pub struct Session {
    socket: Socket,
    client: Client,
    bot: Zeroizing<String>,
    pub identity: Identity,
}
fn api(client: &Client, token: &str, method: &'static str, body: Option<Value>) -> Result<Value> {
    let url = format!("https://slack.com/api/{method}");
    let mut req = client
        .post(url)
        .bearer_auth(token)
        .header("Accept", "application/json");
    if let Some(body) = body {
        req = req.json(&body);
    } else {
        req = req
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body("");
    }
    let response = req.send().map_err(|_| Error::Transport)?;
    if !response.status().is_success() {
        return Err(Error::Http(response.status().as_u16()));
    }
    let mut bytes = vec![];
    response
        .take(2 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::Transport)?;
    if bytes.len() > 2 * 1024 * 1024 {
        return Err(Error::Limit);
    }
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| Error::Protocol)?;
    if value.get("ok").and_then(Value::as_bool) != Some(true) {
        return Err(Error::Protocol);
    }
    Ok(value)
}
impl Session {
    pub fn connect(tokens: Tokens) -> Result<Self> {
        let client = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(15))
            .build()
            .map_err(|_| Error::Local)?;
        let auth = api(&client, &tokens.bot, "auth.test", None)?;
        let identity = Identity {
            team: auth
                .get("team_id")
                .and_then(Value::as_str)
                .ok_or(Error::Protocol)?
                .into(),
            bot_user: auth
                .get("user_id")
                .and_then(Value::as_str)
                .ok_or(Error::Protocol)?
                .into(),
        };
        identity.validate()?;
        let opened = api(&client, &tokens.app, "apps.connections.open", None)?;
        let endpoint = Endpoint::slack_socket(
            opened
                .get("url")
                .and_then(Value::as_str)
                .ok_or(Error::Protocol)?,
        )?;
        let socket = Socket::connect(endpoint, None)?;
        Ok(Self {
            socket,
            client,
            bot: tokens.bot,
            identity,
        })
    }
    pub fn receive(&mut self) -> Result<Option<Envelope>> {
        match self.socket.read()? {
            Incoming::Text(text) => parse_envelope(&text).map(Some),
            Incoming::Idle => Ok(None),
            Incoming::Closed => Ok(Some(Envelope::Disconnect)),
            Incoming::Binary(_) => Err(Error::Protocol),
        }
    }
    pub fn ack(&mut self, id: &str) -> Result<()> {
        self.socket.send_text(acknowledgement(id)?)
    }
    pub fn close(&mut self) {
        self.socket.close();
    }
    /// A user-reviewed outbound message, tied to a still-current inbound
    /// binding and exact Slack thread; no automatic room forwarding.
    pub fn post_reviewed(&self, state: &State, inbox_id: &str, text: &str) -> Result<()> {
        if state.identity.as_ref() != Some(&self.identity) {
            return Err(Error::Conflict);
        }
        let item = state.current(inbox_id)?;
        if text.trim().is_empty() || text.chars().count() > 12000 {
            return Err(Error::Invalid("Slack reviewed reply"));
        }
        api(
            &self.client,
            &self.bot,
            "chat.postMessage",
            Some(
                json!({"channel":item.channel,"thread_ts":item.thread,"text":text,"unfurl_links":false,"unfurl_media":false,"mrkdwn":false}),
            ),
        )?;
        Ok(())
    }
}
/// One explicitly initiated, session-only socket worker. The UI receives a
/// decision channel for each delivery; the worker will not ACK if it cannot
/// confirm durable storage before the deadline. No reconnect or retry.
pub struct Worker {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    events: std::sync::mpsc::Receiver<WorkerEvent>,
    commands: std::sync::mpsc::SyncSender<WorkerCommand>,
}
pub enum WorkerEvent {
    Connected {
        identity: Identity,
        decision: std::sync::mpsc::SyncSender<bool>,
    },
    Delivery {
        identity: Identity,
        event: Event,
        decision: std::sync::mpsc::SyncSender<bool>,
    },
    Posted(Result<()>),
    Finished(Result<()>),
}
enum WorkerCommand {
    Post {
        state: Box<State>,
        inbox_id: String,
        text: String,
    },
}
impl Worker {
    pub fn start(tokens: Tokens) -> Self {
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
            mpsc,
        };
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let (tx, events) = mpsc::sync_channel(8);
        let (commands, rx) = mpsc::sync_channel(4);
        std::thread::spawn(move || {
            let result = (|| -> Result<()> {
                let mut session = Session::connect(tokens)?;
                if flag.load(Ordering::Acquire) {
                    session.close();
                    return Ok(());
                }
                let (decision, answer) = mpsc::sync_channel(1);
                tx.try_send(WorkerEvent::Connected {
                    identity: session.identity.clone(),
                    decision,
                })
                .map_err(|_| Error::Conflict)?;
                if answer.recv_timeout(Duration::from_secs(4)).ok() != Some(true) {
                    session.close();
                    return Err(Error::Conflict);
                }
                while !flag.load(Ordering::Acquire) {
                    while let Ok(command) = rx.try_recv() {
                        if flag.load(Ordering::Acquire) {
                            break;
                        }
                        match command {
                            WorkerCommand::Post {
                                state,
                                inbox_id,
                                text,
                            } => {
                                let result = session.post_reviewed(&state, &inbox_id, &text);
                                tx.try_send(WorkerEvent::Posted(result))
                                    .map_err(|_| Error::Conflict)?;
                            }
                        }
                    }
                    if flag.load(Ordering::Acquire) {
                        break;
                    }
                    match session.receive()? {
                        None | Some(Envelope::Hello) => {}
                        Some(Envelope::Disconnect) => break,
                        Some(Envelope::Ignored { ack }) => session.ack(&ack)?,
                        Some(Envelope::Delivery { ack, event }) => {
                            let (decision, answer) = mpsc::sync_channel(1);
                            tx.try_send(WorkerEvent::Delivery {
                                identity: session.identity.clone(),
                                event,
                                decision,
                            })
                            .map_err(|_| Error::Conflict)?;
                            if answer.recv_timeout(Duration::from_secs(2)).ok() != Some(true) {
                                session.close();
                                return Err(Error::Conflict);
                            }
                            // Deliberate ignore, duplicate or durable commit.
                            session.ack(&ack)?;
                        }
                    }
                }
                session.close();
                Ok(())
            })();
            let _ = tx.try_send(WorkerEvent::Finished(result));
        });
        Self {
            stop,
            events,
            commands,
        }
    }
    pub fn poll(&self) -> Result<Option<WorkerEvent>> {
        match self.events.try_recv() {
            Ok(e) => Ok(Some(e)),
            Err(std::sync::mpsc::TryRecvError::Empty) => Ok(None),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Err(Error::Transport),
        }
    }
    pub fn post(&self, state: State, id: &str, text: String) -> Result<()> {
        if self.stop.load(std::sync::atomic::Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        state.current(id)?;
        if text.trim().is_empty() || text.chars().count() > 12000 {
            return Err(Error::Invalid("Slack reply"));
        }
        self.commands
            .try_send(WorkerCommand::Post {
                state: Box::new(state),
                inbox_id: id.into(),
                text,
            })
            .map_err(|_| Error::Conflict)
    }
    pub fn stopping(&self) -> bool {
        self.stop.load(std::sync::atomic::Ordering::Acquire)
    }
    pub fn stop(&self) {
        self.stop.store(true, std::sync::atomic::Ordering::Release);
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn identity() -> Identity {
        Identity {
            team: "T123".into(),
            bot_user: "U999".into(),
        }
    }
    fn event() -> Event {
        let Envelope::Delivery{event,..}=parse_envelope(r#"{"type":"events_api","envelope_id":"fixture","payload":{"team_id":"T123","event":{"type":"app_mention","user":"U1","channel":"C1","ts":"100.20","thread_ts":"99.1","text":"<@U999> hello"}}}"#).unwrap()else{panic!()};
        event
    }
    #[test]
    fn exact_binding_identity_and_durable_dedup() {
        let mut state = State::default();
        state.attach_identity(identity()).unwrap();
        let room = Id::new_v4();
        state.bind(room, "C1", Some("99.1")).unwrap();
        assert!(state.bind(Id::new_v4(), "C1", None).is_err());
        let event = event();
        assert_eq!(
            state.accept(&identity(), &event, 100).unwrap(),
            Route::Stored
        );
        let item = state.inbox[0].clone();
        assert_eq!(item.text, "hello");
        assert_eq!(item.thread, "99.1");
        let mut recovered: State =
            serde_json::from_value(serde_json::to_value(state).unwrap()).unwrap();
        recovered.dismiss(&item.id).unwrap();
        assert_eq!(
            recovered.accept(&identity(), &event, 101).unwrap(),
            Route::Duplicate
        );
        assert!(
            recovered
                .attach_identity(Identity {
                    team: "T2".into(),
                    bot_user: "U2".into()
                })
                .is_err()
        );
        let mut changed = event.clone();
        changed.ts = "101.20".into();
        changed.thread = "other".into();
        assert_eq!(
            recovered.accept(&identity(), &changed, 102).unwrap(),
            Route::Ignore
        );
    }
    #[test]
    fn ack_exact_and_untrusted_events_are_not_dispatched() {
        assert_eq!(
            acknowledgement("test").unwrap(),
            r#"{"envelope_id":"test"}"#
        );
        assert!(acknowledgement("").is_err());
        assert!(matches!(
            parse_envelope(r#"{"type":"hello"}"#).unwrap(),
            Envelope::Hello
        ));
        let mut state = State::default();
        state.attach_identity(identity()).unwrap();
        state.bind(Id::new_v4(), "C1", None).unwrap();
        let mut event = event();
        event.bot = true;
        assert_eq!(state.accept(&identity(), &event, 1).unwrap(), Route::Ignore);
        assert!(state.inbox.is_empty());
    }
    #[test]
    fn persisted_ingest_is_exactly_once_and_lock_failure_never_mutates() {
        use crate::{Account, Provider, Room, RoomMode, Store};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let a = Account::new(
            "fixture",
            Provider::Hermes,
            Provider::Hermes.default_url(),
            "hermes",
        )
        .unwrap();
        let aid = a.id;
        let mut state = Snapshot::default();
        state.add_account(a).unwrap();
        let room = Room::new("fixture room", vec![aid], RoomMode::Manual).unwrap();
        let rid = room.id;
        state.rooms.push(room);
        state.slack.attach_identity(identity()).unwrap();
        state.slack_bind(rid, "C1", Some("99.1")).unwrap();
        let event = event();
        assert!(
            Store::new(path.clone())
                .ingest_slack(&mut state, &identity(), &event, 1)
                .is_err()
        );
        assert!(state.slack.inbox.is_empty());
        let store = Store::new(path.clone()).lock().unwrap();
        store.save(&state).unwrap();
        assert_eq!(
            store
                .ingest_slack(&mut state, &identity(), &event, 2)
                .unwrap(),
            Route::Stored
        );
        let msg = state.slack.inbox[0].clone();
        drop(store);
        let store = Store::new(path).lock().unwrap();
        let mut loaded = store.load().unwrap();
        assert_eq!(loaded.slack.current(&msg.id).unwrap().text, "hello");
        assert_eq!(
            store
                .ingest_slack(&mut loaded, &identity(), &event, 3)
                .unwrap(),
            Route::Duplicate
        );
        loaded.slack.dismiss(&msg.id).unwrap();
        store.save(&loaded).unwrap();
        let mut loaded = store.load().unwrap();
        assert_eq!(
            store
                .ingest_slack(&mut loaded, &identity(), &event, 4)
                .unwrap(),
            Route::Duplicate
        );
        assert!(loaded.slack.inbox.is_empty());
    }
}
