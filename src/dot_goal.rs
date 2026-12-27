//! Explicit, bounded native Dot app-server read-only JSON-RPC.
//! Wire method names adapted from MIT BotArk dotClient.ts. No arbitrary
//! methods, tool calls, thread mutation, token acquisition or proxy bypass.
use crate::{
    Account, Adapter, Error, Provider, Result,
    dot::valid_id,
    websocket::{Endpoint, Incoming, Socket},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

const MAX_OBSERVATIONS: usize = 128;
const DEADLINE: Duration = Duration::from_secs(35);
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GoalObservation {
    pub profile: String,
    pub room: String,
    pub thread: String,
    pub goal: Option<String>,
}
impl GoalObservation {
    /// Exact canonical prior value including null vs empty string.
    pub fn fingerprint(&self) -> Result<String> {
        let bytes = serde_json::to_vec(self).map_err(|_| Error::Local)?;
        Ok(ring::digest::digest(&ring::digest::SHA256, &bytes)
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect())
    }
}
#[derive(Debug, Clone)]
pub struct GoalChange {
    before: GoalObservation,
    desired: Option<String>,
}
impl GoalChange {
    pub fn set(before: GoalObservation, desired: &str) -> Result<Self> {
        if desired.trim().is_empty() || desired.len() > 64 * 1024 {
            return Err(Error::Invalid("goal text"));
        }
        Self::new(before, Some(desired.into()))
    }
    pub fn clear(before: GoalObservation) -> Result<Self> {
        Self::new(before, None)
    }
    fn new(before: GoalObservation, desired: Option<String>) -> Result<Self> {
        if ![&before.profile, &before.room, &before.thread]
            .iter()
            .all(|s| valid_id(s))
            || before.goal.as_ref().is_some_and(|g| g.len() > 64 * 1024)
            || before.goal == desired
        {
            return Err(Error::Conflict);
        }
        Ok(Self { before, desired })
    }
    pub fn before(&self) -> &GoalObservation {
        &self.before
    }
    pub fn desired(&self) -> Option<&str> {
        self.desired.as_deref()
    }
}
fn parse_goal(profile: &str, room: &str, thread: &str, v: &Value) -> Result<GoalObservation> {
    if v.get("threadId")
        .is_some_and(|r| r.as_str() != Some(thread))
        || v.get("thread_id")
            .is_some_and(|r| r.as_str() != Some(thread))
    {
        return Err(Error::Conflict);
    }
    let goal = match v.get("goal") {
        Some(Value::Null) => None,
        Some(Value::String(s)) if s.len() <= 64 * 1024 => Some(s.clone()),
        _ => return Err(Error::Protocol),
    };
    Ok(GoalObservation {
        profile: profile.into(),
        room: room.into(),
        thread: thread.into(),
        goal,
    })
}
struct Rpc {
    socket: Socket,
    deadline: Instant,
    remaining: usize,
}
impl Rpc {
    fn new(socket: Socket) -> Self {
        Self {
            socket,
            deadline: Instant::now() + DEADLINE,
            remaining: MAX_OBSERVATIONS,
        }
    }
    fn send(&mut self, v: Value, cancel: &AtomicBool) -> Result<()> {
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        if Instant::now() >= self.deadline {
            return Err(Error::Transport);
        }
        self.socket.send_text(v.to_string())
    }
    fn call(&mut self, id: u64, method: &str, params: Value, cancel: &AtomicBool) -> Result<Value> {
        self.send(
            json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}),
            cancel,
        )?;
        loop {
            if cancel.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            if Instant::now() >= self.deadline || self.remaining == 0 {
                return Err(Error::Limit);
            }
            self.remaining -= 1;
            match self.socket.read()? {
                Incoming::Idle => continue,
                Incoming::Closed => return Err(Error::Transport),
                Incoming::Binary(_) => return Err(Error::Protocol),
                Incoming::Text(text) => {
                    let value: Value = serde_json::from_str(&text).map_err(|_| Error::Protocol)?;
                    if value.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
                        return Err(Error::Protocol);
                    }
                    // Notifications are observations only. Do not answer server
                    // requests, prompt approvals or execute injected content.
                    let Some(received) = value.get("id") else {
                        continue;
                    };
                    if received.as_u64() != Some(id) || value.get("method").is_some() {
                        return Err(Error::Conflict);
                    }
                    if value.get("error").is_some() || value.get("result").is_none() {
                        return Err(Error::Protocol);
                    }
                    return value.get("result").cloned().ok_or(Error::Protocol);
                }
            }
        }
    }
    fn initialize(&mut self, cancel: &AtomicBool) -> Result<()> {
        let _=self.call(1,"initialize",json!({"clientInfo":{"name":"dotpool","title":"DotPool","version":env!("CARGO_PKG_VERSION")},"capabilities":{"experimentalApi":true}}),cancel)?;
        self.send(json!({"jsonrpc":"2.0","method":"initialized"}), cancel)
    }
    fn get_goal(
        &mut self,
        profile: &str,
        room: &str,
        thread: &str,
        cancel: &AtomicBool,
    ) -> Result<GoalObservation> {
        if ![profile, room, thread].iter().all(|s| valid_id(s)) {
            return Err(Error::Invalid("exact Dot goal target"));
        }
        self.initialize(cancel)?;
        parse_goal(
            profile,
            room,
            thread,
            &self.call(2, "thread/goal/get", json!({"threadId":thread}), cancel)?,
        )
    }
    fn change_goal(&mut self, change: &GoalChange, cancel: &AtomicBool) -> Result<GoalObservation> {
        let before = &change.before;
        self.initialize(cancel)?;
        let current = parse_goal(
            &before.profile,
            &before.room,
            &before.thread,
            &self.call(
                2,
                "thread/goal/get",
                json!({"threadId":before.thread}),
                cancel,
            )?,
        )?;
        if &current != before {
            return Err(Error::Conflict);
        }
        // Re-read before the single explicit mutation. This is not a remote
        // atomic compare-and-swap; concurrent external writers are still possible.
        let (method, params) = match &change.desired {
            Some(goal) => (
                "thread/goal/set",
                json!({"threadId":before.thread,"goal":goal}),
            ),
            None => ("thread/goal/clear", json!({"threadId":before.thread})),
        };
        self.call(3, method, params, cancel)?;
        let observed = parse_goal(
            &before.profile,
            &before.room,
            &before.thread,
            &self.call(
                4,
                "thread/goal/get",
                json!({"threadId":before.thread}),
                cancel,
            )?,
        )?;
        if observed.goal != change.desired {
            return Err(Error::Conflict);
        }
        Ok(observed)
    }
}
impl Drop for Rpc {
    fn drop(&mut self) {
        self.socket.close();
    }
}
impl Adapter {
    /// Re-read exact profile detail; do not infer a thread from a room or
    /// select the first available thread. Workspace-specific WS routing is
    /// not established, so explicit workspace routes fail closed for now.
    pub fn dot_goal(
        &self,
        a: &Account,
        secret: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<GoalObservation> {
        if a.provider != Provider::Dot || a.proxy.is_some() || a.dot_account_id.is_some() {
            return Err(Error::Unsupported);
        }
        let (Some(profile), Some(room)) = (&a.remote_profile, &a.remote_room) else {
            return Err(Error::Invalid("choose Dot profile first"));
        };
        let bearer = Self::cred(a, secret)?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let p = self.dot_profile(a, secret, profile)?;
        if p.id != *profile || p.room != *room {
            return Err(Error::Conflict);
        }
        let thread = p.thread.ok_or(Error::NotFound)?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let socket = Socket::connect(Endpoint::dot_app_server(bearer)?, a.proxy.as_deref())?;
        Rpc::new(socket).get_goal(profile, room, &thread, cancel)
    }
    /// One explicitly approved change scoped to an exact previously observed
    /// profile/room/root thread and value. No retry on uncertain write.
    pub fn dot_change_goal(
        &self,
        a: &Account,
        secret: Option<&str>,
        change: &GoalChange,
        cancel: &AtomicBool,
    ) -> Result<GoalObservation> {
        if a.provider != Provider::Dot || a.proxy.is_some() || a.dot_account_id.is_some() {
            return Err(Error::Unsupported);
        }
        let before = change.before();
        if a.remote_profile.as_deref() != Some(&before.profile)
            || a.remote_room.as_deref() != Some(&before.room)
        {
            return Err(Error::Conflict);
        }
        let bearer = Self::cred(a, secret)?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let profile = self.dot_profile(a, secret, &before.profile)?;
        if profile.id != before.profile
            || profile.room != before.room
            || profile.thread.as_deref() != Some(&before.thread)
        {
            return Err(Error::Conflict);
        }
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let socket = Socket::connect(Endpoint::dot_app_server(bearer)?, a.proxy.as_deref())?;
        Rpc::new(socket).change_goal(change, cancel)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn real_loopback_app_server_goal_exact_rpc() {
        use std::{net::TcpListener, thread};
        use tungstenite::handshake::server::{Request, Response};
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let worker = thread::spawn(move || {
            let (tcp, _) = listener.accept().unwrap();
            tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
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
            let init: Value =
                serde_json::from_str(&ws.read().unwrap().into_text().unwrap()).unwrap();
            assert_eq!(init["id"], 1);
            assert_eq!(init["method"], "initialize");
            assert_eq!(init["params"]["clientInfo"]["name"], "dotpool");
            ws.send(tungstenite::Message::Text(
                json!({"jsonrpc":"2.0","id":1,"result":{}})
                    .to_string()
                    .into(),
            ))
            .unwrap();
            let initialized: Value =
                serde_json::from_str(&ws.read().unwrap().into_text().unwrap()).unwrap();
            assert_eq!(initialized, json!({"jsonrpc":"2.0","method":"initialized"}));
            let goal: Value =
                serde_json::from_str(&ws.read().unwrap().into_text().unwrap()).unwrap();
            assert_eq!(
                goal,
                json!({"jsonrpc":"2.0","id":2,"method":"thread/goal/get","params":{"threadId":"thread-exact"}})
            );
            ws.send(tungstenite::Message::Text(
                json!({"jsonrpc":"2.0","method":"notice","params":{}})
                    .to_string()
                    .into(),
            ))
            .unwrap();
            ws.send(tungstenite::Message::Text(json!({"jsonrpc":"2.0","id":2,"result":{"threadId":"thread-exact","goal":"fixture goal"}}).to_string().into())).unwrap();
        });
        let socket = Socket::connect(Endpoint::dot_fixture(addr, "fixture-token"), None).unwrap();
        let goal = Rpc::new(socket)
            .get_goal("profile", "room", "thread-exact", &AtomicBool::new(false))
            .unwrap();
        assert_eq!(goal.thread, "thread-exact");
        assert_eq!(goal.goal.as_deref(), Some("fixture goal"));
        worker.join().unwrap();
    }
    #[test]
    fn real_goal_change_rechecks_prior_and_verifies_new_value() {
        use std::{net::TcpListener, thread};
        use tungstenite::handshake::server::{Request, Response};
        for stale in [true, false] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let worker = thread::spawn(move || {
                let (tcp, _) = listener.accept().unwrap();
                tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut ws = tungstenite::accept_hdr_with_config(
                    tcp,
                    |_: &Request, mut resp: Response| {
                        resp.headers_mut().insert(
                            "sec-websocket-protocol",
                            "codex-app-server".parse().unwrap(),
                        );
                        Ok(resp)
                    },
                    Some(crate::websocket::config()),
                )
                .unwrap();
                for step in 0..if stale { 3 } else { 5 } {
                    let data: Value =
                        serde_json::from_str(&ws.read().unwrap().into_text().unwrap()).unwrap();
                    let response = match step {
                        0 => {
                            assert_eq!(data["method"], "initialize");
                            json!({"jsonrpc":"2.0","id":1,"result":{}})
                        }
                        1 => {
                            assert_eq!(data["method"], "initialized");
                            continue;
                        }
                        2 => {
                            assert_eq!(
                                data,
                                json!({"jsonrpc":"2.0","id":2,"method":"thread/goal/get","params":{"threadId":"t"}})
                            );
                            json!({"jsonrpc":"2.0","id":2,"result":{"goal":if stale{"other"}else{"prior"}}})
                        }
                        3 => {
                            assert_eq!(
                                data,
                                json!({"jsonrpc":"2.0","id":3,"method":"thread/goal/set","params":{"threadId":"t","goal":"new"}})
                            );
                            json!({"jsonrpc":"2.0","id":3,"result":{}})
                        }
                        4 => {
                            assert_eq!(data["method"], "thread/goal/get");
                            json!({"jsonrpc":"2.0","id":4,"result":{"goal":"new"}})
                        }
                        _ => unreachable!(),
                    };
                    ws.send(tungstenite::Message::Text(response.to_string().into()))
                        .unwrap();
                }
                if stale {
                    let next = ws.read();
                    assert!(matches!(next, Ok(tungstenite::Message::Close(_)) | Err(_)));
                }
            });
            let before = GoalObservation {
                profile: "p".into(),
                room: "r".into(),
                thread: "t".into(),
                goal: Some("prior".into()),
            };
            let change = GoalChange::set(before.clone(), "new").unwrap();
            assert!(GoalChange::set(before.clone(), "").is_err());
            assert!(GoalChange::set(before, "prior").is_err());
            let socket =
                Socket::connect(Endpoint::dot_fixture(addr, "fixture-token"), None).unwrap();
            let result = Rpc::new(socket).change_goal(&change, &AtomicBool::new(false));
            if stale {
                assert!(matches!(result, Err(Error::Conflict)));
            } else {
                assert_eq!(result.unwrap().goal.as_deref(), Some("new"));
            }
            worker.join().unwrap();
        }
    }
    #[test]
    fn invalid_goal_response_and_workspace_fail_closed() {
        assert!(parse_goal("p", "r", "t", &json!({"threadId":"other","goal":"no"})).is_err());
        assert!(parse_goal("p", "r", "t", &json!({})).is_err());
        assert!(
            parse_goal("p", "r", "t", &json!({"goal":null}))
                .unwrap()
                .goal
                .is_none()
        );
        assert!(Endpoint::dot_app_server("a,b").is_err());
        let mut a =
            Account::new("fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.set_dot_account_id("team-fixture").unwrap();
        assert!(matches!(
            Adapter::for_account(&a).unwrap().dot_goal(
                &a,
                Some("fixture"),
                &AtomicBool::new(false)
            ),
            Err(Error::Unsupported)
        ));
    }
}
