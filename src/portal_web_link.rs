//! Explicit reviewed plain web links through the Linux XDG OpenURI portal.
//! Never use a provider session, invoke a launcher, fetch a URL or retry.
use crate::{
    Error, Id, Provider, Result, Snapshot,
    markdown_source::{WebLink, resolve_web_link},
};
use ashpd::{Uri, desktop::open_uri::OpenFileRequest, zbus};
use futures_lite::future::or;
use ring::digest::{SHA256, digest};
use std::{future::Future, sync::OnceLock, time::Duration};
use url::Url;

fn host_matches(host: &str, base: &str) -> bool {
    host == base
        || host
            .strip_suffix(base)
            .is_some_and(|prefix| prefix.ends_with('.'))
}

fn session_action_context(source: &str) -> bool {
    // BotArk MessageBubble.tsx:953–981 intercepts external session-action
    // labels and security/cloud-browser message cues into its isolated
    // partition. We have no such partition: conservatively refuse external
    // Open for the whole source instead of guessing a destination/session.
    static CUES: OnceLock<regex::Regex> = OnceLock::new();
    CUES.get_or_init(|| regex::Regex::new(
        r"(?i)登录|安全存储|安全卡片|密码|浏览器|云电脑|验证码|授权|sign[\s_-]*in|log[\s_-]*in|vault|browser|password|security[\s_-]*card|secure[\s_-]*storage|cloud[\s_-]*computer|verification[\s_-]*code|authori[sz]ation"
    ).expect("constant session-action pattern")).is_match(source)
}

/// Open is narrower than Copy. BotArk intercepts these platform domains
/// into isolated account sessions (MessageBubble.tsx handleMarkdownLinkClick).
/// The Dot fixed API/task and file/storage origins are not external links.
/// Also exclude configured/default adapter origins, without reading credentials.
/// This is not a DNS/public-address or general safety guarantee.
pub fn external_candidate(state: &Snapshot, source: &str, candidate: &WebLink) -> bool {
    if source.len() > crate::markdown_source::MAX_BYTES || session_action_context(source) {
        return false;
    }
    let Ok(url) = Url::parse(candidate.destination()) else {
        return false;
    };
    let Some(host) = url.host_str() else {
        return false;
    };
    let blocked = [
        "muse.ai",
        "hark.com",
        "chatgpt.com",
        "antigravity.google.com",
        "gemini.google.com",
        "openai.com",
        "oaiusercontent.com",
        "blob.core.windows.net",
    ];
    if blocked.iter().any(|base| host_matches(host, base)) {
        return false;
    }
    // Dot's base URL is fixed (provider::validate_endpoint); include other
    // configured endpoints and the built-in adapter origin list as well.
    let matches_origin = |raw: &str| {
        Url::parse(raw)
            .ok()
            .and_then(|base| base.host_str().map(|base| host_matches(host, base)))
            .unwrap_or(false)
    };
    !state.accounts.iter().any(|a| matches_origin(&a.base_url))
        && !Provider::ALL
            .iter()
            .any(|p| matches_origin(p.default_url()))
        && !matches_origin(crate::regional::QWEN_INTL)
}

fn source_digest(source: &str) -> [u8; 32] {
    digest(&SHA256, source.as_bytes())
        .as_ref()
        .try_into()
        .expect("SHA-256 length")
}

/// Local review of the exact literal and complete source. The GUI must
/// separately fence owning row, reader/Markdown mode, account, dialog and
/// navigation generation. This review is never an account/session authority.
pub struct WebLinkOpenReview {
    candidate: WebLink,
    source_digest: [u8; 32],
    nonce: Id,
}
impl WebLinkOpenReview {
    pub fn prepare(state: &Snapshot, source: &str, candidate: &WebLink) -> Result<Self> {
        if resolve_web_link(source, candidate).is_none()
            || !external_candidate(state, source, candidate)
        {
            return Err(Error::Conflict);
        }
        Ok(Self {
            candidate: candidate.clone(),
            source_digest: source_digest(source),
            nonce: Id::new_v4(),
        })
    }
    pub fn destination(&self) -> &str {
        self.candidate.destination()
    }
    pub fn id(&self) -> Id {
        self.nonce
    }
    pub fn matches_current(&self, state: &Snapshot, source: &str) -> bool {
        resolve_web_link(source, &self.candidate).is_some()
            && source_digest(source) == self.source_digest
            && external_candidate(state, source, &self.candidate)
    }
    /// Must be invoked only after the user's explicit review and current
    /// GUI-owner check. Consumed once; worker receives the literal alone.
    pub fn confirm(
        self,
        state: &Snapshot,
        source: &str,
        expected: Id,
        explicit: bool,
    ) -> Result<(WebLinkOpenCancellation, WebLinkOpenWorker)> {
        if !explicit || expected != self.id() || !self.matches_current(state, source) {
            return Err(Error::Conflict);
        }
        let (sender, receiver) = async_channel::bounded(1);
        Ok((
            WebLinkOpenCancellation { sender },
            WebLinkOpenWorker {
                destination: self.candidate.destination().to_owned(),
                cancellation: receiver,
            },
        ))
    }
}

/// The exact GUI owner keeps this non-cloneable handle. Invalidation and
/// Drop synchronously signal its sole worker (never an automatic open).
pub struct WebLinkOpenCancellation {
    sender: async_channel::Sender<()>,
}
impl WebLinkOpenCancellation {
    pub fn cancel(&self) {
        self.sender.close();
    }
}
impl Drop for WebLinkOpenCancellation {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WebLinkOpenOutcome {
    /// No OpenURI request was started by this worker.
    CancelledBeforeRequest,
    /// Dedicated session bus/portal setup was unavailable before OpenURI.
    Unavailable,
    /// The portal explicitly reported cancellation, not an observed open.
    PortalCancelled,
    /// The portal accepted OpenURI; no page-load/browser evidence.
    PortalAccepted,
    /// A request may have reached the portal. No retry, rollback or proof
    /// of cancellation/open is possible from this observation.
    NotConfirmed,
}

#[derive(Clone, Copy)]
struct Deadlines {
    setup: Duration,
    request: Duration,
    close: Duration,
}
impl Default for Deadlines {
    fn default() -> Self {
        Self {
            setup: Duration::from_secs(10),
            request: Duration::from_secs(120),
            close: Duration::from_secs(2),
        }
    }
}

/// One permitted attempt on its own dedicated session-bus connection.
/// Dropping/closing that connection cannot undo an already accepted request.
pub struct WebLinkOpenWorker {
    destination: String,
    cancellation: async_channel::Receiver<()>,
}
impl WebLinkOpenWorker {
    /// Desktop smoke tests retain the opaque worker without opening the
    /// real portal. Observe only whether the exact GUI cancellation fired.
    #[cfg(feature = "desktop-smoke")]
    #[doc(hidden)]
    pub fn cancelled_for_desktop_fixture(&self) -> bool {
        self.cancellation.is_closed()
    }

    pub async fn open(self) -> WebLinkOpenOutcome {
        self.open_with(
            zbus::connection::Builder::session()
                .method_timeout(Duration::from_secs(10))
                .build(),
            Deadlines::default(),
        )
        .await
    }
    async fn open_with(
        self,
        connection: impl Future<Output = zbus::Result<zbus::Connection>>,
        deadlines: Deadlines,
    ) -> WebLinkOpenOutcome {
        if self.cancellation.is_closed() {
            return WebLinkOpenOutcome::CancelledBeforeRequest;
        }
        // Uri is a literal string wrapper. No network URL resolution.
        let Ok(uri) = Uri::parse(&self.destination) else {
            return WebLinkOpenOutcome::Unavailable;
        };
        let connect = or(
            async {
                let _ = self.cancellation.recv().await;
                Err(WebLinkOpenOutcome::CancelledBeforeRequest)
            },
            or(
                async {
                    async_io::Timer::after(deadlines.setup).await;
                    Err(WebLinkOpenOutcome::Unavailable)
                },
                async {
                    connection
                        .await
                        .map_err(|_| WebLinkOpenOutcome::Unavailable)
                },
            ),
        )
        .await;
        let bus = match connect {
            Ok(bus) => bus,
            Err(outcome) => return outcome,
        };
        // Recheck immediately before preparing/opening the portal request.
        // Every subsequent poll prefers the cancellation future; a race
        // with a request already sent is inherently ambiguous.
        let outcome = if self.cancellation.is_closed() {
            WebLinkOpenOutcome::CancelledBeforeRequest
        } else {
            or(
                async {
                    let _ = self.cancellation.recv().await;
                    WebLinkOpenOutcome::NotConfirmed
                },
                or(
                    async {
                        async_io::Timer::after(deadlines.request).await;
                        WebLinkOpenOutcome::NotConfirmed
                    },
                    async {
                        if self.cancellation.is_closed() {
                            return WebLinkOpenOutcome::CancelledBeforeRequest;
                        }
                        match OpenFileRequest::default()
                            .connection(Some(bus.clone()))
                            .ask(true)
                            .send_uri(&uri)
                            .await
                            .and_then(|request| request.response())
                        {
                            Ok(()) => WebLinkOpenOutcome::PortalAccepted,
                            Err(ashpd::Error::Response(
                                ashpd::desktop::ResponseError::Cancelled,
                            )) => WebLinkOpenOutcome::PortalCancelled,
                            Err(ashpd::Error::PortalNotFound(_)) => WebLinkOpenOutcome::Unavailable,
                            Err(_) => WebLinkOpenOutcome::NotConfirmed,
                        }
                    },
                ),
            )
            .await
        };
        // ashpd returns its Request only after the Response signal. On
        // timeout/cancellation it is not possible to invoke Request.Close.
        // Close this dedicated bus, never the shared GPUI/ashpd connection.
        // Bounded cleanup does not prove that a portal dialog was withdrawn.
        let _ = or(
            async {
                async_io::Timer::after(deadlines.close).await;
            },
            async {
                let _ = bus.close().await;
            },
        )
        .await;
        if self.cancellation.is_closed()
            && !matches!(outcome, WebLinkOpenOutcome::CancelledBeforeRequest)
        {
            WebLinkOpenOutcome::NotConfirmed
        } else {
            outcome
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Account, markdown_source::web_links};
    use ashpd::zbus::wire::{OwnedObjectPath, OwnedVariant};
    use std::{
        collections::HashMap,
        io::{BufRead, BufReader},
        os::unix::fs::PermissionsExt,
        process::{Child, Command, Stdio},
        sync::{Arc, Mutex, mpsc},
    };

    fn link(source: &str) -> WebLink {
        web_links(source).into_iter().next().expect("literal link")
    }
    fn fixture_worker(source: &str) -> (WebLinkOpenCancellation, WebLinkOpenWorker) {
        let state = Snapshot::default();
        let review = WebLinkOpenReview::prepare(&state, source, &link(source)).unwrap();
        let nonce = review.id();
        review.confirm(&state, source, nonce, true).unwrap()
    }
    #[test]
    fn exact_review_and_narrow_provider_deny_preserve_copy() {
        let mut state = Snapshot::default();
        for source in [
            "https://chatgpt.com",
            "https://codex-cloud-backend.chatgpt.com/path",
            "https://api.openai.com/v1",
            "https://files.oaiusercontent.com/file",
            "https://sdmnt-test.oaiusercontent.com/file",
            "https://synthetic.blob.core.windows.net/object",
            "https://muse.ai/",
            "https://app.hark.com/",
            "https://antigravity.google.com/",
            "https://gemini.google.com/",
            "https://api2.cursor.sh/path",
        ] {
            let candidate = link(source);
            assert_eq!(resolve_web_link(source, &candidate), Some(source));
            assert!(!external_candidate(&state, source, &candidate), "{source}");
            assert!(WebLinkOpenReview::prepare(&state, source, &candidate).is_err());
        }
        for source in [
            "https://chatgpt.com.example.invalid/path",
            "https://notchatgpt.com/path",
            "https://example.invalid",
            "http://example.invalid:8080/path",
        ] {
            assert!(
                external_candidate(&state, source, &link(source)),
                "{source}"
            );
        }
        for source in [
            "[x](https://example.invalid/path?sig=x)",
            "[x](https://example.invalid/path#secret)",
            "[x](https://example.invalid/%2Fprivate)",
            "[x](https://user:secret@example.invalid/path)",
            "[x](https://CHATGPT.COM/)",
            "[x](file:///tmp/file)",
            "[x](dotfile://file)",
            "![x](https://example.invalid/path)",
            "`https://example.invalid/path`",
        ] {
            assert!(web_links(source).is_empty(), "{source}");
        }
        // Source-proven isolated auth/session contexts remain Copy-only;
        // conservative whole-source matching includes adjacent message cues.
        for source in [
            "[sign in](https://example.invalid/path)",
            "[Log-in](https://example.invalid/path)",
            "[Secure storage](https://example.invalid/path)",
            "[vault](https://example.invalid/path)",
            "[登录](https://example.invalid/path)",
            "[授权](https://example.invalid/path)",
            "[Open](https://example.invalid/path)\n安全卡片",
            "[Open](https://example.invalid/path)\n云浏览器",
            "[Open](https://example.invalid/path)\nUse your browser",
        ] {
            let candidate = link(source);
            assert_eq!(
                resolve_web_link(source, &candidate),
                Some(candidate.destination())
            );
            assert!(!external_candidate(&state, source, &candidate));
            assert!(WebLinkOpenReview::prepare(&state, source, &candidate).is_err());
        }
        let source = "https://provider-fixture.invalid/path\nVisible original text";
        let candidate = link(source);
        let review = WebLinkOpenReview::prepare(&state, source, &candidate).unwrap();
        assert_eq!(review.destination(), candidate.destination());
        assert!(!review.matches_current(&state, &source.replace("original", "changed")));
        let nonce = review.id();
        assert!(review.confirm(&state, source, nonce, false).is_err());
        let review = WebLinkOpenReview::prepare(&state, source, &candidate).unwrap();
        assert!(review.confirm(&state, source, Id::new_v4(), true).is_err());
        let review = WebLinkOpenReview::prepare(&state, source, &candidate).unwrap();
        let account = Account::new(
            "Synthetic adapter",
            Provider::OpenAiCompatible,
            "https://provider-fixture.invalid/v1",
            "synthetic-model",
        )
        .unwrap();
        state.add_account(account).unwrap();
        assert!(!review.matches_current(&state, source));
        let nonce = review.id();
        assert!(review.confirm(&state, source, nonce, true).is_err());
        assert_eq!(
            resolve_web_link(source, &candidate),
            Some(candidate.destination())
        );
    }

    /// Private bus with no service directories/includes/host env override.
    /// No host portal, real browser, real account or URL is ever contacted.
    struct FixtureBus {
        address: String,
        child: Child,
        dir: tempfile::TempDir,
    }
    impl FixtureBus {
        fn start() -> Self {
            let dir = tempfile::Builder::new()
                .prefix("conclave-portal-")
                .tempdir_in("/tmp")
                .unwrap();
            let socket = dir.path().join("bus");
            let config = dir.path().join("bus.conf");
            // Unix is the normal hosted fixture. Restricted local test
            // environments may explicitly select an independent loopback
            // nonce-tcp bus; this is test-only, never a production fallback.
            let nonce_tcp = match std::env::var("CONCLAVE_TEST_PORTAL_TRANSPORT").as_deref() {
                Ok("nonce-tcp") => true,
                Err(std::env::VarError::NotPresent) => false,
                _ => panic!("unknown private portal fixture transport"),
            };
            let (listen, auth) = if nonce_tcp {
                (
                    "nonce-tcp:host=127.0.0.1,port=0,family=ipv4".to_owned(),
                    "<auth>ANONYMOUS</auth><allow_anonymous/>",
                )
            } else {
                (
                    format!("unix:path={}", socket.display()),
                    "<auth>EXTERNAL</auth>",
                )
            };
            std::fs::write(&config,format!("<busconfig><type>session</type><listen>{listen}</listen>{auth}<policy context=\"default\"><allow send_destination=\"*\"/><allow receive_sender=\"*\"/><allow own=\"*\"/></policy></busconfig>")).unwrap();
            let child = Command::new("dbus-daemon")
                .arg("--nofork")
                .arg(format!("--config-file={}", config.display()))
                .arg("--print-address=1")
                .env("TMPDIR", dir.path())
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .expect("private dbus-daemon fixture");
            let mut result = Self {
                address: String::new(),
                child,
                dir,
            };
            let stdout = result.child.stdout.take().unwrap();
            let (tx, rx) = mpsc::sync_channel(1);
            let reader = std::thread::spawn(move || {
                let mut line = String::new();
                let read = BufReader::new(stdout).read_line(&mut line);
                let _ = tx.send((read, line));
            });
            let (read, line) = rx
                .recv_timeout(Duration::from_secs(3))
                .expect("private bus startup timeout");
            assert!(read.unwrap() > 0, "private bus exited");
            reader.join().unwrap();
            let line = line.trim_end();
            let (transport, options) = line.split_once(':').unwrap();
            let mut fields = HashMap::new();
            for option in options.split(',') {
                let (name, value) = option.split_once('=').unwrap();
                assert!(fields.insert(name, value).is_none());
            }
            let guid = fields.remove("guid").unwrap();
            assert!(guid.len() == 32 && guid.bytes().all(|b| b.is_ascii_hexdigit()));
            if nonce_tcp {
                assert_eq!(transport, "nonce-tcp");
                assert_eq!(fields.remove("host"), Some("127.0.0.1"));
                assert_eq!(fields.remove("family"), Some("ipv4"));
                assert!(fields.remove("port").unwrap().parse::<u16>().unwrap() > 0);
                let nonce_path = std::path::Path::new(fields.remove("noncefile").unwrap());
                assert!(nonce_path.starts_with(result.dir.path()));
                assert!(
                    nonce_path
                        .canonicalize()
                        .unwrap()
                        .starts_with(result.dir.path().canonicalize().unwrap())
                );
                let metadata = std::fs::symlink_metadata(nonce_path).unwrap();
                assert!(metadata.file_type().is_file());
                assert_eq!(metadata.permissions().mode() & 0o777, 0o600);
                assert_eq!(metadata.len(), 16);
            } else {
                assert_eq!(transport, "unix");
                assert_eq!(fields.remove("path"), socket.to_str());
            }
            assert!(fields.is_empty());
            result.address = line.to_owned();
            result
        }
        async fn connection(&self) -> zbus::Result<zbus::Connection> {
            zbus::connection::Builder::address(self.address.as_str())
                .method_timeout(Duration::from_secs(2))
                .build()
                .await
        }
        async fn serve(&self, portal: FakePortal) -> zbus::Connection {
            zbus::connection::Builder::address(self.address.as_str())
                .name("org.freedesktop.portal.Desktop")
                .serve_at("/org/freedesktop/portal/desktop", portal)
                .build()
                .await
                .unwrap()
        }
    }
    impl Drop for FixtureBus {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    #[derive(Clone, Copy)]
    enum Behavior {
        Response(u32),
        MethodError,
        Silence,
    }
    #[derive(Debug)]
    struct Call {
        parent: String,
        uri: String,
        ask: bool,
        option_count: usize,
    }
    struct FakePortal {
        behavior: Behavior,
        calls: Arc<Mutex<Vec<Call>>>,
        observed: async_channel::Sender<()>,
    }
    #[zbus::interface(name = "org.freedesktop.portal.OpenURI", crate = "ashpd::zbus")]
    impl FakePortal {
        #[zbus(property)]
        fn version(&self) -> u32 {
            3
        }
        #[zbus(name = "OpenURI")]
        async fn open_uri(
            &self,
            parent: String,
            uri: String,
            mut options: HashMap<String, OwnedVariant>,
            #[zbus(header)] header: zbus::message::Header<'_>,
            #[zbus(connection)] conn: &zbus::Connection,
        ) -> zbus::fdo::Result<OwnedObjectPath> {
            let option_count = options.len();
            let ask = bool::try_from(options.remove("ask").unwrap()).unwrap();
            let token = String::try_from(options.remove("handle_token").unwrap()).unwrap();
            assert!(options.is_empty());
            assert!(
                token
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_')
            );
            self.calls.lock().unwrap().push(Call {
                parent,
                uri,
                ask,
                option_count,
            });
            let _ = self.observed.try_send(());
            let sender = header.sender().unwrap().as_str();
            let unique = sender.trim_start_matches(':').replace('.', "_");
            let path = OwnedObjectPath::try_from(format!(
                "/org/freedesktop/portal/desktop/request/{unique}/{token}"
            ))
            .unwrap();
            match self.behavior {
                Behavior::Response(status) => {
                    conn.emit_signal(
                        Some(sender),
                        path.as_str(),
                        "org.freedesktop.portal.Request",
                        "Response",
                        &(status, HashMap::<String, OwnedVariant>::new()),
                    )
                    .await
                    .map_err(|_| zbus::fdo::Error::Failed("fixture signal".into()))?;
                }
                Behavior::MethodError => {
                    return Err(zbus::fdo::Error::Failed("synthetic rejection".into()));
                }
                Behavior::Silence => {}
            }
            Ok(path)
        }
    }
    struct NoOpenUriPortal;
    #[zbus::interface(name = "org.freedesktop.portal.Settings", crate = "ashpd::zbus")]
    impl NoOpenUriPortal {
        #[zbus(property)]
        fn version(&self) -> u32 {
            1
        }
    }
    const TEST_DEADLINES: Deadlines = Deadlines {
        setup: Duration::from_secs(2),
        request: Duration::from_secs(2),
        close: Duration::from_secs(1),
    };
    const SOURCE: &str = "[visible external link](https://example.invalid/path)";

    #[test]
    fn isolated_portal_success_cancel_error_and_timeout_exact_uri_one_method() {
        futures_lite::future::block_on(async {
            for (behavior, expected) in [
                (Behavior::Response(0), WebLinkOpenOutcome::PortalAccepted),
                (Behavior::Response(1), WebLinkOpenOutcome::PortalCancelled),
                (Behavior::Response(2), WebLinkOpenOutcome::NotConfirmed),
                (Behavior::MethodError, WebLinkOpenOutcome::NotConfirmed),
                (Behavior::Silence, WebLinkOpenOutcome::NotConfirmed),
            ] {
                let bus = FixtureBus::start();
                let calls = Arc::new(Mutex::new(Vec::new()));
                let (observed, _rx) = async_channel::bounded(1);
                let server = bus
                    .serve(FakePortal {
                        behavior,
                        calls: calls.clone(),
                        observed,
                    })
                    .await;
                let (_cancel, worker) = fixture_worker(SOURCE);
                let outcome = worker.open_with(bus.connection(), TEST_DEADLINES).await;
                assert_eq!(outcome, expected);
                {
                    let recorded = calls.lock().unwrap();
                    assert_eq!(recorded.len(), 1);
                    assert_eq!(recorded[0].uri, "https://example.invalid/path");
                    assert!(recorded[0].ask);
                    assert!(recorded[0].parent.is_empty());
                    assert_eq!(recorded[0].option_count, 2);
                }
                server.close().await.unwrap();
            }
        });
    }
    #[test]
    fn before_send_cancel_no_portal_method_after_send_cancel_ambiguous() {
        futures_lite::future::block_on(async {
            let bus = FixtureBus::start();
            let calls = Arc::new(Mutex::new(Vec::new()));
            let (observed, rx) = async_channel::bounded(1);
            let server = bus
                .serve(FakePortal {
                    behavior: Behavior::Silence,
                    calls: calls.clone(),
                    observed,
                })
                .await;
            let (cancel, worker) = fixture_worker(SOURCE);
            cancel.cancel();
            assert_eq!(
                worker
                    .open_with(
                        async { panic!("cancelled worker must not connect") },
                        TEST_DEADLINES
                    )
                    .await,
                WebLinkOpenOutcome::CancelledBeforeRequest
            );
            assert!(calls.lock().unwrap().is_empty());
            let (cancel, worker) = fixture_worker(SOURCE);
            // Cancel after connection setup, before the OpenURI call.
            assert_eq!(
                worker
                    .open_with(
                        async {
                            let connection = bus.connection().await;
                            cancel.cancel();
                            connection
                        },
                        TEST_DEADLINES
                    )
                    .await,
                WebLinkOpenOutcome::CancelledBeforeRequest
            );
            assert!(calls.lock().unwrap().is_empty());
            let (cancel, worker) = fixture_worker(SOURCE);
            // The exact fake portal saw the one request. Cancelling now does
            // not claim the external action was withdrawn or repeat it.
            let (outcome, seen) = futures_lite::future::zip(
                worker.open_with(bus.connection(), TEST_DEADLINES),
                or(
                    async {
                        let seen = rx.recv().await.is_ok();
                        cancel.cancel();
                        seen
                    },
                    async {
                        async_io::Timer::after(Duration::from_secs(3)).await;
                        false
                    },
                ),
            )
            .await;
            assert!(seen);
            assert_eq!(outcome, WebLinkOpenOutcome::NotConfirmed);
            assert_eq!(calls.lock().unwrap().len(), 1);
            server.close().await.unwrap();
        });
    }
    #[test]
    fn unavailable_or_setup_timeout_never_starts_open_uri() {
        futures_lite::future::block_on(async {
            let (_cancel, worker) = fixture_worker(SOURCE);
            let outcome = worker
                .open_with(
                    async { Err(zbus::Error::Failure("synthetic setup".into())) },
                    TEST_DEADLINES,
                )
                .await;
            assert_eq!(outcome, WebLinkOpenOutcome::Unavailable);
            let (_cancel, worker) = fixture_worker(SOURCE);
            let outcome = worker
                .open_with(
                    std::future::pending(),
                    Deadlines {
                        setup: Duration::from_millis(20),
                        ..TEST_DEADLINES
                    },
                )
                .await;
            assert_eq!(outcome, WebLinkOpenOutcome::Unavailable);
        });
    }
    #[test]
    fn missing_interface_on_private_bus_is_never_an_open_receipt() {
        futures_lite::future::block_on(async {
            let bus = FixtureBus::start();
            let server = zbus::connection::Builder::address(bus.address.as_str())
                .name("org.freedesktop.portal.Desktop")
                .serve_at("/org/freedesktop/portal/desktop", NoOpenUriPortal)
                .build()
                .await
                .unwrap();
            let (_cancel, worker) = fixture_worker(SOURCE);
            let outcome = worker.open_with(bus.connection(), TEST_DEADLINES).await;
            // Pinned zbus reports UnknownInterface during Properties.Get;
            // ashpd's version probe cannot prove absence in that case and
            // its failed method attempt is not a cancellation or receipt.
            assert_eq!(outcome, WebLinkOpenOutcome::NotConfirmed);
            server.close().await.unwrap();
        });
    }
}
