//! Provider adapters. Session secrets are passed only to the explicitly selected
//! endpoint; redirects and unsolicited retries are disabled. BotArk Dot room
//! protocol shape and Hermes/Gemini integration patterns adapted under MIT.
use crate::{Account, Delivery, Error, Id, MAX_TEXT, Message, Provider, Result, Role};
use reqwest::blocking::{Client, Response};
use serde_json::{Value, json};
use std::{
    io::Read,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use url::Url;
use uuid::Uuid;

const MAX_BODY: u64 = 8 * 1024 * 1024;
pub fn validate_endpoint(p: Provider, raw: &str) -> Result<Url> {
    let u = Url::parse(raw).map_err(|_| Error::Invalid("endpoint URL"))?;
    if !u.username().is_empty()
        || u.password().is_some()
        || u.query().is_some()
        || u.fragment().is_some()
        || u.host_str().is_none()
    {
        return Err(Error::Invalid(
            "endpoint must not contain credentials, query, or fragment",
        ));
    }
    let loopback = u
        .host_str()
        .is_some_and(|h| matches!(h, "127.0.0.1" | "[::1]" | "::1" | "localhost"));
    if u.scheme() != "https" && !(u.scheme() == "http" && loopback) {
        return Err(Error::Invalid("HTTPS or explicit loopback HTTP required"));
    }
    match p {
        Provider::Qwen
            if !matches!(
                u.as_str().trim_end_matches('/'),
                crate::regional::QWEN_CN | crate::regional::QWEN_INTL
            ) =>
        {
            return Err(Error::Invalid(
                "Qwen origin must be official China or international DashScope",
            ));
        }
        Provider::Doubao if u.as_str().trim_end_matches('/') != crate::regional::DOUBAO => {
            return Err(Error::Invalid("Doubao origin fixed to official Ark"));
        }
        Provider::GeminiWeb if u.as_str().trim_end_matches('/') != p.default_url() => {
            return Err(Error::Invalid("Gemini Web fixed origin"));
        }
        Provider::Antigravity if u.as_str().trim_end_matches('/') != p.default_url() => {
            return Err(Error::Invalid("Antigravity fixed API origin"));
        }
        Provider::Cue if u.as_str().trim_end_matches('/') != p.default_url() => {
            return Err(Error::Invalid("Cue origin fixed to Manus REST v2"));
        }
        Provider::Dot if u.as_str().trim_end_matches('/') != p.default_url() => {
            return Err(Error::Invalid("Dot origin fixed to chatgpt.com"));
        }
        Provider::GrokBot if u.as_str().trim_end_matches('/') != p.default_url() => {
            return Err(Error::Invalid("Grok Bot origin fixed to api2.cursor.sh"));
        }
        Provider::Hark if u.as_str().trim_end_matches('/') != p.default_url() => {
            return Err(Error::Invalid("Hark origin fixed to app.hark.com"));
        }
        Provider::GrokApi if u.as_str().trim_end_matches('/') != p.default_url() => {
            return Err(Error::Invalid("Grok origin fixed to api.x.ai"));
        }
        Provider::GeminiApi if u.as_str().trim_end_matches('/') != p.default_url() => {
            return Err(Error::Invalid("Gemini origin fixed to Google API"));
        }
        _ => {}
    }
    Ok(u)
}
/// Proxy routes are deliberately separate from endpoints and credentials.
pub fn validate_proxy(raw: &str) -> Result<Url> {
    if raw.len() > 512
        || raw.chars().any(|c| c.is_whitespace() || c.is_control())
        || raw.contains('\\')
        || raw.contains('@')
    {
        return Err(Error::Invalid(
            "proxy URL must not contain credentials or whitespace",
        ));
    }
    let u = Url::parse(raw).map_err(|_| Error::Invalid("proxy URL"))?;
    if !matches!(u.scheme(), "http" | "https" | "socks5" | "socks5h")
        || u.host_str().is_none()
        || u.port_or_known_default().is_none_or(|p| p == 0)
        || !u.username().is_empty()
        || u.password().is_some()
        || !matches!(u.path(), "" | "/")
        || u.query().is_some()
        || u.fragment().is_some()
    {
        return Err(Error::Invalid(
            "proxy requires HTTP(S) or SOCKS5(H) host and port, no path or credentials",
        ));
    }
    Ok(u)
}
pub(crate) fn path(base: &Url, segments: &[&str]) -> Result<Url> {
    let mut u = base.clone();
    {
        let mut p = u
            .path_segments_mut()
            .map_err(|_| Error::Invalid("endpoint path"))?;
        p.pop_if_empty();
        for s in segments {
            if s.is_empty()
                || s.len() > 512
                || s.chars().any(char::is_control)
                || matches!(*s, "." | "..")
            {
                return Err(Error::Invalid("path segment"));
            }
            p.push(s);
        }
    }
    Ok(u)
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteDot {
    pub id: String,
    pub name: String,
    pub room: String,
    pub primary: bool,
}
#[derive(Debug)]
pub enum SendOutcome {
    Reply(String),
    Accepted { remote_id: Option<String> },
}
/// One client per operation, no ambient browser cookies, no cross-account reuse.
/// Proxy environment is not inherited. An explicit proxy applies to every request,
/// with no direct fallback.
pub struct Adapter {
    pub(crate) client: Client,
    route: Option<Url>,
}
impl Adapter {
    pub fn new() -> Result<Self> {
        Self::with_route(None)
    }
    pub fn for_account(account: &Account) -> Result<Self> {
        account.validate()?;
        Self::with_route(account.proxy.as_deref().map(validate_proxy).transpose()?)
    }
    fn with_route(route: Option<Url>) -> Result<Self> {
        let mut builder = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(120))
            .user_agent(concat!("DotPool/", env!("CARGO_PKG_VERSION")));
        if let Some(proxy) = &route {
            builder = builder.proxy(
                reqwest::Proxy::all(proxy.as_str())
                    .map_err(|_| Error::Invalid("proxy configuration"))?,
            );
        }
        let client = builder.build().map_err(|_| Error::Transport)?;
        Ok(Self { client, route })
    }
    pub(crate) fn check_route(&self, account: &Account) -> Result<()> {
        if account.proxy.as_deref().map(validate_proxy).transpose()? != self.route {
            return Err(Error::Invalid("adapter does not match account proxy"));
        }
        Ok(())
    }
    pub(crate) fn checked(r: std::result::Result<Response, reqwest::Error>) -> Result<Response> {
        let res = r.map_err(|_| Error::Transport)?;
        if !res.status().is_success() {
            return Err(Error::Http(res.status().as_u16()));
        }
        if res.content_length().is_some_and(|n| n > MAX_BODY) {
            return Err(Error::Limit);
        }
        Ok(res)
    }
    pub(crate) fn json(r: Response) -> Result<Value> {
        let mut b = Vec::new();
        r.take(MAX_BODY + 1)
            .read_to_end(&mut b)
            .map_err(|_| Error::Transport)?;
        if b.len() as u64 > MAX_BODY {
            return Err(Error::Limit);
        }
        serde_json::from_slice(&b).map_err(|_| Error::Protocol)
    }
    pub(crate) fn cred<'a>(a: &Account, secret: Option<&'a str>) -> Result<&'a str> {
        if let Some(s) = secret.filter(|s| !s.trim().is_empty()) {
            if s.len() > 16384 || s.chars().any(char::is_control) {
                return Err(Error::Invalid("credential"));
            }
            if matches!(a.provider, Provider::Qwen | Provider::Doubao)
                && !s.bytes().all(|b| (0x21..=0x7e).contains(&b))
            {
                return Err(Error::Invalid("regional API key"));
            }
            Ok(s)
        } else if a.provider == Provider::Hermes && a.base_url.starts_with("http://127.0.0.1:") {
            Ok("")
        } else {
            Err(Error::MissingCredential)
        }
    }
    pub(crate) fn request(
        &self,
        a: &Account,
        secret: Option<&str>,
        url: Url,
        method: reqwest::Method,
        body: Option<Value>,
    ) -> Result<Response> {
        self.check_route(a)?;
        let key = Self::cred(a, secret)?;
        let mut req = self
            .client
            .request(method, url)
            .header("Accept", "application/json");
        if a.provider == Provider::GeminiApi {
            req = req.header("x-goog-api-key", key);
        } else if !key.is_empty() {
            req = req.bearer_auth(key);
        }
        if a.provider == Provider::Dot {
            req = req
                .header("Origin", "https://chatgpt.com")
                .header("Referer", "https://chatgpt.com/dots");
        }
        if let Some(body) = body {
            req = req.json(&body)
        }
        Self::checked(req.send())
    }
    pub fn dots(&self, a: &Account, secret: Option<&str>) -> Result<Vec<RemoteDot>> {
        if a.provider != Provider::Dot {
            return Err(Error::Unsupported);
        }
        let base = validate_endpoint(a.provider, &a.base_url)?;
        let mut u = path(&base, &["tbo"])?;
        u.query_pairs_mut().append_pair("limit", "25");
        let val = Self::json(self.request(a, secret, u, reqwest::Method::GET, None)?)?;
        let items = val
            .get("items")
            .and_then(Value::as_array)
            .ok_or(Error::Protocol)?;
        let mut out = vec![];
        for v in items.iter().take(25) {
            let id = v.get("id").and_then(Value::as_str).unwrap_or("");
            let room = v
                .get("messaging_room_id")
                .or_else(|| v.get("messagingRoomId"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if id.is_empty()
                || room.is_empty()
                || v.get("status").and_then(Value::as_str) == Some("deleting")
            {
                continue;
            }
            out.push(RemoteDot {
                id: id.into(),
                name: v
                    .get("display_name")
                    .and_then(Value::as_str)
                    .unwrap_or("Dot")
                    .into(),
                room: room.into(),
                primary: v
                    .get("is_primary")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            });
        }
        Ok(out)
    }
    pub fn dot_history(&self, a: &Account, secret: Option<&str>) -> Result<Vec<Message>> {
        if a.provider != Provider::Dot {
            return Err(Error::Unsupported);
        }
        let room = a
            .remote_room
            .as_deref()
            .ok_or(Error::Invalid("select a Dot room first"))?;
        let mut u = path(
            &validate_endpoint(a.provider, &a.base_url)?,
            &["messaging", "rooms", room, "messages"],
        )?;
        u.query_pairs_mut().append_pair("limit", "32");
        let v = Self::json(self.request(a, secret, u, reqwest::Method::GET, None)?)?;
        let items = v
            .get("items")
            .or_else(|| v.get("data"))
            .and_then(Value::as_array)
            .ok_or(Error::Protocol)?;
        let mut out = vec![];
        for v in items.iter().take(32) {
            if let Some(m) = normalize_dot(v, room) {
                out.push(m);
            }
        }
        // Calpico returns newest first; timestamps, when present, remain provider text
        // and are not treated as authorization or an idempotency key.
        out.reverse();
        Ok(out)
    }
    /// Incremental text reply. No retry or implicit downgrade after a request
    /// has been transmitted. Dot is asynchronous and returns delivery only.
    pub fn send_stream(
        &self,
        a: &Account,
        secret: Option<&str>,
        history: &[Message],
        request_id: Id,
        cancel: &AtomicBool,
        mut delta: impl FnMut(&str),
    ) -> Result<SendOutcome> {
        a.validate()?;
        if history
            .iter()
            .any(|m| m.id == request_id && m.image.is_some())
        {
            return Err(Error::Conflict);
        }
        if a.provider.asynchronous() {
            return self.send(a, secret, history, request_id, cancel);
        }
        if !a.provider.supported() {
            return Err(Error::Unsupported);
        }
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let mut base = validate_endpoint(a.provider, &a.base_url)?;
        let bounded = bounded_history(history)?;
        let (mut u, body) = if a.provider == Provider::GeminiApi {
            (
                path(
                    &base,
                    &["models", &format!("{}:streamGenerateContent", a.model)],
                )?,
                crate::generation::gemini_body(a, &bounded)?,
            )
        } else if matches!(a.provider, Provider::Qwen | Provider::Doubao) {
            (
                path(&base, &["chat", "completions"])?,
                crate::regional::chat_body(a, &bounded, true)?,
            )
        } else {
            if a.provider == Provider::Hermes && !base.path().trim_end_matches('/').ends_with("/v1")
            {
                base = path(&base, &["v1"])?;
            }
            (
                path(&base, &["chat", "completions"])?,
                crate::generation::openai_body(a, &bounded, true)?,
            )
        };
        if a.provider == Provider::GeminiApi {
            u.query_pairs_mut().append_pair("alt", "sse");
        }
        let mut response = self.request(a, secret, u, reqwest::Method::POST, Some(body))?;
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if !content_type.starts_with("text/event-stream") {
            return Err(Error::Protocol);
        }
        let mut parser = crate::sse::Parser::default();
        let mut all = String::new();
        let mut received = 0usize;
        let mut terminal = false;
        let mut buf = [0u8; 8192];
        loop {
            if cancel.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            let n = response.read(&mut buf).map_err(|_| Error::Transport)?;
            if n == 0 {
                for frame in parser.flush()? {
                    consume_frame(a.provider, frame, &mut all, &mut terminal, &mut delta)?;
                }
                break;
            }
            received = received.checked_add(n).ok_or(Error::Limit)?;
            if received > MAX_BODY as usize {
                return Err(Error::Limit);
            }
            for frame in parser.feed(&buf[..n])? {
                consume_frame(a.provider, frame, &mut all, &mut terminal, &mut delta)?;
            }
            if terminal {
                break;
            }
        }
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        if !terminal || all.trim().is_empty() {
            return Err(Error::Protocol);
        }
        Ok(SendOutcome::Reply(all))
    }
    /// Send exact approved, ephemeral pixels with the latest user message.
    /// Only the metadata persists; no retry or silent fallback to text.
    pub fn send_image(
        &self,
        a: &Account,
        secret: Option<&str>,
        history: &[Message],
        image: &crate::attachment::PreparedImage,
        approved_sha: &str,
        request_id: Id,
        cancel: &AtomicBool,
    ) -> Result<SendOutcome> {
        a.validate()?;
        image.confirm(approved_sha)?;
        if !crate::attachment::supported(a.provider) {
            return Err(Error::Unsupported);
        }
        let latest = history
            .last()
            .filter(|m| {
                m.id == request_id
                    && m.role == Role::User
                    && m.delivery == Delivery::Sending
                    && m.image.as_ref() == Some(image.receipt())
            })
            .ok_or(Error::Conflict)?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let base = validate_endpoint(a.provider, &a.base_url)?;
        let bounded = bounded_history(history)?;
        if bounded.last().map(|m| m.id) != Some(latest.id) {
            return Err(Error::Conflict);
        }
        let body = image.body(a, &bounded, approved_sha)?;
        let url = if a.provider == Provider::GeminiApi {
            path(&base, &["models", &format!("{}:generateContent", a.model)])?
        } else {
            path(&base, &["chat", "completions"])?
        };
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let v = Self::json(self.request(a, secret, url, reqwest::Method::POST, Some(body))?)?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        parse_text_reply(a.provider, &v)
    }
    pub fn send(
        &self,
        a: &Account,
        secret: Option<&str>,
        history: &[Message],
        request_id: Id,
        cancel: &AtomicBool,
    ) -> Result<SendOutcome> {
        a.validate()?;
        if history
            .iter()
            .any(|m| m.id == request_id && m.image.is_some())
        {
            return Err(Error::Conflict);
        }
        if !a.provider.supported() {
            return Err(Error::Unsupported);
        }
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let latest = history
            .iter()
            .rev()
            .find(|m| m.role == Role::User)
            .ok_or(Error::Invalid("empty prompt"))?;
        if latest.text.len() > MAX_TEXT {
            return Err(Error::Limit);
        }
        if a.provider == Provider::GeminiWeb {
            return self.gemweb_send(a, secret, &latest.text, request_id, cancel);
        }
        if a.provider == Provider::Antigravity {
            return self.agy_send(a, secret, &latest.text, request_id);
        }
        if a.provider == Provider::Orca {
            return self.orca_send(a, &latest.text, cancel);
        }
        if a.provider == Provider::Cue {
            return self.cue_send(a, secret, &latest.text);
        }
        if a.provider == Provider::DsBot {
            return self.ds_send(a, secret, &latest.text);
        }
        if a.provider == Provider::Hark {
            return self.hark_send(a, secret, &latest.text, request_id);
        }
        if a.provider == Provider::GrokBot {
            return self.grok_send(a, secret, &latest.text, request_id);
        }
        let base = validate_endpoint(a.provider, &a.base_url)?;
        if a.provider == Provider::Dot {
            let room = a
                .remote_room
                .as_deref()
                .ok_or(Error::Invalid("select a Dot room first"))?;
            let u = path(&base, &["messaging", "rooms", room, "messages"])?;
            let rid = request_id.to_string();
            let v=Self::json(self.request(a,secret,u,reqwest::Method::POST,Some(json!({"content":{"text":latest.text,"attachments":[]},"request_id":rid,"idempotency_token":rid})))?)?;
            return Ok(SendOutcome::Accepted {
                remote_id: v
                    .get("id")
                    .or_else(|| v.get("message_id"))
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            });
        }
        let bounded = bounded_history(history)?;
        let (u, body) = match a.provider {
            Provider::GeminiApi => {
                let route = format!("{}:generateContent", a.model);
                (
                    path(&base, &["models", &route])?,
                    crate::generation::gemini_body(a, &bounded)?,
                )
            }
            Provider::Qwen | Provider::Doubao => (
                path(&base, &["chat", "completions"])?,
                crate::regional::chat_body(a, &bounded, false)?,
            ),
            Provider::Hermes | Provider::OpenAiCompatible | Provider::GrokApi => {
                let mut root = base;
                if a.provider == Provider::Hermes
                    && !root.path().trim_end_matches('/').ends_with("/v1")
                {
                    root = path(&root, &["v1"])?;
                }
                (
                    path(&root, &["chat", "completions"])?,
                    crate::generation::openai_body(a, &bounded, false)?,
                )
            }
            _ => return Err(Error::Unsupported),
        };
        let v = Self::json(self.request(a, secret, u, reqwest::Method::POST, Some(body))?)?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        parse_text_reply(a.provider, &v)
    }
}
fn parse_text_reply(provider: Provider, v: &Value) -> Result<SendOutcome> {
    let text = if provider == Provider::GeminiApi {
        v.pointer("/candidates/0/content/parts")
            .and_then(Value::as_array)
            .map(|parts| {
                parts
                    .iter()
                    .filter_map(|p| p.get("text").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join("")
            })
            .unwrap_or_default()
    } else {
        v.pointer("/choices/0/message/content")
            .and_then(Value::as_str)
            .unwrap_or("")
            .into()
    };
    if text.trim().is_empty() {
        return Err(Error::Protocol);
    }
    if text.len() > MAX_TEXT {
        return Err(Error::Limit);
    }
    Ok(SendOutcome::Reply(text))
}
fn consume_frame(
    provider: Provider,
    frame: crate::sse::Frame,
    all: &mut String,
    terminal: &mut bool,
    delta: &mut impl FnMut(&str),
) -> Result<()> {
    if frame.data.trim().is_empty() {
        return Ok(());
    }
    if frame.data == "[DONE]" {
        *terminal = true;
        return Ok(());
    }
    if *terminal {
        return Err(Error::Protocol);
    }
    let v: Value = serde_json::from_str(&frame.data).map_err(|_| Error::Protocol)?;
    if frame.event == "error" || v.get("error").is_some() {
        return Err(Error::Protocol);
    }
    if provider == Provider::GeminiApi {
        if let Some(parts) = v
            .pointer("/candidates/0/content/parts")
            .and_then(Value::as_array)
        {
            for part in parts {
                if let Some(text) = part.get("text").and_then(Value::as_str) {
                    append_delta(all, text, delta)?
                }
            }
        }
        if v.pointer("/candidates/0/finishReason")
            .and_then(Value::as_str)
            .is_some_and(|s| s != "FINISH_REASON_UNSPECIFIED")
        {
            *terminal = true;
        }
    } else {
        if let Some(text) = v
            .pointer("/choices/0/delta/content")
            .and_then(Value::as_str)
        {
            append_delta(all, text, delta)?;
        }
        if v.pointer("/choices/0/finish_reason")
            .and_then(Value::as_str)
            .is_some()
        {
            *terminal = true;
        }
    }
    Ok(())
}
fn append_delta(all: &mut String, text: &str, delta: &mut impl FnMut(&str)) -> Result<()> {
    if all.len().saturating_add(text.len()) > MAX_TEXT {
        return Err(Error::Limit);
    }
    if !text.is_empty() {
        all.push_str(text);
        delta(text);
    }
    Ok(())
}
fn bounded_history(history: &[Message]) -> Result<Vec<&Message>> {
    let mut out = vec![];
    let mut total = 0;
    for m in history.iter().rev().take(128) {
        if matches!(
            m.delivery,
            Delivery::Failed | Delivery::Unknown | Delivery::Cancelled
        ) {
            continue;
        }
        total += m.text.len();
        if total > MAX_TEXT * 2 {
            break;
        }
        out.push(m);
    }
    out.reverse();
    if !out.iter().any(|m| m.role == Role::User) {
        Err(Error::Invalid("empty context"))
    } else {
        Ok(out)
    }
}
fn normalize_dot(v: &Value, room: &str) -> Option<Message> {
    let id = v.get("id").or_else(|| v.get("message_id"))?.as_str()?;
    if id.is_empty() || id.len() > 512 {
        return None;
    }
    if v.get("room_id")
        .and_then(Value::as_str)
        .is_some_and(|r| r != room)
    {
        return None;
    }
    let text = v
        .pointer("/content/text")
        .or_else(|| v.get("text"))?
        .as_str()?;
    if text.trim().is_empty() || text.len() > MAX_TEXT {
        return None;
    }
    let actor = v.get("author").and_then(Value::as_str).unwrap_or("");
    let account_user = v
        .get("account_user_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    let role = if account_user.starts_with("calpico-member-")
        || v.get("role").and_then(Value::as_str) == Some("assistant")
        || matches!(actor, "aeon" | "assistant" | "bot")
    {
        Role::Assistant
    } else if actor == "user"
        || v.get("role").and_then(Value::as_str) == Some("user")
        || !account_user.is_empty()
    {
        Role::User
    } else {
        return None;
    };
    let mut m = Message::new(role, text.into(), None, Delivery::Accepted).ok()?;
    m.id = Uuid::new_v4();
    m.remote_id = Some(id.into());
    Some(m)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn endpoint_security() {
        assert!(validate_endpoint(Provider::Dot, "https://evil.invalid/backend-api").is_err());
        assert!(validate_endpoint(Provider::Hermes, "http://example.com").is_err());
        assert!(validate_endpoint(Provider::Hermes, "https://a:b@localhost").is_err());
        assert!(validate_endpoint(Provider::Hermes, "http://127.0.0.1:8642").is_ok());
        assert!(
            validate_endpoint(
                Provider::GeminiApi,
                "https://generativelanguage.googleapis.com/v1beta"
            )
            .is_ok()
        );
    }
    #[test]
    fn normalized_dot_filters_other_room_and_unknown_actor() {
        let x = json!({"id":"m","room_id":"r","author":"aeon","content":{"text":"hello"}});
        assert_eq!(normalize_dot(&x, "r").unwrap().role, Role::Assistant);
        assert!(normalize_dot(&x, "else").is_none());
    }
    #[test]
    fn openai_compatible_real_loopback_fixture() {
        use std::{
            io::{BufRead, BufReader, Write},
            net::TcpListener,
            thread,
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let worker = thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut hdr = vec![];
            let mut read = BufReader::new(s.try_clone().unwrap());
            loop {
                let mut line = String::new();
                read.read_line(&mut line).unwrap();
                if line == "\r\n" {
                    break;
                }
                if line.is_empty() {
                    panic!("unexpected EOF")
                }
                hdr.push(line);
            }
            assert!(hdr[0].starts_with("POST /v1/chat/completions "));
            assert!(hdr.iter().any(|l| {
                l.to_ascii_lowercase()
                    .contains("authorization: bearer mock-key")
            }));
            let n = hdr
                .iter()
                .find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .map(|v| v.trim().parse::<usize>().unwrap())
                })
                .unwrap();
            let mut b = vec![0; n];
            read.read_exact(&mut b).unwrap();
            let v: Value = serde_json::from_slice(&b).unwrap();
            assert_eq!(v["messages"][0]["content"], "hello");
            let body = r#"{"choices":[{"message":{"content":"fixture answer"}}]}"#;
            write!(s,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
        });
        let a = Account::new(
            "mock",
            Provider::OpenAiCompatible,
            &format!("http://{addr}/v1"),
            "test",
        )
        .unwrap();
        let m = Message::new(Role::User, "hello".into(), None, Delivery::Pending).unwrap();
        let got = Adapter::new()
            .unwrap()
            .send(
                &a,
                Some("mock-key"),
                &[m],
                Uuid::new_v4(),
                &AtomicBool::new(false),
            )
            .unwrap();
        assert!(matches!(got,SendOutcome::Reply(s) if s=="fixture answer"));
        worker.join().unwrap();
    }

    #[test]
    fn account_proxy_routes_and_refuses_mismatch() {
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;
        use std::thread;
        let proxy = TcpListener::bind("127.0.0.1:0").unwrap();
        let destination = TcpListener::bind("127.0.0.1:0").unwrap();
        destination.set_nonblocking(true).unwrap();
        let endpoint = format!("http://{}/v1", destination.local_addr().unwrap());
        let mut account = Account::new(
            "proxy fixture",
            Provider::OpenAiCompatible,
            &endpoint,
            "mock",
        )
        .unwrap();
        account
            .set_proxy(&format!("http://{}", proxy.local_addr().unwrap()))
            .unwrap();
        let message =
            Message::new(Role::User, "route test".into(), None, Delivery::Pending).unwrap();
        let send = |adapter: &Adapter, a: &Account| {
            adapter.send(
                a,
                Some("fixture-key"),
                std::slice::from_ref(&message),
                Uuid::new_v4(),
                &AtomicBool::new(false),
            )
        };
        assert!(matches!(
            send(&Adapter::new().unwrap(), &account),
            Err(Error::Invalid(_))
        ));
        assert!(destination.accept().is_err());
        let route = Adapter::for_account(&account).unwrap();
        let direct = Account::new("direct", Provider::OpenAiCompatible, &endpoint, "mock").unwrap();
        assert!(matches!(send(&route, &direct), Err(Error::Invalid(_))));
        let expected = format!("POST {endpoint}/chat/completions HTTP/1.1");
        proxy.set_nonblocking(true).unwrap();
        let worker = thread::spawn(move || {
            let start = std::time::Instant::now();
            let mut socket = loop {
                match proxy.accept() {
                    Ok((socket, _)) => break socket,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && start.elapsed() < Duration::from_secs(5) =>
                    {
                        thread::sleep(Duration::from_millis(10))
                    }
                    Err(e) => panic!("proxy not reached: {e}"),
                }
            };
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(&mut socket);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert_eq!(line.trim_end(), expected);
            let mut content_length = 0;
            loop {
                line.clear();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" {
                    break;
                }
                assert!(!line.is_empty());
                if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    content_length = n.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; content_length];
            reader.read_exact(&mut body).unwrap();
            assert_eq!(
                serde_json::from_slice::<Value>(&body).unwrap()["messages"][0]["content"],
                "route test"
            );
            let result = r#"{"choices":[{"message":{"content":"proxy answer"}}]}"#;
            write!(socket, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", result.len(), result).unwrap();
        });
        let result = send(&route, &account).unwrap();
        assert!(matches!(result, SendOutcome::Reply(ref t) if t == "proxy answer"));
        worker.join().unwrap();
        assert!(destination.accept().is_err());
        // Closed proxy is a transport error, never a direct request.
        assert!(matches!(send(&route, &account), Err(Error::Transport)));
        assert!(destination.accept().is_err());
    }

    #[test]
    fn proxy_configuration_is_credential_free_and_backward_compatible() {
        for raw in [
            "http://name:password@host:80",
            "http://host/path",
            "socks5://host",
            "http://host:0",
            "ftp://host:1",
            "http://host?token=abc",
            "http://host#fragment",
            "http://host\t:80",
        ] {
            assert!(validate_proxy(raw).is_err(), "{raw}");
        }
        for raw in [
            "http://localhost:3128",
            "https://proxy.example:443",
            "socks5://127.0.0.1:1080",
            "socks5h://[::1]:1080",
        ] {
            assert!(validate_proxy(raw).is_ok(), "{raw}");
        }
        let mut account = Account::new(
            "legacy",
            Provider::Hermes,
            Provider::Hermes.default_url(),
            "hermes",
        )
        .unwrap();
        let original = serde_json::to_value(&account).unwrap();
        assert!(original.get("proxy").is_none());
        assert!(
            serde_json::from_value::<Account>(original)
                .unwrap()
                .proxy
                .is_none()
        );
        account.set_proxy("socks5h://127.0.0.1:1080").unwrap();
        let before = account.proxy.clone();
        assert!(account.set_proxy("https://user:secret@host").is_err());
        assert_eq!(account.proxy, before);
        account.set_proxy("").unwrap();
        assert!(account.proxy.is_none());
    }

    #[test]
    fn stream_frame_requires_terminal_and_handles_text() {
        let mut all = String::new();
        let mut terminal = false;
        let mut seen = vec![];
        let mut capture = |s: &str| seen.push(s.to_string());
        for data in [
            r#"{"choices":[{"delta":{"content":"one "},"finish_reason":null}]}"#,
            r#"{"choices":[{"delta":{"content":"two"},"finish_reason":"stop"}]}"#,
        ] {
            consume_frame(
                Provider::OpenAiCompatible,
                crate::sse::Frame {
                    event: "message".into(),
                    data: data.into(),
                },
                &mut all,
                &mut terminal,
                &mut capture,
            )
            .unwrap();
        }
        assert_eq!(all, "one two");
        assert!(terminal);
        assert_eq!(seen, ["one ", "two"]);
    }
}
