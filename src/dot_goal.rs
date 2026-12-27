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
