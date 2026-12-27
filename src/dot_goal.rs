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
/// Account-level observation, not a guarantee of remaining entitlement.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DotRateLimits {
    pub plan_type: Option<String>,
    pub primary: Option<DotRateWindow>,
    pub secondary: Option<DotRateWindow>,
}
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DotRateWindow {
    pub used_percent: Option<f64>,
    /// Raw wire timestamp; no unsupported unit conversion or countdown.
    pub resets_at: Option<u64>,
}
/// First page only: BotArk requests includeHidden=true, limit=100, cursor=null.
/// Listing a model does not prove that a user is entitled to invoke it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DotModelRoster {
    pub models: Vec<DotCatalogModel>,
    pub more_available: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DotCatalogModel {
    pub id: String,
    pub model: String,
    pub display_name: String,
    pub hidden: bool,
    pub is_default: bool,
    /// Typed optional wire observations; missing is not a server default.
    /// BotArk returns model/list as unknown. Field names are from upstream
    /// openai/codex app-server protocol v2 Model and ReasoningEffortOption:
    /// https://github.com/openai/codex/blob/main/codex-rs/app-server-protocol/src/protocol/v2/model.rs
    pub description: Option<String>,
    pub supported_reasoning_efforts: Option<Vec<DotReasoningEffort>>,
    pub default_reasoning_effort: Option<String>,
    pub input_modalities: Option<Vec<String>>,
    pub model_specialty: Option<String>,
    pub multi_agent_version: Option<String>,
    pub service_tiers: Option<Vec<DotModelServiceTier>>,
    pub default_service_tier: Option<String>,
    /// Legacy advertised speed tiers, distinct from serviceTiers.
    pub additional_speed_tiers: Option<Vec<String>>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DotReasoningEffort {
    pub reasoning_effort: String,
    pub description: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DotModelServiceTier {
    pub id: String,
    pub name: String,
    pub description: String,
}
/// Explicit user-selected pair from an observed (not verified entitlement)
/// roster. Use model, not the display name or catalog row ID, on native wire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DotNativeModelSelection {
    pub model: String,
    pub effort: String,
}
impl DotModelRoster {
    pub fn select_native(&self, row_id: &str, effort: &str) -> Result<DotNativeModelSelection> {
        let row = self
            .models
            .iter()
            .find(|m| m.id == row_id)
            .ok_or(Error::NotFound)?;
        fn valid(s: &str, max: usize) -> bool {
            !s.is_empty()
                && s.len() <= max
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        }
        if !valid(&row.model, 160) || !valid(effort, 64) {
            return Err(Error::Invalid("explicit native model and effort"));
        }
        if !row
            .supported_reasoning_efforts
            .as_ref()
            .is_some_and(|options| options.iter().any(|o| o.reasoning_effort == effort))
        {
            return Err(Error::Unsupported);
        }
        Ok(DotNativeModelSelection {
            model: row.model.clone(),
            effort: effort.into(),
        })
    }
}
fn observed_text(v: &Value, max: usize) -> Result<String> {
    let s = v.as_str().ok_or(Error::Protocol)?;
    if s.is_empty() || s.len() > max || s.chars().any(char::is_control) {
        return Err(Error::Protocol);
    }
    Ok(s.into())
}
fn optional_text(v: Option<&Value>, max: usize) -> Result<Option<String>> {
    v.filter(|x| !x.is_null())
        .map(|x| observed_text(x, max))
        .transpose()
}
fn observed_window(used: Option<&Value>, reset: Option<&Value>) -> Result<DotRateWindow> {
    let used_percent = used
        .filter(|v| !v.is_null())
        .map(|v| {
            v.as_f64()
                .filter(|n| n.is_finite() && *n >= 0.0 && *n <= 1_000_000.0)
                .ok_or(Error::Protocol)
        })
        .transpose()?;
    let resets_at = reset
        .filter(|v| !v.is_null())
        .map(|v| v.as_u64().ok_or(Error::Protocol))
        .transpose()?;
    Ok(DotRateWindow {
        used_percent,
        resets_at,
    })
}
fn parse_rate_limits(v: &Value) -> Result<DotRateLimits> {
    let root = v.as_object().ok_or(Error::Protocol)?;
    let r = match root.get("rateLimits") {
        Some(inner) => inner.as_object().ok_or(Error::Protocol)?,
        None => root,
    };
    let window = |name: &str, used: &str, reset: &str| -> Result<Option<DotRateWindow>> {
        if let Some(v) = r.get(name) {
            if v.is_null() {
                return Ok(None);
            }
            let obj = v.as_object().ok_or(Error::Protocol)?;
            return observed_window(obj.get("usedPercent"), obj.get("resetsAt")).map(Some);
        }
        if r.contains_key(used) || r.contains_key(reset) {
            return observed_window(r.get(used), r.get(reset)).map(Some);
        }
        Ok(None)
    };
    if ![
        "planType",
        "primary",
        "secondary",
        "primaryUsedPct",
        "primaryResetsAt",
        "secondaryUsedPct",
        "secondaryResetsAt",
    ]
    .iter()
    .any(|k| r.contains_key(*k))
    {
        return Err(Error::Protocol);
    }
    Ok(DotRateLimits {
        plan_type: optional_text(r.get("planType"), 128)?,
        primary: window("primary", "primaryUsedPct", "primaryResetsAt")?,
        secondary: window("secondary", "secondaryUsedPct", "secondaryResetsAt")?,
    })
}
const MAX_MODEL_OPTIONS: usize = 32;
const MAX_MODEL_DESCRIPTION: usize = 4096;
const MAX_OPTION_DESCRIPTION: usize = 1024;
fn model_description(v: &Value, limit: usize) -> Result<String> {
    let s = v.as_str().ok_or(Error::Protocol)?;
    // Plain text only; do not render as markup or execute/linkify contents.
    if s.len() > limit
        || s.chars().any(|c| {
            (c.is_control() && !matches!(c, '\n' | '\t'))
                || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
    {
        return Err(Error::Protocol);
    }
    Ok(s.into())
}
fn model_option(v: &Value) -> Result<String> {
    let s = v.as_str().ok_or(Error::Protocol)?;
    // Wire option names are identifiers rather than free-form UI labels.
    if s.is_empty()
        || s.len() > 64
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return Err(Error::Protocol);
    }
    Ok(s.into())
}
fn optional_model_list<T>(
    v: Option<&Value>,
    parse: impl Fn(&Value) -> Result<T>,
    key: impl Fn(&T) -> &str,
) -> Result<Option<Vec<T>>> {
    let Some(v) = v else {
        return Ok(None);
    };
    let rows = v.as_array().ok_or(Error::Protocol)?;
    if rows.len() > MAX_MODEL_OPTIONS {
        return Err(Error::Limit);
    }
    let mut seen = std::collections::HashSet::new();
    let mut result = Vec::with_capacity(rows.len());
    for row in rows {
        let option = parse(row)?;
        if !seen.insert(key(&option).to_owned()) {
            return Err(Error::Conflict);
        }
        result.push(option);
    }
    Ok(Some(result))
}
fn reasoning_option(v: &Value) -> Result<DotReasoningEffort> {
    Ok(DotReasoningEffort {
        reasoning_effort: model_option(v.get("reasoningEffort").ok_or(Error::Protocol)?)?,
        description: model_description(
            v.get("description").ok_or(Error::Protocol)?,
            MAX_OPTION_DESCRIPTION,
        )?,
    })
}
fn service_tier(v: &Value) -> Result<DotModelServiceTier> {
    Ok(DotModelServiceTier {
        id: model_option(v.get("id").ok_or(Error::Protocol)?)?,
        name: observed_text(v.get("name").ok_or(Error::Protocol)?, 256)?,
        description: model_description(
            v.get("description").ok_or(Error::Protocol)?,
            MAX_OPTION_DESCRIPTION,
        )?,
    })
}
fn required_if_present<T>(
    v: Option<&Value>,
    parse: impl FnOnce(&Value) -> Result<T>,
) -> Result<Option<T>> {
    v.map(parse).transpose()
}
fn parse_model_roster(v: &Value) -> Result<DotModelRoster> {
    let rows = v
        .get("data")
        .and_then(Value::as_array)
        .ok_or(Error::Protocol)?;
    if rows.len() > 100 {
        return Err(Error::Limit);
    }
    let more_available = optional_text(v.get("nextCursor"), 4096)?.is_some();
    let mut ids = std::collections::HashSet::new();
    let mut models = Vec::with_capacity(rows.len());
    for row in rows {
        let obj = row.as_object().ok_or(Error::Protocol)?;
        let string = |k| observed_text(obj.get(k).ok_or(Error::Protocol)?, 512);
        let flag = |k| obj.get(k).and_then(Value::as_bool).ok_or(Error::Protocol);
        let id = string("id")?;
        if !ids.insert(id.clone()) {
            return Err(Error::Conflict);
        }
        models.push(DotCatalogModel {
            id,
            model: string("model")?,
            display_name: string("displayName")?,
            hidden: flag("hidden")?,
            is_default: flag("isDefault")?,
            description: required_if_present(obj.get("description"), |v| {
                model_description(v, MAX_MODEL_DESCRIPTION)
            })?,
            supported_reasoning_efforts: optional_model_list(
                obj.get("supportedReasoningEfforts"),
                reasoning_option,
                |o| &o.reasoning_effort,
            )?,
            default_reasoning_effort: required_if_present(
                obj.get("defaultReasoningEffort"),
                model_option,
            )?,
            input_modalities: optional_model_list(
                obj.get("inputModalities"),
                model_option,
                String::as_str,
            )?,
            model_specialty: obj
                .get("modelSpecialty")
                .filter(|v| !v.is_null())
                .map(|v| observed_text(v, 256))
                .transpose()?,
            multi_agent_version: obj
                .get("multiAgentVersion")
                .filter(|v| !v.is_null())
                .map(model_option)
                .transpose()?,
            service_tiers: optional_model_list(obj.get("serviceTiers"), service_tier, |o| &o.id)?,
            default_service_tier: obj
                .get("defaultServiceTier")
                .filter(|v| !v.is_null())
                .map(model_option)
                .transpose()?,
            additional_speed_tiers: optional_model_list(
                obj.get("additionalSpeedTiers"),
                model_option,
                String::as_str,
            )?,
        });
    }
    Ok(DotModelRoster {
        models,
        more_available,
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
        let _=self.call(1,"initialize",json!({"clientInfo":{"name":"conclave","title":"Conclave","version":env!("CARGO_PKG_VERSION")},"capabilities":{"experimentalApi":true}}),cancel)?;
        self.send(json!({"jsonrpc":"2.0","method":"initialized"}), cancel)
    }
    fn rate_limits(&mut self, cancel: &AtomicBool) -> Result<DotRateLimits> {
        self.initialize(cancel)?;
        parse_rate_limits(&self.call(2, "account/rateLimits/read", json!({}), cancel)?)
    }
    fn model_roster(&mut self, cancel: &AtomicBool) -> Result<DotModelRoster> {
        self.initialize(cancel)?;
        parse_model_roster(&self.call(
            2,
            "model/list",
            json!({"includeHidden":true,"cursor":null,"limit":100}),
            cancel,
        )?)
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
    fn dot_account_read_rpc(a: &Account, secret: Option<&str>, cancel: &AtomicBool) -> Result<Rpc> {
        if a.provider != Provider::Dot || a.proxy.is_some() || a.dot_account_id.is_some() {
            return Err(Error::Unsupported);
        }
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let bearer = Self::cred(a, secret)?;
        Ok(Rpc::new(Socket::connect(
            Endpoint::dot_app_server(bearer)?,
            None,
        )?))
    }
    /// Read rate limits for the authenticated account, never acquire a token.
    pub fn dot_rate_limits(
        &self,
        a: &Account,
        secret: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<DotRateLimits> {
        Self::dot_account_read_rpc(a, secret, cancel)?.rate_limits(cancel)
    }
    /// Read the first model roster page, including hidden models.
    pub fn dot_model_roster(
        &self,
        a: &Account,
        secret: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<DotModelRoster> {
        Self::dot_account_read_rpc(a, secret, cancel)?.model_roster(cancel)
    }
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
            assert_eq!(init["params"]["clientInfo"]["name"], "conclave");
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
    fn usage_schema_preserves_missing_and_wire_values() {
        let r = parse_rate_limits(&json!({"rateLimits":{"planType":"example","primary":{"usedPercent":30.5,"resetsAt":1700000000},"secondary":null}})).unwrap();
        assert_eq!(r.plan_type.as_deref(), Some("example"));
        assert_eq!(
            r.primary.unwrap(),
            DotRateWindow {
                used_percent: Some(30.5),
                resets_at: Some(1700000000)
            }
        );
        assert_eq!(r.secondary, None);
        let r =
            parse_rate_limits(&json!({"secondaryUsedPct":92,"primaryResetsAt":1700000000000u64}))
                .unwrap();
        assert_eq!(r.plan_type, None);
        assert_eq!(r.primary.unwrap().resets_at, Some(1700000000000));
        assert_eq!(r.secondary.unwrap().used_percent, Some(92.0));
        for bad in [
            json!({}),
            json!({"rateLimits":null}),
            json!({"primary":{"usedPercent":-1}}),
            json!({"secondary":false}),
            json!({"primaryResetsAt":"today"}),
        ] {
            assert!(parse_rate_limits(&bad).is_err());
        }
        let row = json!({"id":"fixture-id","model":"fixture-model","displayName":"Fixture","hidden":true,"isDefault":false});
        assert!(parse_model_roster(&json!({"data":[row.clone(),row.clone()]})).is_err());
        assert!(matches!(
            parse_model_roster(&json!({"data":vec![row.clone();101]})),
            Err(Error::Limit)
        ));
        assert!(parse_model_roster(&json!({"data":[{"id":"broken"}]})).is_err());
        assert!(parse_model_roster(&json!({"data":[],"nextCursor":{} })).is_err());
    }
    fn complete_model_row() -> Value {
        json!({
            "id":"fixture-row-id","model":"fixture-model-slug","displayName":"Fixture",
            "description":"A synthetic catalog row","hidden":true,"isDefault":false,
            "supportedReasoningEfforts":[{"reasoningEffort":"medium","description":"balanced"},{"reasoningEffort":"ultra","description":""}],
            "defaultReasoningEffort":"medium",
            "inputModalities":["text","image"],"modelSpecialty":"fixture specialty",
            "multiAgentVersion":"v2","serviceTiers":[{"id":"fast","name":"Fast","description":"Synthetic tier"}],
            "defaultServiceTier":"fast","additionalSpeedTiers":["fast"],
            "availableAccessPrograms":{"opaque":"not copied"},"unrecognizedPayload":"not copied"
        })
    }
    #[test]
    fn model_roster_wire_metadata_and_explicit_selection() {
        let roster =
            parse_model_roster(&json!({"data":[complete_model_row()],"nextCursor":null})).unwrap();
        let m = &roster.models[0];
        assert_eq!(m.description.as_deref(), Some("A synthetic catalog row"));
        assert_eq!(m.default_reasoning_effort.as_deref(), Some("medium"));
        assert_eq!(
            m.supported_reasoning_efforts.as_ref().unwrap()[1].reasoning_effort,
            "ultra"
        );
        assert_eq!(
            m.input_modalities.as_ref().unwrap(),
            &vec!["text".to_string(), "image".to_string()]
        );
        assert_eq!(m.service_tiers.as_ref().unwrap()[0].id, "fast");
        assert_eq!(m.default_service_tier.as_deref(), Some("fast"));
        assert_eq!(m.multi_agent_version.as_deref(), Some("v2"));
        assert_eq!(
            roster.select_native("fixture-row-id", "ultra").unwrap(),
            DotNativeModelSelection {
                model: "fixture-model-slug".into(),
                effort: "ultra".into()
            }
        );
        assert!(matches!(
            roster.select_native("fixture-row-id", "high"),
            Err(Error::Unsupported)
        ));
        assert!(
            roster
                .select_native("fixture-model-slug", "medium")
                .is_err()
        );
        assert!(roster.select_native("fixture-row-id", "").is_err());
        let value = serde_json::to_value(&roster).unwrap();
        assert_eq!(
            value["models"][0]["supported_reasoning_efforts"][1]["description"],
            ""
        );
        assert!(value["models"][0].get("availableAccessPrograms").is_none());
        assert!(value["models"][0].get("unrecognizedPayload").is_none());
        let old=parse_model_roster(&json!({"data":[{"id":"old","model":"old","displayName":"Legacy","hidden":false,"isDefault":true}]})).unwrap();
        assert!(old.models[0].supported_reasoning_efforts.is_none());
        assert!(old.models[0].default_reasoning_effort.is_none());
        assert!(old.select_native("old", "medium").is_err());
        let mut raw = complete_model_row();
        raw["supportedReasoningEfforts"] = json!([]);
        raw["description"] = json!("");
        let empty = parse_model_roster(&json!({"data":[raw]})).unwrap();
        assert_eq!(empty.models[0].supported_reasoning_efforts, Some(vec![]));
        assert_eq!(empty.models[0].description.as_deref(), Some(""));
        assert!(empty.select_native("fixture-row-id", "medium").is_err());
    }
    #[test]
    fn malformed_model_metadata_is_not_a_fallback() {
        for (field, bad) in [
            ("description", json!(null)),
            ("description", json!("x".repeat(MAX_MODEL_DESCRIPTION + 1))),
            ("description", json!("text\u{001b}")),
            ("description", json!("text\u{202e}")),
            ("supportedReasoningEfforts", json!(null)),
            (
                "supportedReasoningEfforts",
                json!([{"reasoningEffort":"medium"}]),
            ),
            (
                "supportedReasoningEfforts",
                json!([{"reasoningEffort":"medium","description":"a"},{"reasoningEffort":"medium","description":"b"}]),
            ),
            (
                "supportedReasoningEfforts",
                json!([{"reasoningEffort":"bad effort","description":"x"}]),
            ),
            ("inputModalities", json!(["text", "text"])),
            (
                "inputModalities",
                json!(vec!["text"; MAX_MODEL_OPTIONS + 1]),
            ),
            ("defaultReasoningEffort", json!("")),
            ("serviceTiers", json!([{"id":"fast","name":"Fast"}])),
            ("defaultServiceTier", json!(true)),
        ] {
            let mut row = complete_model_row();
            row[field] = bad;
            assert!(
                parse_model_roster(&json!({"data":[row]})).is_err(),
                "{field}"
            );
        }
        let mut row = complete_model_row();
        row["model"] = json!("not/native");
        let roster = parse_model_roster(&json!({"data":[row]})).unwrap();
        assert!(roster.select_native("fixture-row-id", "medium").is_err());
    }
    #[test]
    fn usage_and_roster_exact_loopback_rpc() {
        use std::{net::TcpListener, thread};
        use tungstenite::handshake::server::{Request, Response};
        for (method, params, result, wrong_id) in [
            (
                "account/rateLimits/read",
                json!({}),
                json!({"rateLimits":{"primary":{"usedPercent":25}}}),
                false,
            ),
            (
                "model/list",
                json!({"includeHidden":true,"cursor":null,"limit":100}),
                json!({"data":[complete_model_row()],"nextCursor":"fixture-next"}),
                false,
            ),
            (
                "account/rateLimits/read",
                json!({}),
                json!({"rateLimits":{"primary":null}}),
                true,
            ),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let worker = thread::spawn(move || {
                let (tcp, _) = listener.accept().unwrap();
                tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut ws = tungstenite::accept_hdr_with_config(
                    tcp,
                    |_: &Request, mut response: Response| {
                        response.headers_mut().insert(
                            "sec-websocket-protocol",
                            "codex-app-server".parse().unwrap(),
                        );
                        Ok(response)
                    },
                    Some(crate::websocket::config()),
                )
                .unwrap();
                let init: Value =
                    serde_json::from_str(&ws.read().unwrap().into_text().unwrap()).unwrap();
                assert_eq!(init["id"], 1);
                assert_eq!(init["method"], "initialize");
                ws.send(tungstenite::Message::Text(
                    json!({"jsonrpc":"2.0","id":1,"result":{}})
                        .to_string()
                        .into(),
                ))
                .unwrap();
                let message: Value =
                    serde_json::from_str(&ws.read().unwrap().into_text().unwrap()).unwrap();
                assert_eq!(message, json!({"jsonrpc":"2.0","method":"initialized"}));
                let message: Value =
                    serde_json::from_str(&ws.read().unwrap().into_text().unwrap()).unwrap();
                assert_eq!(
                    message,
                    json!({"jsonrpc":"2.0","id":2,"method":method,"params":params})
                );
                ws.send(tungstenite::Message::Text(
                    json!({"jsonrpc":"2.0","method":"notice","params":{}})
                        .to_string()
                        .into(),
                ))
                .unwrap();
                ws.send(tungstenite::Message::Text(
                    json!({"jsonrpc":"2.0","id":if wrong_id {3} else {2},"result":result})
                        .to_string()
                        .into(),
                ))
                .unwrap();
                assert!(matches!(
                    ws.read(),
                    Ok(tungstenite::Message::Close(_)) | Err(_)
                ));
            });
            let socket =
                Socket::connect(Endpoint::dot_fixture(addr, "fixture-token"), None).unwrap();
            let mut rpc = Rpc::new(socket);
            let cancel = AtomicBool::new(false);
            if method == "model/list" {
                let roster = rpc.model_roster(&cancel).unwrap();
                assert_eq!(roster.models[0].id, "fixture-row-id");
                assert_eq!(
                    roster
                        .select_native("fixture-row-id", "ultra")
                        .unwrap()
                        .model,
                    "fixture-model-slug"
                );
                assert!(roster.more_available);
                assert!(roster.models[0].hidden);
            } else if wrong_id {
                assert!(matches!(rpc.rate_limits(&cancel), Err(Error::Conflict)));
            } else {
                assert_eq!(
                    rpc.rate_limits(&cancel)
                        .unwrap()
                        .primary
                        .unwrap()
                        .used_percent,
                    Some(25.0)
                );
            }
            drop(rpc);
            worker.join().unwrap();
        }
    }
    #[test]
    fn account_usage_workspace_and_cancellation_fail_closed() {
        let mut a =
            Account::new("fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        let adapter = Adapter::for_account(&a).unwrap();
        assert!(matches!(
            adapter.dot_rate_limits(&a, Some("fixture"), &AtomicBool::new(true)),
            Err(Error::Cancelled)
        ));
        a.set_dot_account_id("team-fixture").unwrap();
        assert!(matches!(
            adapter.dot_model_roster(&a, Some("fixture"), &AtomicBool::new(false)),
            Err(Error::Unsupported)
        ));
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
    #[test]
    fn authorized_memory_goal_restore_exact_loopback_and_no_retry() {
        use std::{net::TcpListener, thread};
        use tungstenite::handshake::server::{Request, Response};
        // Actual local RPC framing with the exact change produced by the
        // separate offline-plan then restore-review authorization. No
        // production endpoint, profile or credentials are used.
        for scenario in ["success", "stale", "lost-after-set", "wrong-readback"] {
            let authorized = crate::dot_memory_snapshot::authorized_restore_fixture();
            let (account, change, _generation) = authorized.into_goal_change();
            let before = change.before().clone();
            let desired = change.desired().unwrap().to_owned();
            assert_eq!(
                account.remote_profile.as_deref(),
                Some(before.profile.as_str())
            );
            assert_eq!(account.remote_room.as_deref(), Some(before.room.as_str()));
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
                let mut writes = 0;
                for step in 0..5 {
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
                                json!({"jsonrpc":"2.0","id":2,"method":"thread/goal/get","params":{"threadId":before.thread}})
                            );
                            json!({"jsonrpc":"2.0","id":2,"result":{"threadId":before.thread,"goal":if scenario=="stale"{Some("stale prior")}else{before.goal.as_deref()}}})
                        }
                        3 => {
                            assert_eq!(
                                data,
                                json!({"jsonrpc":"2.0","id":3,"method":"thread/goal/set","params":{"threadId":before.thread,"goal":desired}})
                            );
                            writes += 1;
                            if scenario == "lost-after-set" {
                                ws.close(None).ok();
                                break;
                            }
                            json!({"jsonrpc":"2.0","id":3,"result":{}})
                        }
                        4 => {
                            assert_eq!(
                                data,
                                json!({"jsonrpc":"2.0","id":4,"method":"thread/goal/get","params":{"threadId":before.thread}})
                            );
                            json!({"jsonrpc":"2.0","id":4,"result":{"threadId":before.thread,"goal":if scenario=="wrong-readback"{"other external goal"}else{desired.as_str()}}})
                        }
                        _ => unreachable!(),
                    };
                    ws.send(tungstenite::Message::Text(response.to_string().into()))
                        .unwrap();
                    if step == 2 && scenario == "stale" {
                        assert!(matches!(
                            ws.read(),
                            Ok(tungstenite::Message::Close(_)) | Err(_)
                        ));
                        break;
                    }
                }
                writes
            });
            let socket =
                Socket::connect(Endpoint::dot_fixture(addr, "synthetic-token"), None).unwrap();
            let result = Rpc::new(socket).change_goal(&change, &AtomicBool::new(false));
            if scenario == "success" {
                assert_eq!(result.unwrap().goal.as_deref(), change.desired());
            } else {
                assert!(result.is_err());
            }
            assert_eq!(
                worker.join().unwrap(),
                if scenario == "stale" { 0 } else { 1 }
            );
        }
    }
}

#[cfg(test)]
#[path = "dot_goal_audit_tests.rs"]
mod audit_tests;
