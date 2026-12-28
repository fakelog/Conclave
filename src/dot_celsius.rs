//! Bounded explicit Celsius user subscription, adapted from MIT BotArk
//! dotClient.ts, dotNormalizers.ts and DotAdapter.ts. This is not a room
//! turn-completion detector, automatic watcher, or account authentication flow.
use crate::{
    Account, Adapter, Error, Id, Message, Provider, Result, Role,
    dot::{
        accepts_heartbeat_source, check_live_envelope_message_id, id_only_change_hint, valid_id,
        verified_live_message,
    },
    dot_room_proof::DotRoomProof,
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
    Message {
        message: Box<Message>,
        update: bool,
    },
    Tombstone {
        tombstone: Box<RemoteTombstone>,
    },
    Activity {
        busy: bool,
        label: Option<String>,
    },
    /// No raw ID, content or evidence that a message or turn completed.
    RefreshHint,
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
fn event(a: &Account, proof: &DotRoomProof, v: &Value) -> Result<Option<CelsiusObservation>> {
    let (profile, room) = scope(a)?;
    if proof.account_id() != a.id || proof.profile() != profile || proof.room() != room {
        return Err(Error::Conflict);
    }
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
    for candidate in [
        v.get("room_id"),
        ev.get("room_id"),
        data.get("room_id"),
        data.pointer("/room/id"),
    ]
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
    if let Some(hint) = id_only_change_hint(kind, data, scoped)? {
        return Ok(hint.then_some(CelsiusObservation {
            account: a.id,
            profile: profile.into(),
            room: room.into(),
            event: CelsiusEvent::RefreshHint,
        }));
    }
    let observation = match kind {
        "calpico-message-add" | "calpico-message-update" => {
            let raw = data
                .get("message")
                .filter(|v| v.is_object())
                .ok_or(Error::Protocol)?;
            if let Some(raw_room) = raw.get("room_id") {
                if raw_room.as_str() != Some(room) {
                    return Ok(None);
                }
                scoped = true;
            }
            if !scoped {
                return Ok(None);
            }
            check_live_envelope_message_id(data, raw)?;
            if let Some(tombstone) = RemoteTombstone::from_wire(a, raw)? {
                CelsiusEvent::Tombstone {
                    tombstone: Box::new(tombstone),
                }
            } else {
                let message = verified_live_message(proof, raw)?;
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
            if !accepts_heartbeat_source(data, proof) {
                return Ok(None);
            }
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

/// Account messaging ACK shape from Beeper signals.go L179-219 (protocol
/// observation, not copied code). BotArk also requests a room topic as id 3,
/// but its ACK is not independently demonstrated: never require it for
/// verified global-topic messages, and consume room-topic frames only if the
/// matching reply is actually observed. Unknown topics cannot enter parser.
const GLOBAL_TOPIC: &str = "calpico-chatgpt-messaging";
#[derive(Default)]
struct SubscribeGate {
    global: bool,
    room: bool,
}
impl SubscribeGate {
    fn accepts(&mut self, frame: &Value, room_topic: &str) -> Result<bool> {
        if !frame.is_object() {
            return Err(Error::Protocol);
        }
        let id = frame.get("id").and_then(Value::as_u64);
        let is_ack = |topic: &str| {
            frame.pointer("/reply/type").and_then(Value::as_str) == Some("subscribe")
                && frame.pointer("/reply/topic_id").and_then(Value::as_str) == Some(topic)
        };
        match id {
            Some(2) => {
                if !is_ack(GLOBAL_TOPIC) {
                    return Err(Error::Protocol);
                }
                self.global = true;
                return Ok(false);
            }
            Some(3) => {
                self.room = is_ack(room_topic);
                return Ok(false);
            }
            _ => {}
        }
        if frame.get("type").and_then(Value::as_str) != Some("message") {
            return Ok(false);
        }
        Ok(match frame.get("topic_id").and_then(Value::as_str) {
            Some(GLOBAL_TOPIC) => self.global,
            Some(topic) if topic == room_topic => self.global && self.room,
            _ => false,
        })
    }
}

fn observe_session(
    mut socket: Socket,
    a: &Account,
    proof: &DotRoomProof,
    cancel: &AtomicBool,
    mut observe: impl FnMut(CelsiusObservation) -> Result<()>,
) -> Result<usize> {
    let result = (|| {
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let (profile, room) = scope(a)?;
        if proof.account_id() != a.id || proof.profile() != profile || proof.room() != room {
            return Err(Error::Conflict);
        }
        socket.send_text(subscription(a)?.to_string())?;
        let room_topic = format!("calpico-room-live:{}", proof.room());
        let mut gate = SubscribeGate::default();
        let start = Instant::now();
        let mut last_ping = start;
        let mut total = 0usize;
        let mut count = 0usize;
        for _ in 0..MAX_FRAMES {
            if cancel.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            if start.elapsed() >= SESSION {
                return if gate.global {
                    Ok(count)
                } else {
                    Err(Error::Protocol)
                };
            }
            if last_ping.elapsed() >= PING_INTERVAL {
                socket.ping()?;
                last_ping = Instant::now();
            }
            match socket.read()? {
                Incoming::Idle => continue,
                Incoming::Closed => {
                    return if gate.global {
                        Ok(count)
                    } else {
                        Err(Error::Protocol)
                    };
                }
                Incoming::Binary(_) => return Err(Error::Protocol),
                Incoming::Text(text) => {
                    total = total.checked_add(text.len()).ok_or(Error::Limit)?;
                    if total > MAX_TOTAL {
                        return Err(Error::Limit);
                    }
                    let v: Value = serde_json::from_str(&text).map_err(|_| Error::Protocol)?;
                    let frames = match &v {
                        Value::Array(frames) if frames.len() <= 64 => frames.as_slice(),
                        Value::Array(_) => return Err(Error::Limit),
                        Value::Object(_) => std::slice::from_ref(&v),
                        _ => return Err(Error::Protocol),
                    };
                    for frame in frames {
                        if cancel.load(Ordering::Acquire) {
                            return Err(Error::Cancelled);
                        }
                        if !gate.accepts(frame, &room_topic)? {
                            continue;
                        }
                        if let Some(observation) = event(a, proof, frame)? {
                            if count >= MAX_FRAMES {
                                return Err(Error::Limit);
                            }
                            observe(observation)?;
                            count += 1;
                        }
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
        scope(a)?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let proof = self.dot_verify_room(a, secret, cancel)?;
        if !proof.matches(a, Self::cred(a, secret)?) {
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
        observe_session(Socket::connect(endpoint, None)?, a, &proof, cancel, observe)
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
        let proof = crate::dot_room_proof::live_fixture(&a);
        let wrap = |room: &str, raw: Value| json!({"type":"message","payload":{"type":"calpico-message-update","payload":{"room_id":room,"message":raw}}});
        let raw = json!({"id":"m","room_id":"r1","deleted_at":"2026-01-01T00:00:05Z","role":"assistant","content":{"text":"not an observation"}});
        let observation = event(&a, &proof, &wrap("r1", raw.clone()))
            .unwrap()
            .unwrap();
        assert!(
            matches!(observation.event,CelsiusEvent::Tombstone{tombstone} if tombstone.remote_id()=="m")
        );
        assert!(
            event(&a, &proof, &wrap("another", raw.clone()))
                .unwrap()
                .is_none()
        );
        let mut wrong = raw.clone();
        wrong["room_id"] = json!("another");
        assert!(event(&a, &proof, &wrap("r1", wrong)).unwrap().is_none());
        for normal in [
            json!({"id":"missing","text":"no member"}),
            json!({"id":"unknown","account_user_id":"someone-else","role":"assistant","text":"unknown"}),
            json!({"id":"bad","account_user_id":"fixture-dot-member"}),
        ] {
            assert!(event(&a, &proof, &wrap("r1", normal)).is_err());
        }
        let mut malformed = raw;
        malformed["deleted_at"] = json!("invalid");
        assert!(event(&a, &proof, &wrap("r1", malformed)).is_err());
    }
    #[test]
    fn celsius_heartbeat_explicit_source_must_match_verified_dot() {
        let a = account();
        let proof = crate::dot_room_proof::live_fixture(&a);
        let cases = [
            (None, true),
            (
                Some(json!({"role":"user","account_user_id":"fixture-dot-member"})),
                true,
            ),
            (
                Some(json!({"role":"user","account_user_id":"fixture-human"})),
                false,
            ),
            (
                Some(json!({"role":"user","account_user_id":"foreign"})),
                false,
            ),
            (
                Some(json!({"role":"assistant","account_user_id":"fixture-dot-member"})),
                false,
            ),
            (Some(json!({"account_user_id":"fixture-dot-member"})), false),
            (Some(json!({"role":"user"})), false),
            (Some(json!({"role":"user","account_user_id":7})), false),
            (Some(json!(null)), false),
            (Some(json!([])), false),
        ];
        for (source, accepted) in cases {
            for typing in [true, false] {
                let mut payload = json!({"room_id":"r1","typing":typing});
                if let Some(source) = &source {
                    payload["source"] = source.clone();
                }
                let raw = json!({"type":"message","payload":{"type":"calpico-is-responding-heartbeat","payload":payload}});
                let observation = event(&a, &proof, &raw).unwrap();
                if accepted {
                    assert!(
                        matches!(observation, Some(CelsiusObservation { event: CelsiusEvent::Activity { busy, label: None }, .. }) if busy == typing)
                    );
                } else {
                    assert!(observation.is_none());
                }
            }
        }
    }
    #[test]
    fn id_only_celsius_change_hints_require_explicit_scope_and_valid_id() {
        let a = account();
        let proof = crate::dot_room_proof::live_fixture(&a);
        let wrap = |kind: &str, payload: Value| json!({"type":"message","payload":{"type":kind,"payload":payload}});
        for kind in ["calpico-message-update", "calpico-message-task-associated"] {
            let valid = event(
                &a,
                &proof,
                &wrap(
                    kind,
                    json!({"room_id":"r1","message_id":"PRIVATE-REMOTE","message":null}),
                ),
            )
            .unwrap()
            .unwrap();
            assert!(matches!(&valid.event, CelsiusEvent::RefreshHint));
            assert!(!format!("{valid:?}").contains("PRIVATE-REMOTE"));
            for payload in [
                json!({"room_id":"other","message_id":"m"}),
                json!({"message_id":"m"}),
            ] {
                assert!(event(&a, &proof, &wrap(kind, payload)).unwrap().is_none());
            }
            for id in [
                Value::Null,
                json!(""),
                json!(7),
                json!("bad/id"),
                json!({"id":"m"}),
            ] {
                assert!(
                    event(
                        &a,
                        &proof,
                        &wrap(kind, json!({"room_id":"r1","message_id":id}))
                    )
                    .is_err()
                );
            }
            assert!(event(&a, &proof, &wrap(kind, json!({"room_id":"r1"}))).is_err());
        }
        for raw in [
            json!({"id":"m","account_user_id":"fixture-dot-member","text":"body"}),
            json!({"id":"m","deleted_at":"2026-01-01T00:00:05Z"}),
        ] {
            assert!(
                event(
                    &a,
                    &proof,
                    &wrap(
                        "calpico-message-update",
                        json!({"room_id":"r1","message_id":"different","message":raw.clone()})
                    )
                )
                .is_err()
            );
            assert!(
                event(
                    &a,
                    &proof,
                    &wrap(
                        "calpico-message-update",
                        json!({"room_id":"r1","message_id":"m","message":raw})
                    )
                )
                .unwrap()
                .is_some()
            );
        }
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
    fn topic_gate_exact_ack_arrays_and_optional_room_ack() {
        let mut g = SubscribeGate::default();
        let room = "calpico-room-live:r1";
        let msg = |topic: &str| json!({"type":"message","topic_id":topic});
        assert!(!g.accepts(&msg(GLOBAL_TOPIC), room).unwrap());
        assert!(!g.accepts(&msg(room), room).unwrap());
        assert!(
            g.accepts(
                &json!({"id":2,"reply":{"type":"subscribe","topic_id":"wrong"}}),
                room
            )
            .is_err()
        );
        assert!(
            !g.accepts(
                &json!({"id":2,"reply":{"type":"subscribe","topic_id":GLOBAL_TOPIC}}),
                room
            )
            .unwrap()
        );
        assert!(g.accepts(&msg(GLOBAL_TOPIC), room).unwrap());
        assert!(
            !g.accepts(
                &json!({"id":3,"reply":{"type":"error","topic_id":room}}),
                room
            )
            .unwrap()
        );
        assert!(g.accepts(&msg(GLOBAL_TOPIC), room).unwrap());
        assert!(!g.accepts(&msg(room), room).unwrap());
        assert!(
            !g.accepts(
                &json!({"id":3,"reply":{"type":"subscribe","topic_id":room}}),
                room
            )
            .unwrap()
        );
        assert!(g.accepts(&msg(room), room).unwrap());
        assert!(!g.accepts(&msg("calpico-room-live:another"), room).unwrap());
        assert!(!g.accepts(&json!({"type":"message"}), room).unwrap());
    }
    #[test]
    fn actual_local_socket_unknown_actor_stops_after_valid_tombstone() {
        use std::{net::TcpListener, thread};
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let (tcp, _) = listener.accept().unwrap();
            tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut socket = tungstenite::accept(tcp).unwrap();
            let _ = socket.read().unwrap();
            let wrap = |raw: Value| json!({"type":"message","topic_id":GLOBAL_TOPIC,"payload":{"type":"calpico-message-update","payload":{"room_id":"r1","message":raw}}});
            let frames = json!([
                {"id":2,"reply":{"type":"subscribe","topic_id":GLOBAL_TOPIC}},
                wrap(json!({"id":"gone","deleted_at":"2026-01-01T00:00:05Z","content":{"text":"not imported"}})),
                wrap(json!({"id":"unknown","account_user_id":"imposter","role":"assistant","text":"never imported"})),
                wrap(json!({"id":"later","account_user_id":"fixture-dot-member","text":"not continued"}))
            ]);
            socket
                .send(tungstenite::Message::Text(frames.to_string().into()))
                .unwrap();
            // Client closes after first unknown actor, not after accepting later events.
            let end = socket.read();
            assert!(end.is_err() || matches!(end, Ok(tungstenite::Message::Close(_))));
        });
        let a = account();
        let proof = crate::dot_room_proof::live_fixture(&a);
        let mut got = Vec::new();
        assert!(
            observe_session(
                Socket::connect(Endpoint::celsius_fixture(addr), None).unwrap(),
                &a,
                &proof,
                &AtomicBool::new(false),
                |event| {
                    got.push(event);
                    Ok(())
                }
            )
            .is_err()
        );
        handle.join().unwrap();
        assert_eq!(got.len(), 1);
        assert!(
            matches!(&got[0].event,CelsiusEvent::Tombstone{tombstone} if tombstone.remote_id()=="gone")
        );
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
                // Valid pre-ACK event ignored, including unknown actor.
                json!({"type":"message","topic_id":"calpico-chatgpt-messaging","payload":{"type":"calpico-message-add","payload":{"room_id":"r1","message":{"id":"pre-ack","account_user_id":"unknown","text":"not accepted"}}}}),
                json!({"type":"message","topic_id":"calpico-chatgpt-messaging","payload":{"type":"calpico-message-update","payload":{"room_id":"r1","message_id":"pre-ack-hint"}}}),
                json!([{"id":2,"reply":{"type":"subscribe","topic_id":"calpico-chatgpt-messaging"}}]),
                json!({"type":"message","topic_id":"calpico-chatgpt-messaging","payload":{"type":"calpico-is-responding-heartbeat","payload":{"room_id":"other","typing":true}}}),
                json!({"type":"message","topic_id":"calpico-chatgpt-messaging","payload":{"type":"calpico-is-responding-heartbeat","payload":{"typing":false}}}),
                json!({"type":"message","topic_id":"calpico-chatgpt-messaging","payload":{"type":"calpico-message-add","payload":{"room_id":"r1","message":{"id":"x","room_id":"other","role":"assistant","content":{"text":"bad"}}}}}),
                json!({"type":"message","topic_id":"calpico-chatgpt-messaging","payload":{"type":"calpico-message-add","payload":{"room_id":"r1","message":{"id":"y","room_id":"r1","role":"assistant","account_user_id":"fixture-human","content":{"text":"user"}}}}}),
                json!({"type":"message","topic_id":"calpico-chatgpt-messaging","payload":{"type":"calpico-message-update","payload":{"room_id":"other","message_id":"foreign-hint"}}}),
                json!({"type":"message","topic_id":"calpico-chatgpt-messaging","payload":{"type":"calpico-message-update","payload":{"message_id":"unscoped-hint"}}}),
                json!({"type":"message","topic_id":"calpico-chatgpt-messaging","payload":{"type":"calpico-message-update","payload":{"room_id":"r1","message_id":"PRIVATE-HINT-UPDATE"}}}),
                json!({"type":"message","topic_id":"calpico-chatgpt-messaging","payload":{"type":"calpico-message-task-associated","payload":{"room_id":"r1","message_id":"PRIVATE-HINT-TASK","message":null}}}),
                json!({"type":"message","topic_id":"calpico-chatgpt-messaging","payload":{"type":"calpico-message-add","payload":{"room_id":"r1","message_id":"m1","message":{"id":"m1","room_id":"r1","role":"user","account_user_id":"fixture-dot-member","content":{"text":"fixture"},"created_at":"2026-01-01T00:00:01Z"}}}}),
                json!({"type":"message","topic_id":"calpico-chatgpt-messaging","payload":{"type":"calpico-is-responding-heartbeat","payload":{"room_id":"r1","typing":true,"source":{"role":"user","account_user_id":"fixture-dot-member"}}}}),
                json!({"type":"message","topic_id":"calpico-chatgpt-messaging","payload":{"type":"calpico-is-responding-heartbeat","payload":{"room_id":"r1","typing":false,"source":{"role":"user","account_user_id":"fixture-human"}}}}),
                json!({"type":"message","topic_id":"calpico-chatgpt-messaging","payload":{"type":"calpico-is-responding-heartbeat","payload":{"room_id":"r1","typing":false,"source":{"role":"assistant","account_user_id":"fixture-dot-member"}}}}),
                json!({"type":"message","topic_id":"calpico-chatgpt-messaging","payload":{"type":"calpico-is-responding-heartbeat","payload":{"room_id":"r1","typing":true,"source":null}}}),
                json!({"type":"message","topic_id":"calpico-chatgpt-messaging","payload":{"type":"calpico-room-live-state","payload":{"room_id":"r1","threads":[{"turn_status":"unknown"}]}}}),
                json!({"type":"message","topic_id":"calpico-chatgpt-messaging","payload":{"type":"calpico-room-live-state","payload":{"room_id":"r1","threads":[{"activity_status":{"status_type":"ready","status_label":"Done"}}]}}}),
            ] {
                ws.send(tungstenite::Message::Text(message.to_string().into()))
                    .unwrap();
            }
            ws.close(None).unwrap();
        });
        let a = account();
        let proof = crate::dot_room_proof::live_fixture(&a);
        let mut got = Vec::new();
        let count = observe_session(
            Socket::connect(Endpoint::celsius_fixture(addr), None).unwrap(),
            &a,
            &proof,
            &AtomicBool::new(false),
            |o| {
                got.push(o);
                Ok(())
            },
        )
        .unwrap();
        worker.join().unwrap();
        assert_eq!(count, 5);
        assert!(
            got.iter()
                .all(|o| o.account == a.id && o.room == "r1" && o.profile == "d1")
        );
        assert!(matches!(&got[0].event, CelsiusEvent::RefreshHint));
        assert!(matches!(&got[1].event, CelsiusEvent::RefreshHint));
        assert!(!format!("{got:?}").contains("PRIVATE-HINT"));
        assert!(
            matches!(&got[2].event,CelsiusEvent::Message{message,update:false} if message.remote_id.as_deref()==Some("m1")&&crate::dot_observation::verified_created_at_ns(message,"r1").is_some())
        );
        assert!(matches!(
            &got[3].event,
            CelsiusEvent::Activity { busy: true, .. }
        ));
        assert!(
            matches!(&got[4].event,CelsiusEvent::Activity{busy:false,label:Some(s)} if s=="Done")
        );
    }
}
