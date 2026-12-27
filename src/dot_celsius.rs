//! Bounded explicit Celsius user subscription, adapted from MIT BotArk
//! dotClient.ts, dotNormalizers.ts and DotAdapter.ts. This is not a room
//! turn-completion detector, automatic watcher, or account authentication flow.
use crate::{
    Account, Adapter, Error, Id, Message, Provider, Result, Role,
    dot::{normalize_message, valid_id},
    dot_tombstone::RemoteTombstone,
    provider::{path, validate_endpoint},
    websocket::{Endpoint, Incoming, Socket},
};
use serde_json::{Value, json};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
const MAX_FRAMES: usize = 512;
const MAX_TOTAL: usize = 8 * 1024 * 1024;
const SESSION: Duration = Duration::from_secs(35);
const PING_INTERVAL: Duration = Duration::from_secs(25);

#[derive(Debug, Clone)]
pub struct CelsiusObservation {
    pub account: Id,
    pub profile: String,
    pub room: String,
    pub event: CelsiusEvent,
}
#[derive(Debug, Clone)]
pub enum CelsiusEvent {
    Message { message: Box<Message>, update: bool },
    Tombstone { tombstone: Box<RemoteTombstone> },
    Activity { busy: bool, label: Option<String> },
}
fn scope(a: &Account) -> Result<(&str, &str)> {
    if a.provider != Provider::Dot || a.proxy.is_some() || a.dot_account_id.is_some() {
        return Err(Error::Unsupported);
    }
    let (Some(profile), Some(room)) = (a.remote_profile.as_deref(), a.remote_room.as_deref())
    else {
        return Err(Error::Invalid("select exact Dot profile and room"));
    };
    if !valid_id(profile) || !valid_id(room) || room.contains(':') {
        return Err(Error::Invalid("Celsius room scope"));
    }
    Ok((profile, room))
}
fn subscription(a: &Account) -> Result<Value> {
    let (_, room) = scope(a)?;
    Ok(json!([
        {"command":{"type":"connect","presence":{"type":"presence","state":"foreground"}},"id":1},
        {"command":{"type":"subscribe","topic_id":"calpico-chatgpt-messaging"},"id":2},
        {"command":{"type":"subscribe","topic_id":format!("calpico-room-live:{room}")},"id":3}
    ]))
}
fn discovery(v: &Value) -> Result<Endpoint> {
    Endpoint::dot_celsius(
        v.get("websocket_url")
            .and_then(Value::as_str)
            .ok_or(Error::Protocol)?,
    )
}
fn event(a: &Account, v: &Value) -> Result<Option<CelsiusObservation>> {
    let (profile, room) = scope(a)?;
    if !v.is_object() {
        return Err(Error::Protocol);
    }
    if v.get("type").and_then(Value::as_str) != Some("message") {
        return Ok(None);
    }
    let ev = v
        .get("payload")
        .filter(|p| p.is_object())
        .ok_or(Error::Protocol)?;
    let data = ev.get("payload").unwrap_or(ev);
    if !data.is_object() {
        return Err(Error::Protocol);
    }
    // Unlike BotArk, never assume an unscoped event belongs to the selected
    // room: the general messaging topic includes potentially other rooms.
    let mut scoped = false;
    for candidate in [ev.get("room_id"), data.get("room_id")]
        .into_iter()
        .flatten()
    {
        if candidate.as_str() != Some(room) {
            return Ok(None);
        }
        scoped = true;
    }
    let kind = ev
        .get("type")
        .and_then(Value::as_str)
        .ok_or(Error::Protocol)?;
    let observation = match kind {
        "calpico-message-add" | "calpico-message-update" => {
            let Some(raw) = data.get("message") else {
                return Ok(None);
            };
            if let Some(raw_room) = raw.get("room_id") {
                if raw_room.as_str() != Some(room) {
                    return Ok(None);
                }
                scoped = true;
            }
            if !scoped {
                return Ok(None);
            }
            if let Some(tombstone) = RemoteTombstone::from_wire(a, raw)? {
                CelsiusEvent::Tombstone {
                    tombstone: Box::new(tombstone),
                }
            } else {
                let Some(message) = normalize_message(raw, room) else {
                    return Ok(None);
                };
                if message.role != Role::Assistant {
                    return Ok(None);
                }
                CelsiusEvent::Message {
                    message: Box::new(message),
                    update: kind == "calpico-message-update",
                }
            }
        }
        "calpico-is-responding-heartbeat" if scoped => {
            let Some(busy) = data.get("typing").and_then(Value::as_bool) else {
                return Ok(None);
            };
            CelsiusEvent::Activity { busy, label: None }
        }
        "calpico-room-live" | "calpico-room-live-state" if scoped => {
            let Some(first) = data.pointer("/threads/0") else {
                return Ok(None);
            };
            let status = first
                .pointer("/activity_status/status_type")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty());
            let turn = first
                .get("turn_status")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty());
            if status.is_none() && turn.is_none() {
                return Ok(None);
            }
            // Unknown turn state alone is not evidence of idle.
            let busy = match (status, turn) {
                (_, Some("in_progress")) => true,
                (Some(s), _) => !s.eq_ignore_ascii_case("ready"),
                _ => return Ok(None),
            };
            let label = first
                .pointer("/activity_status/status_label")
                .or_else(|| first.get("summary"))
                .and_then(Value::as_str)
                .filter(|s| s.len() <= 512 && !s.chars().any(char::is_control))
                .map(str::to_owned);
            CelsiusEvent::Activity { busy, label }
        }
        _ => return Ok(None),
    };
    Ok(Some(CelsiusObservation {
        account: a.id,
        profile: profile.into(),
        room: room.into(),
        event: observation,
    }))
}

fn observe_session(
    mut socket: Socket,
    a: &Account,
    cancel: &AtomicBool,
    mut observe: impl FnMut(CelsiusObservation) -> Result<()>,
) -> Result<usize> {
    let result = (|| {
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        socket.send_text(subscription(a)?.to_string())?;
        let start = Instant::now();
        let mut last_ping = start;
        let mut total = 0usize;
        let mut count = 0usize;
        for _ in 0..MAX_FRAMES {
            if cancel.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            if start.elapsed() >= SESSION {
                return Ok(count);
            }
            if last_ping.elapsed() >= PING_INTERVAL {
                socket.ping()?;
                last_ping = Instant::now();
            }
            match socket.read()? {
                Incoming::Idle => continue,
                Incoming::Closed => return Ok(count),
                Incoming::Binary(_) => return Err(Error::Protocol),
                Incoming::Text(text) => {
                    total = total.checked_add(text.len()).ok_or(Error::Limit)?;
                    if total > MAX_TOTAL {
                        return Err(Error::Limit);
                    }
                    let v: Value = serde_json::from_str(&text).map_err(|_| Error::Protocol)?;
                    if let Some(observation) = event(a, &v)? {
                        observe(observation)?;
                        count += 1;
                    }
                }
            }
        }
        Err(Error::Limit)
    })();
    socket.close();
    result
}
fn discovery_url(root: &url::Url) -> Result<url::Url> {
    path(root, &["celsius", "ws", "user"])
}
impl Adapter {
    /// One explicit read-only subscription, no reconnect or automatic send.
    /// The supplied bearer is used only on the fixed-origin REST discovery.
    /// The discovered URL is never returned, logged, or reused across accounts.
    pub fn dot_celsius(
        &self,
        a: &Account,
        secret: Option<&str>,
        cancel: &AtomicBool,
        observe: impl FnMut(CelsiusObservation) -> Result<()>,
    ) -> Result<usize> {
        let (profile, room) = scope(a)?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let fresh = self.dot_profile(a, secret, profile)?;
        if fresh.id != profile || fresh.room != room {
            return Err(Error::Conflict);
        }
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let root = validate_endpoint(Provider::Dot, &a.base_url)?;
        let v = Self::json(self.request(
            a,
            secret,
            discovery_url(&root)?,
            reqwest::Method::GET,
            None,
        )?)?;
        let endpoint = discovery(&v)?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        observe_session(Socket::connect(endpoint, None)?, a, cancel, observe)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn account() -> Account {
        let mut a =
            Account::new("fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some("d1".into());
        a.remote_room = Some("r1".into());
        a
    }
    #[test]
    fn remote_deletion_celsius_requires_exact_room_and_never_normalizes_text() {
        let a = account();
        let wrap = |room: &str, raw: Value| json!({"type":"message","payload":{"type":"calpico-message-update","payload":{"room_id":room,"message":raw}}});
        let raw = json!({"id":"m","room_id":"r1","deleted_at":"2026-01-01T00:00:05Z","role":"assistant","content":{"text":"not an observation"}});
        let observation = event(&a, &wrap("r1", raw.clone())).unwrap().unwrap();
        assert!(
            matches!(observation.event,CelsiusEvent::Tombstone{tombstone} if tombstone.remote_id()=="m")
        );
        assert!(event(&a, &wrap("another", raw.clone())).unwrap().is_none());
        let mut wrong = raw.clone();
        wrong["room_id"] = json!("another");
        assert!(event(&a, &wrap("r1", wrong)).unwrap().is_none());
        let mut malformed = raw;
        malformed["deleted_at"] = json!("invalid");
        assert!(event(&a, &wrap("r1", malformed)).is_err());
    }
    #[test]
    fn exact_discovery_origin_and_route() {
        let root = validate_endpoint(Provider::Dot, Provider::Dot.default_url()).unwrap();
        assert_eq!(
            discovery_url(&root).unwrap().as_str(),
            "https://chatgpt.com/backend-api/celsius/ws/user"
        );
        assert!(
            discovery(&json!({"websocket_url":"wss://ws.chatgpt.com/p20/ws/user/fixture"})).is_ok()
        );
        for u in [
            "wss://ws.chatgpt.com.evil.test/p20/ws/user/x",
            "ws://ws.chatgpt.com/p20/ws/user/x",
            "wss://other.chatgpt.com/p20/ws/user/x",
            "wss://ws.chatgpt.com:444/p20/ws/user/x",
            "wss://user@ws.chatgpt.com/p20/ws/user/x",
            "wss://ws.chatgpt.com/p20/ws/user/",
            "wss://ws.chatgpt.com/fixture",
            "wss://ws.chatgpt.com/p20/ws/user/x#secret",
        ] {
            assert!(discovery(&json!({"websocket_url":u})).is_err(), "{u}");
        }
        assert!(discovery(&json!({"url":"wss://ws.chatgpt.com/p20/ws/user/fixture"})).is_err());
        let mut a =
            Account::new("fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.set_dot_account_id("team-fixture").unwrap();
        let adapter = Adapter::for_account(&a).unwrap();
        assert!(matches!(
            adapter.dot_celsius(&a, Some("fixture"), &AtomicBool::new(false), |_| Ok(())),
            Err(Error::Unsupported)
        ));
    }
    #[test]
    fn actual_local_upgrade_and_scope() {
        use std::{net::TcpListener, thread};
        use tungstenite::handshake::server::{Request, Response};
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let worker = thread::spawn(move || {
            let (tcp, _) = l.accept().unwrap();
            tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut ws = tungstenite::accept_hdr_with_config(
                tcp,
                |req: &Request, resp: Response| {
                    assert_eq!(req.uri().path(), "/p20/ws/user/fixture");
                    assert_eq!(req.headers()["Origin"], "https://chatgpt.com");
                    for header in ["Authorization", "Cookie", "Sec-WebSocket-Protocol"] {
                        assert!(req.headers().get(header).is_none());
                    }
                    Ok(resp)
                },
                Some(crate::websocket::config()),
            )
            .unwrap();
            let command: Value =
                serde_json::from_str(&ws.read().unwrap().into_text().unwrap()).unwrap();
            assert_eq!(
                command,
                json!([
                    {"command":{"type":"connect","presence":{"type":"presence","state":"foreground"}},"id":1},
                    {"command":{"type":"subscribe","topic_id":"calpico-chatgpt-messaging"},"id":2},
                    {"command":{"type":"subscribe","topic_id":"calpico-room-live:r1"},"id":3}
                ])
            );
            for message in [
                json!({"type":"ack","id":1}),
                json!({"type":"message","payload":{"type":"calpico-is-responding-heartbeat","payload":{"room_id":"other","typing":true}}}),
                json!({"type":"message","payload":{"type":"calpico-is-responding-heartbeat","payload":{"typing":false}}}),
                json!({"type":"message","payload":{"type":"calpico-message-add","payload":{"room_id":"r1","message":{"id":"x","room_id":"other","role":"assistant","content":{"text":"bad"}}}}}),
                json!({"type":"message","payload":{"type":"calpico-message-add","payload":{"room_id":"r1","message":{"id":"y","room_id":"r1","role":"user","content":{"text":"user"}}}}}),
                json!({"type":"message","payload":{"type":"calpico-message-add","payload":{"room_id":"r1","message":{"id":"m1","room_id":"r1","role":"assistant","content":{"text":"fixture"}}}}}),
                json!({"type":"message","payload":{"type":"calpico-is-responding-heartbeat","payload":{"room_id":"r1","typing":true}}}),
                json!({"type":"message","payload":{"type":"calpico-room-live-state","payload":{"room_id":"r1","threads":[{"turn_status":"unknown"}]}}}),
                json!({"type":"message","payload":{"type":"calpico-room-live-state","payload":{"room_id":"r1","threads":[{"activity_status":{"status_type":"ready","status_label":"Done"}}]}}}),
            ] {
                ws.send(tungstenite::Message::Text(message.to_string().into()))
                    .unwrap();
            }
            ws.close(None).unwrap();
        });
        let a = account();
        let mut got = Vec::new();
        let count = observe_session(
            Socket::connect(Endpoint::celsius_fixture(addr), None).unwrap(),
            &a,
            &AtomicBool::new(false),
            |o| {
                got.push(o);
                Ok(())
            },
        )
        .unwrap();
        worker.join().unwrap();
        assert_eq!(count, 3);
        assert!(
            got.iter()
                .all(|o| o.account == a.id && o.room == "r1" && o.profile == "d1")
        );
        assert!(
            matches!(&got[0].event,CelsiusEvent::Message{message,update:false} if message.remote_id.as_deref()==Some("m1"))
        );
        assert!(matches!(
            &got[1].event,
            CelsiusEvent::Activity { busy: true, .. }
        ));
        assert!(
            matches!(&got[2].event,CelsiusEvent::Activity{busy:false,label:Some(s)} if s=="Done")
        );
    }
}
