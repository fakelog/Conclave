//! Provider adapters. Session secrets are passed only to the explicitly selected
//! endpoint; redirects and unsolicited retries are disabled. BotArk Dot room
//! protocol shape and Hermes/Gemini integration patterns adapted under MIT.
use crate::{Account, Delivery, Error, Id, MAX_TEXT, Message, Provider, Result, Role};
use reqwest::blocking::{Client, Response};
use serde_json::Value;
#[cfg(test)]
use serde_json::json;
use std::{
    io::Read,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use url::Url;
#[cfg(test)]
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
pub use crate::dot::Profile as RemoteDot;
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
        Self::with_route_policy(
            account.proxy.as_deref().map(validate_proxy).transpose()?,
            account.provider == Provider::Dot,
        )
    }
    pub(crate) fn for_option_selection(account: &Account) -> Result<Self> {
        account.validate()?;
        if account.provider != Provider::Dot {
            return Err(Error::Conflict);
        }
        Self::with_route_policy(
            account.proxy.as_deref().map(validate_proxy).transpose()?,
            true,
        )
    }
    fn with_route(route: Option<Url>) -> Result<Self> {
        Self::with_route_policy(route, false)
    }
    fn with_route_policy(route: Option<Url>, one_shot: bool) -> Result<Self> {
        let mut builder = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(120))
            .user_agent(concat!("Conclave/", env!("CARGO_PKG_VERSION")));
        if one_shot {
            // All typed Dot clients explicitly disable reqwest retries.
            // The pinned default protocol-NACK policy has no HTTP/2 or
            // HTTP/3 feature today; do not rely on that feature combination
            // for the one-attempt contract if dependencies change.
            builder = builder.retry(reqwest::retry::never());
        }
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
    /// Known first-party Dot HTTP only. The expected-account header is the
    /// same explicit local workspace, not a JWT-derived guess or identity proof.
    pub(crate) fn dot_workspace_headers(
        mut req: reqwest::blocking::RequestBuilder,
        a: &Account,
    ) -> reqwest::blocking::RequestBuilder {
        if let Some(id) = &a.dot_account_id {
            req = req
                .header("chatgpt-account-id", id)
                .header("x-openai-expected-account-id", id);
        }
        req
    }
    /// Redacted first-party HTTP status classification, also used by the
    /// typed Dot WebSocket upgrade. No response body or URL is consulted.
    pub(crate) fn dot_http_failure(status: u16, headers: &reqwest::header::HeaderMap) -> Error {
        if status == 403 {
            let all = headers.get_all("cf-mitigated");
            let mut fields = all.iter();
            if fields.next().is_some_and(|v| v.as_bytes() == b"challenge")
                && fields.next().is_none()
            {
                return Error::DotChallenge;
            }
        }
        Error::Http(status)
    }
    pub(crate) fn dot_status(res: &Response) -> Result<()> {
        if res.status().is_success() {
            return Ok(());
        }
        Err(Self::dot_http_failure(res.status().as_u16(), res.headers()))
    }
    pub(crate) fn checked_dot(
        r: std::result::Result<Response, reqwest::Error>,
    ) -> Result<Response> {
        let response = r.map_err(|_| Error::Transport)?;
        Self::dot_status(&response)?;
        Self::checked(Ok(response))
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
        // A workspace can be explicitly configured after credential import.
        // Apply the same local mismatch fence before any generic Dot HTTP
        // request; hints never choose a workspace or prove authentication.
        if a.provider == Provider::Dot && a.dot_account_id.is_some() {
            crate::dot_room_proof::check_account_hint(a, key)?;
        }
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
            req = Self::dot_workspace_headers(req, a);
        }
        if let Some(body) = body {
            req = req.json(&body)
        }
        if a.provider == Provider::Dot {
            Self::checked_dot(req.send())
        } else {
            Self::checked(req.send())
        }
    }
    pub fn dots(&self, a: &Account, secret: Option<&str>) -> Result<Vec<RemoteDot>> {
        self.dot_profiles(a, secret)
    }
    pub fn dot_history(&self, a: &Account, secret: Option<&str>) -> Result<Vec<Message>> {
        Ok(self
            .dot_history_page(a, secret, None, 32)?
            .messages()
            .to_vec())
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
        if history.iter().any(|m| {
            m.id == request_id
                && (m.image.is_some()
                    || m.dot_image_approval.is_some()
                    || m.dot_file_upload.is_some()
                    || m.dot_reply_send.is_some())
        }) {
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
        image: crate::attachment::ApprovedImage<'_>,
        request_id: Id,
        cancel: &AtomicBool,
    ) -> Result<SendOutcome> {
        a.validate()?;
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
        if latest.dot_file_upload.is_some()
            || latest.dot_reply_send.is_some()
            || (a.provider != Provider::Dot && latest.dot_image_approval.is_some())
        {
            return Err(Error::Conflict);
        }
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        if a.provider == Provider::Dot {
            return self.dot_send_image(a, secret, latest, image, cancel);
        }
        let base = validate_endpoint(a.provider, &a.base_url)?;
        let bounded = bounded_history(history)?;
        if bounded.last().map(|m| m.id) != Some(latest.id) {
            return Err(Error::Conflict);
        }
        let body = image.body(a, &bounded)?;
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
        if history.iter().any(|m| {
            m.id == request_id
                && (m.image.is_some()
                    || m.dot_image_approval.is_some()
                    || m.dot_file_upload.is_some()
                    || m.dot_reply_send.is_some())
        }) {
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
            return self.dot_send_text(a, secret, latest, request_id, cancel);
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
#[cfg(test)]
mod tests {
    #[test]
    fn typed_dot_clients_one_local_attempt_for_challenge_and_ordinary_403() {
        use std::{
            io::{BufRead, BufReader, Read, Write},
            net::TcpListener,
            thread,
            time::Instant,
        };
        for dedicated in [false, true] {
            for marker in [false, true] {
                let listener = TcpListener::bind("127.0.0.1:0").unwrap();
                listener.set_nonblocking(true).unwrap();
                let local = listener.local_addr().unwrap();
                let server = listener.try_clone().unwrap();
                let task = thread::spawn(move || {
                    let start = Instant::now();
                    let (mut stream, _) = loop {
                        match server.accept() {
                            Ok(stream) => break stream,
                            Err(e)
                                if e.kind() == std::io::ErrorKind::WouldBlock
                                    && start.elapsed() < Duration::from_secs(5) =>
                            {
                                thread::sleep(Duration::from_millis(5));
                            }
                            Err(e) => panic!("local fixture accept failed: {e}"),
                        }
                    };
                    stream
                        .set_read_timeout(Some(Duration::from_secs(5)))
                        .unwrap();
                    let mut reader = BufReader::new(&mut stream);
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    assert_eq!(line, "POST /local-fixture HTTP/1.1\r\n");
                    let mut len = None;
                    loop {
                        line.clear();
                        assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                        if line == "\r\n" {
                            break;
                        }
                        if let Some(value) =
                            line.to_ascii_lowercase().strip_prefix("content-length:")
                        {
                            len = Some(value.trim().parse::<usize>().unwrap());
                        }
                    }
                    assert_eq!(len, Some(7));
                    let mut body = [0; 7];
                    reader.read_exact(&mut body).unwrap();
                    assert_eq!(&body, b"fixture");
                    drop(reader);
                    let field = if marker {
                        "cf-mitigated: challenge\r\n"
                    } else {
                        ""
                    };
                    write!(stream,"HTTP/1.1 403 Forbidden\r\n{field}Content-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                });
                let account = Account::new(
                    "synthetic Dot fixture",
                    Provider::Dot,
                    Provider::Dot.default_url(),
                    "",
                )
                .unwrap();
                let adapter = if dedicated {
                    Adapter::for_option_selection(&account)
                } else {
                    Adapter::for_account(&account)
                }
                .unwrap();
                // Exercise the actual constructed client directly against a
                // local fixture. Never alter the fixed Dot route or send a
                // credential. Current reqwest feature set has no HTTP/2 or
                // HTTP/3 NACK to synthesize; this confirms one local attempt
                // and the classification, not a reproduced removed replay.
                let response = adapter
                    .client
                    .post(format!("http://{local}/local-fixture"))
                    .body("fixture")
                    .send()
                    .unwrap();
                assert!(matches!(
                    (marker, Adapter::dot_status(&response)),
                    (true, Err(Error::DotChallenge)) | (false, Err(Error::Http(403)))
                ));
                task.join().unwrap();
                assert_eq!(
                    listener.accept().unwrap_err().kind(),
                    std::io::ErrorKind::WouldBlock
                );
            }
        }
    }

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
        assert_eq!(
            crate::dot::normalize_message(&x, "r").unwrap().role,
            Role::Assistant
        );
        assert!(crate::dot::normalize_message(&x, "else").is_none());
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

#[cfg(test)]
mod dot_diagnostics_tests {
    use super::*;
    use crate::HttpFailureClass::*;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        thread,
        time::Duration,
    };

    #[test]
    fn dot_http_status_classes_redaction_and_explicit_workspace() {
        for (status, fields, workspace, expected) in [
            (401, "", Some("workspace-fixture"), AuthenticationRejected),
            (403, "", Some("workspace-fixture"), AccessDenied),
            (
                403,
                "cf-mitigated: challenge\r\n",
                Some("workspace-fixture"),
                ChallengeBlocked,
            ),
            (403, "cf-mitigated: other\r\n", None, AccessDenied),
            (
                403,
                "cf-mitigated: challenge\r\ncf-mitigated: other\r\n",
                None,
                AccessDenied,
            ),
            (429, "Retry-After: 10\r\n", None, RateLimited),
            (503, "", Some("workspace-fixture"), ServerError),
            (404, "", None, Other),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = Url::parse(&format!(
                "http://{}/backend-api/fixture",
                listener.local_addr().unwrap()
            ))
            .unwrap();
            let worker = thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut reader = BufReader::new(&mut stream);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                assert_eq!(line, "GET /backend-api/fixture HTTP/1.1\r\n");
                let mut seen_scope = false;
                let mut seen_expected = false;
                loop {
                    line.clear();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" {
                        break;
                    }
                    assert!(!line.is_empty());
                    let lower = line.to_ascii_lowercase();
                    if lower.starts_with("chatgpt-account-id:") {
                        assert_eq!(
                            line.trim().split_once(':').unwrap().1.trim(),
                            workspace.unwrap()
                        );
                        seen_scope = true;
                    }
                    if lower.starts_with("x-openai-expected-account-id:") {
                        assert_eq!(
                            line.trim().split_once(':').unwrap().1.trim(),
                            workspace.unwrap()
                        );
                        seen_expected = true;
                    }
                }
                assert_eq!(seen_scope, workspace.is_some());
                assert_eq!(seen_expected, workspace.is_some());
                let body = "untrusted-private-response-token-cookie-url";
                write!(stream,"HTTP/1.1 {status} fixture\r\n{fields}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
                listener.set_nonblocking(true).unwrap();
                thread::sleep(Duration::from_millis(40));
                assert!(listener.accept().is_err(), "unexpected retry");
            });
            let mut a =
                Account::new("fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            if let Some(workspace) = workspace {
                a.set_dot_account_id(workspace).unwrap();
            }
            let adapter = Adapter::for_account(&a).unwrap();
            let error = adapter
                .request(
                    &a,
                    Some("synthetic-bearer"),
                    url,
                    reqwest::Method::GET,
                    None,
                )
                .unwrap_err();
            assert_eq!(error.http_status(), Some(status));
            assert_eq!(error.http_failure_class(), Some(expected));
            let message = format!("{error} {error:?}");
            assert!(
                !message.contains("synthetic-bearer")
                    && !message.contains("untrusted-private")
                    && !message.contains("workspace-fixture")
            );
            if expected == ChallengeBlocked {
                assert!(matches!(error, Error::DotChallenge));
            } else {
                assert!(matches!(error,Error::Http(s) if s==status));
            }
            worker.join().unwrap();
        }
    }
}
