//! Part-only attachment retrieval from exact verified latest room history.
//! BotArk dotNormalizers.ts and dotClient.ts retain attachmentId separately
//! from fileId. Never mint a file ID or persist/link a signed URL.
use super::*;

#[derive(Debug, thiserror::Error)]
pub enum HistoryPartDownloadError {
    #[error("message not verified in the latest Dot history page")]
    LatestPageMiss,
    #[error("the exact attachment has no current download URL")]
    MissingUrl,
    #[error(transparent)]
    Other(#[from] Error),
}
pub type HistoryPartDownloadResult<T> = std::result::Result<T, HistoryPartDownloadError>;

pub struct HistoryPartDownloadPlan {
    nonce: Id,
    account: Account,
    local_message: Id,
    message: String,
    role: Role,
    part: RemoteAttachment,
    credential_generation: Id,
    credential_sha: ring::digest::Digest,
}

impl HistoryPartDownloadPlan {
    pub fn prepare(
        state: &Snapshot,
        credentials: &crate::Credentials,
        id: Id,
        local_message: Id,
        part_id: &str,
    ) -> Result<Self> {
        Self::capture(state, credentials, id, local_message, part_id, Id::new_v4())
    }
    fn capture(
        state: &Snapshot,
        credentials: &crate::Credentials,
        id: Id,
        local_message: Id,
        part_id: &str,
        nonce: Id,
    ) -> Result<Self> {
        if !valid_id(part_id) {
            return Err(Error::Invalid("observed Dot attachment part ID"));
        }
        crate::room_dispatch_fence::require_direct_write_idle(state, id)?;
        let account = state
            .active_account(id, crate::active_route::RouteUse::Direct)?
            .account();
        target(account)?;
        if state
            .accounts
            .iter()
            .any(|a| crate::room_dispatch_fence::dot_alias(account, a))
        {
            return Err(Error::Conflict);
        }
        let row = state
            .messages(id)
            .iter()
            .find(|m| m.id == local_message)
            .ok_or(Error::NotFound)?;
        let message = row
            .remote_id
            .as_deref()
            .filter(|s| valid_id(s))
            .ok_or(Error::Conflict)?;
        if row.delivery != Delivery::Accepted
            || !matches!(row.role, Role::User | Role::Assistant)
            || row.member.is_some()
            || state.dot_message_deleted_at(id, message).is_some()
            || state
                .messages(id)
                .iter()
                .filter(|m| m.remote_id.as_deref() == Some(message))
                .count()
                != 1
        {
            return Err(Error::Conflict);
        }
        let mut parts = row.dot_attachments.iter().filter(|a| {
            a.attachment_id.as_deref() == Some(part_id) || a.file_id.as_deref() == Some(part_id)
        });
        let part = parts.next().ok_or(Error::NotFound)?;
        if parts.next().is_some()
            || part.attachment_id.as_deref() != Some(part_id)
            || part.file_id.is_some()
        {
            return Err(Error::Conflict);
        }
        part.validate()?;
        let secret = credentials.get(id).ok_or(Error::MissingCredential)?;
        crate::dot_room_proof::check_account_hint(account, secret.as_str())?;
        Ok(Self {
            nonce,
            account: account.clone(),
            local_message,
            message: message.to_owned(),
            role: row.role,
            part: part.clone(),
            credential_generation: credentials.generation(id).ok_or(Error::MissingCredential)?,
            credential_sha: ring::digest::digest(&ring::digest::SHA256, secret.as_bytes()),
        })
    }
    pub fn account(&self) -> &Account {
        &self.account
    }
    pub fn local_message_id(&self) -> Id {
        self.local_message
    }
    pub fn message_id(&self) -> &str {
        &self.message
    }
    pub fn attachment_id(&self) -> &str {
        self.part.attachment_id.as_deref().expect("part-only plan")
    }
    pub fn attachment(&self) -> &RemoteAttachment {
        &self.part
    }
    pub fn current(&self, state: &Snapshot, credentials: &crate::Credentials) -> bool {
        Self::capture(
            state,
            credentials,
            self.account.id,
            self.local_message,
            self.attachment_id(),
            self.nonce,
        )
        .is_ok_and(|p| {
            p.account == self.account
                && p.message == self.message
                && p.role == self.role
                && p.part == self.part
                && p.credential_generation == self.credential_generation
                && p.credential_sha.as_ref() == self.credential_sha.as_ref()
        })
    }
    fn matches_transport(&self, account: &Account, secret: &str) -> bool {
        self.account == *account
            && self.credential_sha.as_ref()
                == ring::digest::digest(&ring::digest::SHA256, secret.as_bytes()).as_ref()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct HistoryPartReceipt {
    pub message_id: String,
    pub attachment_id: String,
    pub bytes: usize,
    pub sha256: String,
    pub mime_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transport_mime_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub room_declared_mime_type: Option<String>,
}
pub struct HistoryPartDownloaded {
    nonce: Id,
    receipt: HistoryPartReceipt,
    bytes: Vec<u8>,
}
impl HistoryPartDownloaded {
    pub fn receipt(&self) -> &HistoryPartReceipt {
        &self.receipt
    }
    /// Save only the same reviewed plan's bytes after rechecking the exact
    /// local source and credential generation. No path or URL was persisted.
    pub fn save_pinned(
        &self,
        plan: &HistoryPartDownloadPlan,
        state: &Snapshot,
        credentials: &crate::Credentials,
        output: &crate::export::PinnedOutput,
    ) -> Result<()> {
        if self.nonce != plan.nonce
            || self.receipt.message_id != plan.message_id()
            || self.receipt.attachment_id != plan.attachment_id()
            || !plan.current(state, credentials)
        {
            return Err(Error::Conflict);
        }
        output.write(&self.bytes, MAX_DOWNLOAD as usize)
    }
}

fn history_rows(wire: &Value) -> Result<&[Value]> {
    match (wire.get("items"), wire.get("data")) {
        (Some(rows), None) | (None, Some(rows)) => {
            rows.as_array().map(Vec::as_slice).ok_or(Error::Protocol)
        }
        _ => Err(Error::Protocol),
    }
}
fn normalized_message_id(raw: Option<&Value>) -> Option<String> {
    raw.and_then(|v| {
        v.as_str()
            .map(str::to_owned)
            .or_else(|| v.as_u64().map(|id| id.to_string()))
    })
}
fn observed_parts(row: &Value) -> Result<Vec<&Value>> {
    let mut all = Vec::new();
    for key in ["attachments", "images", "videos", "media", "files"] {
        let Some(parts) = row
            .pointer(&format!("/content/{key}"))
            .filter(|v| !v.is_null())
        else {
            continue;
        };
        let parts = parts.as_array().ok_or(Error::Protocol)?;
        if parts.len() > MAX_ATTACHMENTS {
            return Err(Error::Limit);
        }
        all.extend(parts);
    }
    Ok(all)
}
fn scope_echoes(plan: &HistoryPartDownloadPlan, doc: &Value) -> Result<()> {
    // Known route echoes only; no inference from a missing local identity.
    account_file_scope(plan.account(), &[doc])?;
    for (field, expected) in [
        ("room_id", plan.account().remote_room.as_deref()),
        ("profile_id", plan.account().remote_profile.as_deref()),
        ("aeon_id", plan.account().remote_profile.as_deref()),
        ("message_id", Some(plan.message_id())),
        ("attachment_id", Some(plan.attachment_id())),
    ] {
        if doc.get(field).is_some_and(|v| v.as_str() != expected) {
            return Err(Error::Conflict);
        }
    }
    Ok(())
}
fn exact_attachment_url(part: &Value) -> HistoryPartDownloadResult<DownloadUrl> {
    let mut seen = None;
    for key in ["/file/download_url", "/file/url", "/download_url", "/url"] {
        let Some(value) = part.pointer(key).filter(|v| !v.is_null()) else {
            continue;
        };
        let raw = value
            .as_str()
            .filter(|s| {
                !s.is_empty()
                    && s.len() <= 8192
                    && !s
                        .chars()
                        .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
            })
            .ok_or(Error::Protocol)?;
        if let Some(old) = seen {
            if old != raw {
                return Err(Error::Conflict.into());
            }
        } else {
            seen = Some(raw);
        }
    }
    let Some(raw) = seen else {
        return Err(HistoryPartDownloadError::MissingUrl);
    };
    let resolved = download_url(raw)?;
    // The bare storage capability never receives backend credentials.
    if resolved.send_bearer {
        return Err(Error::Protocol.into());
    }
    Ok(resolved)
}
fn metadata_aliases(plan: &HistoryPartDownloadPlan, part: &Value) -> Result<()> {
    // Reject conflicting alternate metadata even when the ordinary
    // display normalizer would retain only the first valid alias.
    for (path, expected) in [
        ("/file/name", plan.part.name.as_deref()),
        ("/name", plan.part.name.as_deref()),
        ("/file_name", plan.part.name.as_deref()),
    ] {
        if part
            .pointer(path)
            .filter(|v| !v.is_null())
            .is_some_and(|v| v.as_str() != expected)
        {
            return Err(Error::Conflict);
        }
    }
    for path in ["/file/mime_type", "/mime_type", "/content_type"] {
        if part
            .pointer(path)
            .filter(|v| !v.is_null())
            .is_some_and(|v| {
                v.as_str().and_then(normalized_media_mime).as_deref()
                    != plan.part.mime_type.as_deref()
                    || v.as_str().and_then(normalized_media_mime).is_none()
            })
        {
            return Err(Error::Conflict);
        }
    }
    Ok(())
}
fn verify_part_url(
    plan: &HistoryPartDownloadPlan,
    proof: &crate::dot_room_proof::DotRoomProof,
    page: &HistoryPage,
    wire: &Value,
) -> HistoryPartDownloadResult<DownloadUrl> {
    let rows = history_rows(wire)?;
    if page.skipped() != 0
        || page
            .tombstones()
            .iter()
            .any(|t| t.remote_id() == plan.message_id())
    {
        return Err(Error::Conflict.into());
    }
    account_file_scope(plan.account(), &[wire])?;
    let mut matching = None;
    for row in rows {
        account_file_scope(plan.account(), &[row])?;
        let aliases = [row.get("id"), row.get("message_id")];
        let values = aliases.map(normalized_message_id);
        if !values
            .iter()
            .any(|id| id.as_deref() == Some(plan.message_id()))
        {
            continue;
        }
        if aliases
            .iter()
            .zip(values.iter())
            .any(|(raw, id)| raw.is_some() && id.as_deref() != Some(plan.message_id()))
            || matching.replace(row).is_some()
        {
            return Err(Error::Conflict.into());
        }
    }
    let mut normalized = page
        .messages()
        .iter()
        .filter(|m| m.remote_id.as_deref() == Some(plan.message_id()));
    let row = match (matching, normalized.next()) {
        (None, None) => return Err(HistoryPartDownloadError::LatestPageMiss),
        (Some(row), Some(message)) => {
            if normalized.next().is_some() || message.role != plan.role {
                return Err(Error::Conflict.into());
            }
            let mut parts = message.dot_attachments.iter().filter(|a| {
                a.attachment_id.as_deref() == Some(plan.attachment_id())
                    || a.file_id.as_deref() == Some(plan.attachment_id())
            });
            if parts.next() != Some(&plan.part) || parts.next().is_some() {
                return Err(Error::Conflict.into());
            }
            row
        }
        _ => return Err(Error::Conflict.into()),
    };
    if has_deletion_marker(row) || proof.role_for_message(row)? != plan.role {
        return Err(Error::Conflict.into());
    }
    let mut selected = None;
    // Count every raw matching part/ID alias, including conflicting
    // non-file rows or aliases on other messages in this latest page.
    for candidate in rows {
        for part in observed_parts(candidate)? {
            let explicit =
                part.get("attachment_id").and_then(Value::as_str) == Some(plan.attachment_id());
            let any_file = [part.get("file_id"), part.pointer("/file/id")]
                .into_iter()
                .flatten()
                .any(|v| v.as_str() == Some(plan.attachment_id()));
            if !explicit && !any_file {
                continue;
            }
            if !std::ptr::eq(candidate, row)
                || !explicit
                || any_file
                || selected.replace(part).is_some()
                || part.get("file_id").is_some_and(|v| !v.is_null())
                || part.pointer("/file/id").is_some_and(|v| !v.is_null())
                || part
                    .get("type")
                    .is_some_and(|v| !v.is_null() && v.as_str() != Some("file"))
            {
                return Err(Error::Conflict.into());
            }
        }
    }
    let part = selected.ok_or(Error::Conflict)?;
    scope_echoes(plan, part)?;
    if let Some(file) = part.get("file").filter(|v| !v.is_null()) {
        if !file.is_object() {
            return Err(Error::Protocol.into());
        }
        scope_echoes(plan, file)?;
    }
    metadata_aliases(plan, part)?;
    let mut resolved = exact_attachment_url(part)?;
    // MIME hint only from this exact fresh attachment; not inferred from name.
    resolved.room_declared_mime = plan.part.mime_type.clone();
    Ok(resolved)
}
impl DotHttp<'_> {
    pub(super) fn resolve_history_part(
        &self,
        plan: &HistoryPartDownloadPlan,
        cancel: &AtomicBool,
    ) -> HistoryPartDownloadResult<DownloadUrl> {
        if !plan.matches_transport(self.account, Adapter::cred(self.account, self.secret)?) {
            return Err(Error::Conflict.into());
        }
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled.into());
        }
        let (verified, wire) = self.verified_history_page_with_wire(None, MAX_PAGE, cancel)?;
        verify_part_url(plan, verified.proof(), verified.page(), &wire)
    }
    fn download_history_part(
        &self,
        plan: &HistoryPartDownloadPlan,
        cancel: &AtomicBool,
    ) -> HistoryPartDownloadResult<HistoryPartDownloaded> {
        let url = self.resolve_history_part(plan, cancel)?;
        Ok(finish_history_part(self, plan, url, cancel)?)
    }
}
pub(super) fn finish_history_part(
    http: &DotHttp<'_>,
    plan: &HistoryPartDownloadPlan,
    url: DownloadUrl,
    cancel: &AtomicBool,
) -> Result<HistoryPartDownloaded> {
    if url.send_bearer
        || !plan.matches_transport(http.account, Adapter::cred(http.account, http.secret)?)
    {
        return Err(Error::Conflict);
    }
    let body = fetch_file_body(http, url, cancel)?;
    Ok(HistoryPartDownloaded {
        nonce: plan.nonce,
        receipt: HistoryPartReceipt {
            message_id: plan.message.clone(),
            attachment_id: plan.attachment_id().to_owned(),
            bytes: body.bytes.len(),
            sha256: body.sha256,
            mime_type: body.mime_type,
            transport_mime_type: body.transport_mime_type,
            room_declared_mime_type: body.room_declared_mime_type,
        },
        bytes: body.bytes,
    })
}
impl Adapter {
    /// Explicit read of one exact part-only attachment URL from fresh verified
    /// latest DM history. No automatic fallback, metadata path or raw URL.
    pub fn dot_download_history_part(
        &self,
        a: &Account,
        secret: Option<&str>,
        plan: &HistoryPartDownloadPlan,
        cancel: &AtomicBool,
    ) -> HistoryPartDownloadResult<HistoryPartDownloaded> {
        DotHttp::new(self, a, secret)?.download_history_part(plan, cancel)
    }
}

/// Synthetic native save fixture only; cannot create a real URL capability.
#[cfg(feature = "desktop-smoke")]
#[doc(hidden)]
pub fn history_part_downloaded_for_desktop_fixture(
    plan: &HistoryPartDownloadPlan,
    bytes: Vec<u8>,
) -> Result<HistoryPartDownloaded> {
    if bytes.len() as u64 > MAX_DOWNLOAD {
        return Err(Error::Limit);
    }
    let sha256 = ring::digest::digest(&ring::digest::SHA256, &bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Ok(HistoryPartDownloaded {
        nonce: plan.nonce,
        receipt: HistoryPartReceipt {
            message_id: plan.message.clone(),
            attachment_id: plan.attachment_id().to_owned(),
            bytes: bytes.len(),
            sha256,
            mime_type: Some("application/octet-stream".into()),
            transport_mime_type: Some("application/octet-stream".into()),
            room_declared_mime_type: None,
        },
        bytes,
    })
}
