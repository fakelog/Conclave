//! Bounded WebSocket client shared by native provider transports.
//! Uses Tungstenite + rustls with ordinary native root verification. The
//! endpoint capability is a closed allowlist, not an arbitrary user URL.
//! Direct TCP only: explicit proxy configurations fail closed until tunneling
//! is implemented, never silently connecting without the requested proxy.
//! No redirects, browser fingerprint emulation or automatic reconnect.
use crate::{Error, Result};
use std::{
    net::{TcpStream, ToSocketAddrs},
    time::{Duration, Instant},
};
use tungstenite::{
    Message, WebSocket, client::IntoClientRequest, protocol::WebSocketConfig,
    stream::MaybeTlsStream,
};
use url::Url;
use zeroize::Zeroizing;

const MAX_MESSAGE: usize = 2 * 1024 * 1024;
const MAX_FRAME: usize = 2 * 1024 * 1024;
const CONNECT: Duration = Duration::from_secs(8);
const IO: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, PartialEq, Eq)]
enum EndpointFamily {
    Dot,
    Other,
}

pub struct Endpoint {
    family: EndpointFamily,
    url: Url,
    origin: Option<&'static str>,
    protocols: Option<Zeroizing<String>>,
}
impl Endpoint {
    /// Slack-issued Socket Mode URL. Caller must obtain it through the
    /// authenticated fixed-origin Slack apps.connections.open call.
    pub fn slack_socket(raw: &str) -> Result<Self> {
        if raw.len() > 4096 {
            return Err(Error::Limit);
        }
        let u = Url::parse(raw).map_err(|_| Error::Invalid("Slack Socket Mode URL"))?;
        if u.scheme() != "wss"
            || !matches!(
                u.host_str(),
                Some("wss-primary.slack.com" | "wss-backup.slack.com")
            )
            || u.port_or_known_default() != Some(443)
            || !matches!(u.path(), "/link" | "/link/")
            || !u.username().is_empty()
            || u.password().is_some()
            || u.fragment().is_some()
        {
            return Err(Error::Invalid("Slack gateway origin"));
        }
        let tickets = u
            .query_pairs()
            .filter(|(k, v)| k == "ticket" && !v.is_empty())
            .count();
        if tickets != 1 {
            return Err(Error::Invalid("Slack gateway ticket"));
        }
        Ok(Self {
            family: EndpointFamily::Other,
            url: u,
            origin: None,
            protocols: None,
        })
    }
    /// Explicit, manually supplied authorized Muse lease/token values.
    /// This is not connected to the app until real attestation verification
    /// is supplied. No lease or token retrieval here.
    pub fn muse_gateway(vm_id: &str, auth_token: &str, notary: Option<&str>) -> Result<Self> {
        if vm_id.is_empty()
            || vm_id.len() > 64
            || !vm_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || auth_token.is_empty()
            || auth_token.len() > 8192
            || auth_token.chars().any(char::is_control)
            || notary.is_some_and(|s| {
                s.is_empty()
                    || s.len() > 8192
                    || s.chars().any(char::is_control)
                    || s.starts_with("delegation.")
            })
        {
            return Err(Error::Invalid("Muse gateway credentials"));
        }
        let mut u = Url::parse("wss://hatch.metaaivm.com/v1/noise").map_err(|_| Error::Protocol)?;
        {
            let mut query = u.query_pairs_mut();
            query
                .append_pair("vm_id", vm_id)
                .append_pair("auth_token", auth_token);
            if let Some(token) = notary {
                query.append_pair("notary_token", token);
            }
            // The app_id is the upstream wire protocol namespace, not a
            // credential or browser/user-agent impersonation.
            query
                .append_pair("app_id", "hatch-web")
                .append_pair("request_id", &uuid::Uuid::new_v4().to_string());
        }
        Ok(Self {
            family: EndpointFamily::Other,
            url: u,
            origin: Some("https://muse.ai"),
            protocols: None,
        })
    }
    /// Fixed Dot/Codex application protocol. The bearer is supplied explicitly
    /// by the caller; no login, refresh, browser cookie or hidden key lookup.
    pub(crate) fn dot_app_server(token: &str) -> Result<Self> {
        if token.is_empty()
            || token.len() > 16384
            || !token.bytes().all(|b| {
                b.is_ascii_alphanumeric()
                    || matches!(
                        b,
                        b'!' | b'#'
                            | b'$'
                            | b'%'
                            | b'&'
                            | b'\''
                            | b'*'
                            | b'+'
                            | b'-'
                            | b'.'
                            | b'^'
                            | b'_'
                            | b'`'
                            | b'|'
                            | b'~'
                    )
            })
        {
            return Err(Error::Invalid("Dot WebSocket bearer"));
        }
        Ok(Self {
            family: EndpointFamily::Dot,
            url: Url::parse("wss://codex-cloud-backend.chatgpt.com/")
                .map_err(|_| Error::Protocol)?,
            origin: Some("https://chatgpt.com"),
            protocols: Some(Zeroizing::new(format!(
                "codex-app-server, codex-client.browser, openai-bearer.{token}"
            ))),
        })
    }
    /// Discovery-issued Celsius endpoint only. BotArk DotAdapter documents
    /// wss://ws.chatgpt.com/p20/ws/user/... and dotClient.test.ts fixes that
    /// host. No bearer, cookies, or subprotocol credentials are forwarded.
    pub(crate) fn dot_celsius(raw: &str) -> Result<Self> {
        if raw.len() > 4096 || raw.chars().any(char::is_control) {
            return Err(Error::Limit);
        }
        let u = Url::parse(raw).map_err(|_| Error::Protocol)?;
        if u.scheme() != "wss"
            || u.host_str() != Some("ws.chatgpt.com")
            || u.port_or_known_default() != Some(443)
            || !u
                .path()
                .strip_prefix("/p20/ws/user/")
                .is_some_and(|s| !s.is_empty())
            || !u.username().is_empty()
            || u.password().is_some()
            || u.fragment().is_some()
        {
            return Err(Error::Protocol);
        }
        Ok(Self {
            family: EndpointFamily::Dot,
            url: u,
            origin: Some("https://chatgpt.com"),
            protocols: None,
        })
    }
    #[cfg(test)]
    pub(crate) fn celsius_fixture(addr: std::net::SocketAddr) -> Self {
        assert!(addr.ip().is_loopback());
        Self {
            family: EndpointFamily::Dot,
            url: Url::parse(&format!("ws://{addr}/p20/ws/user/fixture")).unwrap(),
            origin: Some("https://chatgpt.com"),
            protocols: None,
        }
    }
    #[cfg(test)]
    pub(crate) fn dot_fixture(addr: std::net::SocketAddr, token: &str) -> Self {
        assert!(addr.ip().is_loopback());
        let mut e = Self::dot_app_server(token).unwrap();
        e.url = Url::parse(&format!("ws://{addr}/fixture")).unwrap();
        e
    }
    #[cfg(test)]
    pub(crate) fn loopback(addr: std::net::SocketAddr) -> Self {
        assert!(addr.ip().is_loopback());
        Self {
            family: EndpointFamily::Other,
            url: Url::parse(&format!("ws://{addr}/fixture")).unwrap(),
            origin: None,
            protocols: None,
        }
    }
}
pub struct Socket {
    inner: WebSocket<MaybeTlsStream<TcpStream>>,
    closed: bool,
}
#[derive(Debug, PartialEq, Eq)]
pub enum Incoming {
    Text(String),
    Binary(Vec<u8>),
    Idle,
    Closed,
}
pub(crate) fn config() -> WebSocketConfig {
    WebSocketConfig::default()
        .read_buffer_size(16 * 1024)
        .write_buffer_size(16 * 1024)
        .max_write_buffer_size(MAX_MESSAGE + 64 * 1024)
        .max_message_size(Some(MAX_MESSAGE))
        .max_frame_size(Some(MAX_FRAME))
}
fn socket(endpoint: &Endpoint) -> Result<TcpStream> {
    let host = endpoint
        .url
        .host_str()
        .ok_or(Error::Invalid("gateway host"))?;
    let port = endpoint
        .url
        .port_or_known_default()
        .ok_or(Error::Invalid("gateway port"))?;
    let start = Instant::now();
    for address in (host, port)
        .to_socket_addrs()
        .map_err(|_| Error::Transport)?
        .take(8)
    {
        let Some(remaining) = CONNECT.checked_sub(start.elapsed()) else {
            break;
        };
        if let Ok(stream) =
            TcpStream::connect_timeout(&address, remaining.min(Duration::from_secs(3)))
        {
            stream
                .set_read_timeout(Some(IO))
                .map_err(|_| Error::Transport)?;
            stream
                .set_write_timeout(Some(IO))
                .map_err(|_| Error::Transport)?;
            return Ok(stream);
        }
    }
    Err(Error::Transport)
}
fn upgrade_failure(family: EndpointFamily, error: tungstenite::Error) -> Error {
    // Only the fixed first-party Dot endpoint capabilities can report a
    // provider challenge. Discard the raw upgrade error and its response
    // body/URL/headers; never log it, reconnect, or follow a Location.
    if family == EndpointFamily::Dot
        && let tungstenite::Error::Http(response) = error
        && (300..=599).contains(&response.status().as_u16())
    {
        return crate::Adapter::dot_http_failure(response.status().as_u16(), response.headers());
    }
    Error::Transport
}

impl Socket {
    pub fn connect(endpoint: Endpoint, explicit_proxy: Option<&str>) -> Result<Self> {
        if explicit_proxy.is_some() {
            return Err(Error::Unsupported);
        }
        let stream = socket(&endpoint)?;
        let text = Zeroizing::new(endpoint.url.as_str().to_owned());
        let mut request = text
            .as_str()
            .into_client_request()
            .map_err(|_| Error::Protocol)?;
        if let Some(origin) = endpoint.origin {
            request
                .headers_mut()
                .insert("Origin", origin.parse().map_err(|_| Error::Protocol)?);
        }
        request.headers_mut().insert(
            "User-Agent",
            "Conclave".parse().map_err(|_| Error::Protocol)?,
        );
        if let Some(protocols) = &endpoint.protocols {
            let mut header =
                tungstenite::http::HeaderValue::from_str(protocols).map_err(|_| Error::Protocol)?;
            header.set_sensitive(true);
            request
                .headers_mut()
                .insert("Sec-WebSocket-Protocol", header);
        }
        // client_tls_with_config performs exactly this one upgrade, without
        // following a redirect. Rustls validates the real server's TLS name.
        let (inner, response) =
            tungstenite::client_tls_with_config(request, stream, Some(config()), None).map_err(
                |error| match error {
                    tungstenite::HandshakeError::Failure(error) => {
                        upgrade_failure(endpoint.family, error)
                    }
                    tungstenite::HandshakeError::Interrupted(_) => Error::Transport,
                },
            )?;
        if endpoint.protocols.is_some()
            && !response
                .headers()
                .get("Sec-WebSocket-Protocol")
                .and_then(|h| h.to_str().ok())
                .is_some_and(|p| matches!(p, "codex-app-server" | "codex-client.browser"))
        {
            return Err(Error::Protocol);
        }
        Ok(Self {
            inner,
            closed: false,
        })
    }
    pub fn read(&mut self) -> Result<Incoming> {
        if self.closed {
            return Ok(Incoming::Closed);
        }
        let deadline = Instant::now() + IO;
        loop {
            if Instant::now() >= deadline {
                return Ok(Incoming::Idle);
            }
            match self.inner.read() {
                Ok(Message::Text(text)) => return Ok(Incoming::Text(text.to_string())),
                Ok(Message::Binary(bytes)) => return Ok(Incoming::Binary(bytes.to_vec())),
                Ok(Message::Close(_)) => {
                    self.closed = true;
                    let _ = self.inner.flush();
                    return Ok(Incoming::Closed);
                }
                Ok(Message::Ping(_)) | Ok(Message::Pong(_)) => {
                    self.inner.flush().map_err(|_| Error::Transport)?;
                }
                Ok(_) => {
                    self.closed = true;
                    return Err(Error::Protocol);
                }
                Err(tungstenite::Error::Io(e))
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    return Ok(Incoming::Idle);
                }
                Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => {
                    self.closed = true;
                    return Ok(Incoming::Closed);
                }
                Err(_) => {
                    self.closed = true;
                    return Err(Error::Transport);
                }
            }
        }
    }
    pub fn send_binary(&mut self, bytes: Vec<u8>) -> Result<()> {
        if self.closed || bytes.len() > MAX_MESSAGE {
            return Err(Error::Limit);
        }
        self.inner.send(Message::Binary(bytes.into())).map_err(|_| {
            self.closed = true;
            Error::Transport
        })
    }
    pub fn send_text(&mut self, text: String) -> Result<()> {
        if self.closed || text.len() > MAX_MESSAGE {
            return Err(Error::Limit);
        }
        self.inner.send(Message::Text(text.into())).map_err(|_| {
            self.closed = true;
            Error::Transport
        })
    }
    pub(crate) fn ping(&mut self) -> Result<()> {
        if self.closed {
            return Err(Error::Transport);
        }
        self.inner
            .send(Message::Ping(Vec::new().into()))
            .map_err(|_| {
                self.closed = true;
                Error::Transport
            })
    }
    pub fn close(&mut self) {
        if !self.closed {
            let _ = self.inner.close(None);
            self.closed = true;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_wss_origins_and_proxy_refusal() {
        assert!(Endpoint::slack_socket("wss://wss-primary.slack.com/link/?ticket=fixture").is_ok());
        for url in [
            "ws://wss-primary.slack.com/link/?ticket=fixture",
            "wss://wss-primary.slack.com.evil.test/link/?ticket=x",
            "wss://other.slack.com/link/?ticket=x",
            "wss://wss-primary.slack.com/link/?ticket=a&ticket=b",
            "wss://wss-primary.slack.com:444/link/?ticket=x",
            "wss://wss-primary.slack.com/evil?ticket=x",
        ] {
            assert!(Endpoint::slack_socket(url).is_err());
        }
        let endpoint =
            Endpoint::slack_socket("wss://wss-primary.slack.com/link/?ticket=fixture").unwrap();
        assert!(matches!(
            Socket::connect(endpoint, Some("socks5://127.0.0.1:1")),
            Err(Error::Unsupported)
        ));
        assert!(Endpoint::muse_gateway("fixture", "fake", Some("delegation.ticket")).is_err());
    }
    #[test]
    fn dot_upgrade_http_rejections_are_redacted_and_never_reconnected() {
        use crate::HttpFailureClass::*;
        use std::{
            io::{BufRead, BufReader, Write},
            net::TcpListener,
            thread,
        };

        for (status, headers, class) in [
            (401, "", Some(AuthenticationRejected)),
            (403, "", Some(AccessDenied)),
            (403, "cf-mitigated: challenge\r\n", Some(ChallengeBlocked)),
            (403, "cf-mitigated: Challenge\r\n", Some(AccessDenied)),
            (
                403,
                "cf-mitigated: challenge, other\r\n",
                Some(AccessDenied),
            ),
            (
                403,
                "cf-mitigated: challenge\r\ncf-mitigated: challenge\r\n",
                Some(AccessDenied),
            ),
            (
                403,
                "cf-mitigated: challenge\r\ncf-mitigated: other\r\n",
                Some(AccessDenied),
            ),
            (
                401,
                "cf-mitigated: challenge\r\n",
                Some(AuthenticationRejected),
            ),
            (
                429,
                "cf-mitigated: challenge\r\nRetry-After: 1\r\n",
                Some(RateLimited),
            ),
            (503, "", Some(ServerError)),
            // Malformed success cannot masquerade as a challenge. No body
            // inspection (all responses have an untrusted HTML body).
            (200, "cf-mitigated: challenge\r\n", None),
            // Unfollowed redirect always points to the private fixture itself.
            (302, "", Some(Other)),
        ] {
            for endpoint_kind in 0..3 {
                let listener = TcpListener::bind("127.0.0.1:0").unwrap();
                let addr = listener.local_addr().unwrap();
                let server = thread::spawn(move || {
                    let (mut tcp, _) = listener.accept().unwrap();
                    tcp.set_read_timeout(Some(IO)).unwrap();
                    tcp.set_write_timeout(Some(IO)).unwrap();
                    {
                        let mut reader = BufReader::new(&mut tcp);
                        let mut line = String::new();
                        reader.read_line(&mut line).unwrap();
                        assert!(line.starts_with("GET "));
                        loop {
                            line.clear();
                            assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                            if line == "\r\n" {
                                break;
                            }
                        }
                    }
                    let body = "<html>captcha synthetic-private-body-cookie-url</html>";
                    let location = if status == 302 {
                        format!("Location: ws://{addr}/untrusted-redirect\r\n")
                    } else {
                        String::new()
                    };
                    write!(
                        tcp,
                        "HTTP/1.1 {status} fixture\r\n{headers}{location}Content-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .unwrap();
                    drop(tcp);
                    listener.set_nonblocking(true).unwrap();
                    thread::sleep(Duration::from_millis(30));
                    assert!(listener.accept().is_err(), "unexpected second upgrade");
                });
                // Native and Celsius loopback fixtures carry the same closed
                // Dot capability as the real fixed constructors. Generic
                // fixtures represent unchanged non-Dot upgrade handling.
                let endpoint = match endpoint_kind {
                    0 => Endpoint::dot_fixture(addr, "synthetic-bearer-token"),
                    1 => Endpoint::celsius_fixture(addr),
                    _ => Endpoint::loopback(addr),
                };
                let error = match Socket::connect(endpoint, None) {
                    Ok(_) => panic!("unexpected accepted upgrade"),
                    Err(error) => error,
                };
                if endpoint_kind == 2 || class.is_none() {
                    assert!(matches!(error, Error::Transport));
                } else {
                    assert_eq!(error.http_status(), Some(status));
                    assert_eq!(error.http_failure_class(), class);
                    if class == Some(ChallengeBlocked) {
                        assert!(matches!(error, Error::DotChallenge));
                        assert!(error.to_string().contains("official ChatGPT site"));
                    } else {
                        assert!(matches!(error, Error::Http(s) if s == status));
                    }
                }
                let diagnostic = format!("{error} {error:?}");
                for secret in [
                    "synthetic-private-body",
                    "synthetic-bearer-token",
                    "untrusted-redirect",
                    "127.0.0.1",
                ] {
                    assert!(!diagnostic.contains(secret));
                }
                server.join().unwrap();
            }
        }
        // Real constructors set family without a connection or origin guess.
        assert!(Endpoint::dot_app_server("fixture").unwrap().family == EndpointFamily::Dot);
        assert!(
            Endpoint::dot_celsius("wss://ws.chatgpt.com/p20/ws/user/fixture")
                .unwrap()
                .family
                == EndpointFamily::Dot
        );
        assert!(
            Endpoint::slack_socket("wss://wss-primary.slack.com/link/?ticket=fixture")
                .unwrap()
                .family
                == EndpointFamily::Other
        );
        assert!(
            Endpoint::muse_gateway("fixture", "fixture", None)
                .unwrap()
                .family
                == EndpointFamily::Other
        );
    }

    #[test]
    fn actual_loopback_upgrade_text_binary_and_close() {
        use std::{net::TcpListener, thread};
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (tcp, _) = listener.accept().unwrap();
            tcp.set_read_timeout(Some(IO)).unwrap();
            tcp.set_write_timeout(Some(IO)).unwrap();
            let mut ws = tungstenite::accept_with_config(tcp, Some(config())).unwrap();
            let msg = ws.read().unwrap();
            assert_eq!(msg.into_text().unwrap(), "hello");
            ws.send(Message::Text("world".into())).unwrap();
            let msg = ws.read().unwrap();
            assert_eq!(msg.into_data().as_ref(), b"fixture");
            ws.send(Message::Binary(vec![1, 2, 3].into())).unwrap();
            ws.close(None).unwrap();
        });
        let mut client = Socket::connect(Endpoint::loopback(addr), None).unwrap();
        client.send_text("hello".into()).unwrap();
        assert_eq!(client.read().unwrap(), Incoming::Text("world".into()));
        client.send_binary(b"fixture".to_vec()).unwrap();
        assert_eq!(client.read().unwrap(), Incoming::Binary(vec![1, 2, 3]));
        assert_eq!(client.read().unwrap(), Incoming::Closed);
        server.join().unwrap();
    }
}
