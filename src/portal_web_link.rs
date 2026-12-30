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
