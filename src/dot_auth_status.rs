//! Local-only credential hints adapted from BotArk's MIT decodeChatGptJwt
//! and getDotAuthStatus. Payload decoding is NOT signature verification,
//! current account authentication, or authorization. No token refresh,
//! external request, browser state access, or route mutation is performed.
use crate::{Account, Error, Id, Provider, Result};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use std::fmt;
use zeroize::Zeroizing;

const MAX_TOKEN: usize = 16_384;
const SOON_MS: u64 = 5 * 60 * 1000;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TokenFormat {
    Missing,
    Opaque,
    MalformedJwt,
    UnverifiedJwt,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Authentication {
    NotChecked,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExpiryHint {
    Unknown,
    ExpiredByClaim,
    ExpiresSoonByClaim,
    NotExpiredByClaim,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceHint {
    Unknown,
    MatchesConfiguredHint,
    DiffersFromConfiguredHint,
}
/// Only fields present in the upstream decoder. These are untrusted hints,
/// never used for account selection, authorization, or routing.
#[derive(Default, Clone, PartialEq, Eq, Serialize)]
pub struct JwtHints {
    pub chatgpt_account_id: Option<String>,
    pub chatgpt_user_id: Option<String>,
    pub plan_type: Option<String>,
    pub email: Option<String>,
    pub display_name: Option<String>,
    pub client_id: Option<String>,
    pub expires_at_ms: Option<u64>,
    pub handle: Option<String>,
}
impl fmt::Debug for JwtHints {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("JwtHints { unverified identity fields: [REDACTED] }")
    }
}
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct LocalAuthStatus {
    pub account_id: Id,
    pub credential_present: bool,
    pub remote_authentication: Authentication,
    pub token_format: TokenFormat,
    pub expiry_hint: ExpiryHint,
    pub workspace_hint: WorkspaceHint,
    pub configured_workspace_id: Option<String>,
    pub active_dot_id: Option<String>,
    pub room_id: Option<String>,
    pub has_proxy: bool,
    /// This profile supports only explicitly supplied access tokens.
    pub has_refresh_token: bool,
    pub unverified_claims: JwtHints,
}
impl fmt::Debug for LocalAuthStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LocalAuthStatus")
            .field("account_id", &self.account_id)
            .field("credential_present", &self.credential_present)
            .field("remote_authentication", &self.remote_authentication)
            .field("token_format", &self.token_format)
            .field("expiry_hint", &self.expiry_hint)
            .finish_non_exhaustive()
    }
}
#[derive(Deserialize)]
struct RawClaims {
    #[serde(rename = "https://api.openai.com/auth")]
    auth: Option<AuthClaims>,
    #[serde(rename = "https://api.openai.com/profile")]
    profile: Option<ProfileClaims>,
    client_id: Option<String>,
    exp: Option<serde_json::Number>,
}
#[derive(Deserialize)]
struct AuthClaims {
    chatgpt_account_id: Option<String>,
    chatgpt_user_id: Option<String>,
    user_id: Option<String>,
    chatgpt_plan_type: Option<String>,
}
#[derive(Deserialize)]
struct ProfileClaims {
    email: Option<String>,
    name: Option<String>,
}
#[derive(Deserialize)]
struct Header {}

/// Inspect only the explicit token supplied by the caller (e.g. approved
/// session import). Parsed JSON fields never enter snapshot or credentials.
/// Missing/opaque/malformed claims are unknown rather than default identities.
/// No secret is included in the return value, Debug, or errors.
pub fn inspect(account: &Account, secret: Option<&str>, now_ms: u64) -> Result<LocalAuthStatus> {
    if account.provider != Provider::Dot {
        return Err(Error::Unsupported);
    }
    account.validate()?;
    let present = secret.filter(|s| !s.is_empty());
    if present.is_some_and(|s| {
        s.len() > MAX_TOKEN || s.chars().any(|c| c.is_control() || c.is_whitespace())
    }) {
        return Err(Error::Invalid("Dot access token"));
    }
    let (token_format, unverified_claims) =
        present.map_or((TokenFormat::Missing, JwtHints::default()), decode);
    let expiry_hint = match unverified_claims.expires_at_ms {
        None => ExpiryHint::Unknown,
        Some(exp) if exp <= now_ms => ExpiryHint::ExpiredByClaim,
        Some(exp) if exp - now_ms <= SOON_MS => ExpiryHint::ExpiresSoonByClaim,
        Some(_) => ExpiryHint::NotExpiredByClaim,
    };
    let workspace_hint = match (
        account.dot_account_id.as_deref(),
        unverified_claims.chatgpt_account_id.as_deref(),
    ) {
        (Some(a), Some(b)) if a == b => WorkspaceHint::MatchesConfiguredHint,
        (Some(_), Some(_)) => WorkspaceHint::DiffersFromConfiguredHint,
        _ => WorkspaceHint::Unknown,
    };
    Ok(LocalAuthStatus {
        account_id: account.id,
        credential_present: present.is_some(),
        remote_authentication: Authentication::NotChecked,
        token_format,
        expiry_hint,
        workspace_hint,
        configured_workspace_id: account.dot_account_id.clone(),
        active_dot_id: account.remote_profile.clone(),
        room_id: account.remote_room.clone(),
        has_proxy: account.proxy.is_some(),
        has_refresh_token: false,
        unverified_claims,
    })
}
fn decode(token: &str) -> (TokenFormat, JwtHints) {
    let mut parts = token.split('.');
    let (Some(header), Some(payload), Some(signature)) = (parts.next(), parts.next(), parts.next())
    else {
        return (TokenFormat::Opaque, JwtHints::default());
    };
    if parts.next().is_some() {
        // Includes encrypted compact JWE: no attempt to decrypt it.
        return (TokenFormat::Opaque, JwtHints::default());
    }
    let malformed = || (TokenFormat::MalformedJwt, JwtHints::default());
    let valid_component = |s: &str| {
        s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    };
    if header.is_empty()
        || payload.is_empty()
        || ![header, payload, signature]
            .iter()
            .all(|s| valid_component(s))
    {
        return malformed();
    }
    // Header and payload only. The signature is never parsed or verified;
    // even a JWT-shaped unsigned token only produces unverified hints.
    let Ok(raw_header) = URL_SAFE_NO_PAD.decode(header) else {
        return malformed();
    };
    let raw_header = Zeroizing::new(raw_header);
    if raw_header
        .iter()
        .copied()
        .find(|b| !b.is_ascii_whitespace())
        != Some(b'{')
        || serde_json::from_slice::<Header>(&raw_header).is_err()
    {
        return malformed();
    }
    let Ok(bytes) = URL_SAFE_NO_PAD.decode(payload) else {
        return malformed();
    };
    let bytes = Zeroizing::new(bytes);
    if bytes.iter().copied().find(|b| !b.is_ascii_whitespace()) != Some(b'{') {
        return malformed();
    }
    // Typed parsing ignores unknown claims and rejects conflicting duplicate
    // known fields. No untrusted parser diagnostics or payload are exposed.
    let Ok(raw) = serde_json::from_slice::<RawClaims>(&bytes) else {
        return malformed();
    };
    let mut hints = JwtHints::default();
    if let Some(auth) = raw.auth {
        hints.chatgpt_account_id = auth.chatgpt_account_id.filter(|s| safe_id(s, 128));
        hints.chatgpt_user_id = auth
            .chatgpt_user_id
            .filter(|s| safe_id(s, 128))
            .or_else(|| auth.user_id.filter(|s| safe_id(s, 128)));
        hints.plan_type = auth.chatgpt_plan_type.filter(|s| safe_id(s, 64));
    }
    if let Some(profile) = raw.profile {
        hints.email = profile.email.filter(|s| safe_email(s));
        hints.display_name = profile.name.filter(|s| safe_name(s)).or_else(|| {
            hints
                .email
                .as_deref()
                .and_then(|email| email.split_once('@').map(|(name, _)| name))
                .filter(|s| safe_name(s))
                .map(str::to_owned)
        });
    }
    hints.client_id = raw.client_id.filter(|s| safe_id(s, 128));
    // NumericDate: non-negative integral seconds only; fractional values or
    // overflow are ambiguous local hints, not converted into validity claims.
    hints.expires_at_ms = raw
        .exp
        .and_then(|n| n.as_u64())
        .and_then(|n| n.checked_mul(1000));
    hints.handle = hints
        .email
        .clone()
        .or_else(|| hints.chatgpt_account_id.clone());
    (TokenFormat::UnverifiedJwt, hints)
}
fn plausible(s: &str) -> bool {
    // Avoid reflecting obvious credential-like or injected values as labels.
    !s.starts_with("eyJ")
        && !s.starts_with("rt_")
        && !s.starts_with("sk-")
        && !s.starts_with("Bearer ")
}
fn safe_id(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.len() <= max
        && plausible(s)
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}
fn safe_email(s: &str) -> bool {
    if s.is_empty()
        || s.len() > 254
        || !s.is_ascii()
        || !plausible(s)
        || s.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return false;
    }
    let Some((name, domain)) = s.split_once('@') else {
        return false;
    };
    !name.is_empty()
        && !domain.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'+' | b'-' | b'\''))
        && domain
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
}
fn safe_name(s: &str) -> bool {
    !s.trim().is_empty()
        && s.len() <= 128
        && plausible(s)
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}

#[cfg(test)]
#[path = "dot_auth_status_tests.rs"]
mod tests;
