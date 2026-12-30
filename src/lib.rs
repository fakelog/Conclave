//! Native Conclave workspace. Portions of the designs and protocols are adapted
//! from BotArk (MIT, Copyright (c) 2026 BotHub contributors).
#![forbid(unsafe_code)]
mod account_archive_eligibility;
pub mod account_avatar;
pub mod account_facts;
pub mod account_lifecycle;
pub mod account_notes;
pub mod account_remove_unused;
pub mod account_rename;
pub mod active_route;
pub mod antigravity;
pub mod article;
pub mod artifact_gallery;
pub mod attachment;
pub mod audio_pcm;
#[cfg(target_os = "linux")]
pub mod audio_supervisor;
pub mod build_identity;
pub mod credential_fence;
pub mod cue;
pub mod direct_chronology;
pub mod direct_export;
pub mod dot;
pub mod dot_account_batch;
pub mod dot_account_create;
pub mod dot_attached_task;
mod dot_attachment_challenge;
pub mod dot_auth_status;
pub mod dot_celsius;
pub mod dot_credentials;
pub mod dot_elicitation;
pub mod dot_goal;
pub mod dot_history_cursor;
pub mod dot_history_older;
pub mod dot_media_rows;
pub mod dot_memory_snapshot;
pub mod dot_native;
pub mod dot_native_cli;
pub mod dot_native_commit;
pub mod dot_native_export;
pub mod dot_native_journal;
pub mod dot_observation;
pub mod dot_option_inspect;
pub mod dot_option_picker;
pub mod dot_option_send;
mod dot_option_transport;
pub mod dot_outbox;
pub mod dot_primary;
pub mod dot_profile_switch;
pub mod dot_reply;
pub mod dot_reply_send;
pub mod dot_room_proof;
pub mod dot_text_completion;
pub mod dot_tombstone;
pub mod dot_unsent;
pub mod dot_upload;
pub mod download_preview;
pub mod dsbot;
pub mod export;
pub mod export_html;
pub mod export_json;
pub mod gemini_web;
pub mod generation;
pub mod grok;
pub mod group_address;
pub mod group_brief;
pub mod group_dispatch_checklist;
pub mod group_goal_strip;
pub mod group_observed_unread;
pub mod group_queue_removal;
pub mod group_queue_resume;
pub mod group_text_reference;
pub mod group_timeline;
#[cfg(feature = "markdown-source")]
pub mod group_web_links;
pub mod hark;
pub mod hermes;
pub mod local_drafts;
pub mod local_sections;
pub mod local_settings;
#[cfg(feature = "markdown-source")]
pub mod markdown_source;
pub mod mcp;
pub mod mcp_import;
pub mod mcp_remove;
pub mod model;
pub mod models;
pub mod muse;
pub mod native_model_preference;
pub mod observed_unread;
pub mod orca;
#[cfg(all(feature = "pdf-preview", target_os = "linux", target_arch = "x86_64"))]
pub mod pdf_worker;
#[cfg(all(target_os = "linux", feature = "portal-open"))]
pub mod portal_web_link;
pub mod prompts;
pub mod provider;
pub mod regional;
pub mod room;
pub mod room_async_projection;
pub mod room_caps_edit;
pub mod room_dispatch_fence;
pub mod room_dot_dispatch;
pub mod room_forward;
pub mod room_member_move;
pub mod room_note_prompt;
pub mod room_notes;
pub mod room_ownership;
pub mod room_pending_observation;
mod room_pin;
pub mod room_projected_provenance;
pub mod room_remove_empty;
pub mod room_rename;
pub mod room_sync_dispatch;
pub mod room_watch_cursor;
pub mod schedule;
pub mod schedule_cron;
pub mod schedule_once;
pub mod schedule_retarget;
pub mod schedule_zone;
pub mod search;
pub mod sessions;
pub mod slack;
pub mod sse;
pub mod store;
pub mod vault;
pub mod websocket;
pub mod workspace;
pub mod workspace_metadata;
pub mod workspace_status;
pub use model::*;
pub use provider::*;
pub use room::*;
pub use store::*;
use thiserror::Error;
/// Explicit CLI credentials, with the former environment name accepted for
/// existing user scripts. Never falls back on a malformed new variable.
pub fn api_key_from_env() -> Option<zeroize::Zeroizing<String>> {
    std::env::var_os("CONCLAVE_API_KEY")
        .or_else(|| std::env::var_os("DOTPOOL_API_KEY"))
        .and_then(|s| s.into_string().ok())
        .map(zeroize::Zeroizing::new)
}

/// Redacted, status-only diagnostic. Authentication rejection does not
/// establish why credentials are invalid; no class authorizes retry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpFailureClass {
    AuthenticationRejected,
    AccessDenied,
    ChallengeBlocked,
    RateLimited,
    ServerError,
    Other,
}
fn http_class(status: u16) -> HttpFailureClass {
    match status {
        401 => HttpFailureClass::AuthenticationRejected,
        403 => HttpFailureClass::AccessDenied,
        429 => HttpFailureClass::RateLimited,
        500..=599 => HttpFailureClass::ServerError,
        _ => HttpFailureClass::Other,
    }
}
fn http_error_message(status: u16) -> String {
    let detail = match http_class(status) {
        HttpFailureClass::AuthenticationRejected => "; authentication rejected or expired",
        HttpFailureClass::AccessDenied => "; access denied",
        HttpFailureClass::RateLimited => "; rate limited",
        HttpFailureClass::ServerError => "; provider unavailable, operation outcome may be unknown",
        _ => "",
    };
    format!("provider returned HTTP {status}{detail}")
}

#[derive(Debug, Error)]
pub enum Error {
    #[error("invalid input: {0}")]
    Invalid(&'static str),
    #[error("operation not supported by this adapter")]
    Unsupported,
    #[error("credential is missing; enter it for this session")]
    MissingCredential,
    #[error("{}", http_error_message(*.0))]
    Http(u16),
    #[error(
        "provider returned HTTP 403; access blocked by a reported challenge. Open the official ChatGPT site in your browser and complete verification if requested. No automatic retry."
    )]
    DotChallenge,
    #[error("transport failed or timed out; delivery may be ambiguous")]
    Transport,
    #[error("provider response has an unsupported structure")]
    Protocol,
    #[error("bounded input or response exceeded its limit")]
    Limit,
    #[error("operation cancelled")]
    Cancelled,
    #[error("the requested record no longer exists")]
    NotFound,
    #[error("operation would violate workspace state")]
    Conflict,
    #[error("workspace is locked by another Conclave process")]
    WorkspaceLocked,
    #[error("local data could not be read or written")]
    Local,
}
impl Error {
    pub fn http_status(&self) -> Option<u16> {
        match self {
            Self::Http(status) => Some(*status),
            Self::DotChallenge => Some(403),
            _ => None,
        }
    }
    pub fn http_failure_class(&self) -> Option<HttpFailureClass> {
        match self {
            Self::DotChallenge => Some(HttpFailureClass::ChallengeBlocked),
            Self::Http(status) => Some(http_class(*status)),
            _ => None,
        }
    }
}
pub type Result<T> = std::result::Result<T, Error>;
