//! Exact typed attachment retrieval from fresh verified latest room history.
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum IdentityKind {
    Part,
    File,
}
#[derive(Clone, Copy)]
enum SourceId<'a> {
    Part(&'a str),
    File(&'a str),
}
impl<'a> SourceId<'a> {
    fn kind(self) -> IdentityKind {
        match self {
            Self::Part(_) => IdentityKind::Part,
            Self::File(_) => IdentityKind::File,
        }
    }
    fn id(self) -> &'a str {
        match self {
            Self::Part(id) | Self::File(id) => id,
        }
    }
}
/// Only a current stamped PUBLIC group projection may authorize downloading
/// its canonical member source. This never opens the member's private route.
#[derive(Clone, PartialEq, Eq)]
struct GroupSource {
    room: Id,
    public_row: Id,
    pin: crate::artifact_gallery::GroupReplyPin,
    stamp: crate::room_projected_provenance::ProjectionProvenance,
    source_revision: [u8; 32],
}
impl GroupSource {
    fn capture(state: &Snapshot, room: Id, public_row: Id) -> Result<Self> {
        let mut groups = state.rooms.iter().filter(|r| r.id == room);
        let group = groups.next().ok_or(Error::NotFound)?;
        if groups.next().is_some() {
            return Err(Error::Conflict);
        }
        let mut rows = group.messages.iter().filter(|m| m.id == public_row);
        let row = rows.next().ok_or(Error::NotFound)?;
        if rows.next().is_some() {
            return Err(Error::Conflict);
        }
        let stamp = group
            .projection_provenance
            .get(&public_row)
            .ok_or(Error::Conflict)?;
        let account = state
            .active_account(stamp.member, crate::active_route::RouteUse::Group(room))?
            .account();
        crate::room_dispatch_fence::require_group_attachment_idle(state, room, stamp.member)?;
        if row.member != Some(stamp.member)
            || row.remote_id.as_deref() != Some(stamp.remote_id.as_str())
            || !stamp.matches(account, group.member_epoch(stamp.member)?)
            || state
                .dot_message_deleted_at(stamp.member, &stamp.remote_id)
                .is_some()
        {
            return Err(Error::Conflict);
        }
        let pin = crate::artifact_gallery::GroupReplyScope::capture(state, room)
            .and_then(|scope| scope.pin(row))
            .filter(|p| p.resolve(state) == Some(row))
            .ok_or(Error::Conflict)?;
        let mut sources = state
            .messages(stamp.member)
            .iter()
            .filter(|m| m.id == stamp.source_id);
        let source = sources.next().ok_or(Error::Conflict)?;
        if sources.next().is_some()
            || !stamp.matches_source(source)
            || source.text != row.text
            || source.created_at_ms != row.created_at_ms
            || source.dot_attachments != row.dot_attachments
        {
            return Err(Error::Conflict);
        }
        let revision = serde_json::to_vec(source).map_err(|_| Error::Local)?;
        let source_revision = ring::digest::digest(&ring::digest::SHA256, &revision)
            .as_ref()
            .try_into()
            .map_err(|_| Error::Local)?;
        Ok(Self {
            room,
            public_row,
            pin,
            stamp: stamp.clone(),
            source_revision,
        })
    }
}
struct HistoryUrlPlan {
    group: Option<GroupSource>,
    // Captured only for exact Direct part preview; Save's existing
    // attachment-level matching semantics remain unchanged.
    direct_part_revision: Option<[u8; 32]>,
    kind: IdentityKind,
    nonce: Id,
    account: Account,
    local_message: Id,
    message: String,
    role: Role,
    part: RemoteAttachment,
    credential_generation: Id,
    lifecycle_revision: Option<Id>,
    credential_sha: ring::digest::Digest,
}

impl HistoryUrlPlan {
    fn capture(
        state: &Snapshot,
        credentials: &crate::Credentials,
        id: Id,
        local_message: Id,
        source: SourceId<'_>,
        nonce: Id,
    ) -> Result<Self> {
        Self::capture_for(state, credentials, id, local_message, source, nonce, None)
    }
    fn capture_group(
        state: &Snapshot,
        credentials: &crate::Credentials,
        room: Id,
        public_row: Id,
        source: SourceId<'_>,
        nonce: Id,
    ) -> Result<Self> {
        let group = GroupSource::capture(state, room, public_row)?;
        Self::capture_for(
            state,
            credentials,
            group.stamp.member,
            group.stamp.source_id,
            source,
            nonce,
            Some(group),
        )
    }
    fn capture_for(
        state: &Snapshot,
        credentials: &crate::Credentials,
        id: Id,
        local_message: Id,
        source: SourceId<'_>,
        nonce: Id,
        group: Option<GroupSource>,
    ) -> Result<Self> {
        let source_id = source.id();
        if !valid_id(source_id) {
            return Err(Error::Invalid("observed Dot attachment identity"));
        }
        let purpose = match group.as_ref() {
            Some(group) => crate::active_route::RouteUse::Group(group.room),
            None => {
                crate::room_dispatch_fence::require_direct_write_idle(state, id)?;
                crate::active_route::RouteUse::Direct
            }
        };
        let account = state.active_account(id, purpose)?.account();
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
        let mut parts = row.dot_attachments.iter().filter(|a| match source.kind() {
            IdentityKind::Part => {
                a.attachment_id.as_deref() == Some(source_id) && a.file_id.is_none()
            }
            IdentityKind::File => a.file_id.as_deref() == Some(source_id),
        });
        let part = parts.next().ok_or(Error::NotFound)?;
        if parts.next().is_some()
            || row
                .dot_attachments
                .iter()
                .filter(|a| overlaps(part, a))
                .count()
                != 1
        {
            return Err(Error::Conflict);
        }
        part.validate()?;
        let secret = credentials.get(id).ok_or(Error::MissingCredential)?;
        crate::dot_room_proof::check_account_hint(account, secret.as_str())?;
        let direct_part_revision = if group.is_none() && source.kind() == IdentityKind::Part {
            let wire = serde_json::to_vec(row).map_err(|_| Error::Local)?;
            Some(
                ring::digest::digest(&ring::digest::SHA256, &wire)
                    .as_ref()
                    .try_into()
                    .map_err(|_| Error::Local)?,
            )
        } else {
            None
        };
        Ok(Self {
            group,
            direct_part_revision,
            kind: source.kind(),
            nonce,
            account: account.clone(),
            local_message,
            message: message.to_owned(),
            role: row.role,
            part: part.clone(),
            credential_generation: credentials.generation(id).ok_or(Error::MissingCredential)?,
            lifecycle_revision: state.account_lifecycle_revision(id)?,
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
    fn source(&self) -> SourceId<'_> {
        match self.kind {
            IdentityKind::Part => {
                SourceId::Part(self.part.attachment_id.as_deref().expect("part-only plan"))
            }
            IdentityKind::File => {
                SourceId::File(self.part.file_id.as_deref().expect("known-file plan"))
            }
        }
    }
    pub fn attachment(&self) -> &RemoteAttachment {
        &self.part
    }
    pub fn current(&self, state: &Snapshot, credentials: &crate::Credentials) -> bool {
        self.matches_current(state, credentials, false)
    }
    fn matches_current(
        &self,
        state: &Snapshot,
        credentials: &crate::Credentials,
        direct_preview: bool,
    ) -> bool {
        if direct_preview
            && (self.group.is_some()
                || self.kind != IdentityKind::Part
                || self.direct_part_revision.is_none()
                || state
                    .messages(self.account.id)
                    .iter()
                    .filter(|row| row.id == self.local_message)
                    .count()
                    != 1)
        {
            return false;
        }
        let current = match self.group.as_ref() {
            Some(group) => Self::capture_group(
                state,
                credentials,
                group.room,
                group.public_row,
                self.source(),
                self.nonce,
            ),
            None => Self::capture(
                state,
                credentials,
                self.account.id,
                self.local_message,
                self.source(),
                self.nonce,
            ),
        };
        current.is_ok_and(|p| {
            p.group == self.group
                && (!direct_preview || p.direct_part_revision == self.direct_part_revision)
                && p.account == self.account
                && p.message == self.message
                && p.role == self.role
                && p.part == self.part
                && p.credential_generation == self.credential_generation
                && p.lifecycle_revision == self.lifecycle_revision
                && p.credential_sha.as_ref() == self.credential_sha.as_ref()
        })
    }
    fn matches_transport(&self, account: &Account, secret: &str) -> bool {
        self.account == *account
            && self.credential_sha.as_ref()
                == ring::digest::digest(&ring::digest::SHA256, secret.as_bytes()).as_ref()
    }
}

fn overlaps(a: &RemoteAttachment, b: &RemoteAttachment) -> bool {
    [a.file_id.as_deref(), a.attachment_id.as_deref()]
        .into_iter()
        .flatten()
        .any(|id| b.file_id.as_deref() == Some(id) || b.attachment_id.as_deref() == Some(id))
}
/// Original part-only path: callers cannot widen it to file IDs.
pub struct HistoryPartDownloadPlan(HistoryUrlPlan);
impl HistoryPartDownloadPlan {
    pub fn prepare(
        state: &Snapshot,
        credentials: &crate::Credentials,
        id: Id,
        local_message: Id,
        part_id: &str,
    ) -> Result<Self> {
        Ok(Self(HistoryUrlPlan::capture(
            state,
            credentials,
            id,
            local_message,
            SourceId::Part(part_id),
            Id::new_v4(),
        )?))
    }
    /// Explicit reviewed group route only, keyed by its projected public row,
    /// never a local/retained member DM ID.
    pub fn prepare_group(
        state: &Snapshot,
        credentials: &crate::Credentials,
        room: Id,
        public_row: Id,
        identity: &str,
    ) -> Result<Self> {
        Ok(Self(HistoryUrlPlan::capture_group(
            state,
            credentials,
            room,
            public_row,
            SourceId::Part(identity),
            Id::new_v4(),
        )?))
    }
    pub fn account(&self) -> &Account {
        self.0.account()
    }
    pub fn local_message_id(&self) -> Id {
        self.0.local_message_id()
    }
    pub fn message_id(&self) -> &str {
        self.0.message_id()
    }
    pub fn attachment_id(&self) -> &str {
        self.0.source().id()
    }
    pub fn attachment(&self) -> &RemoteAttachment {
        self.0.attachment()
    }
    pub fn current(&self, state: &Snapshot, credentials: &crate::Credentials) -> bool {
        self.0.current(state, credentials)
    }
    /// A Direct-only in-memory preview is pinned to the complete observed
    /// local row revision as well as the exact attachment/route/credential.
    pub fn direct_preview_current(
        &self,
        state: &Snapshot,
        credentials: &crate::Credentials,
    ) -> bool {
        self.0.matches_current(state, credentials, true)
    }
}
/// Separate explicit fresh-history URL path for an existing exact file ID.
/// Never an automatic fallback from room-file/account-file metadata.
pub struct HistoryFileDownloadPlan(HistoryUrlPlan);
impl HistoryFileDownloadPlan {
    pub fn prepare(
        state: &Snapshot,
        credentials: &crate::Credentials,
        id: Id,
        local_message: Id,
        file_id: &str,
    ) -> Result<Self> {
        Ok(Self(HistoryUrlPlan::capture(
            state,
            credentials,
            id,
            local_message,
            SourceId::File(file_id),
            Id::new_v4(),
        )?))
    }
    /// Explicit reviewed group route only, keyed by its projected public row,
    /// never a local/retained member DM ID.
    pub fn prepare_group(
        state: &Snapshot,
        credentials: &crate::Credentials,
        room: Id,
        public_row: Id,
        identity: &str,
    ) -> Result<Self> {
        Ok(Self(HistoryUrlPlan::capture_group(
            state,
            credentials,
            room,
            public_row,
            SourceId::File(identity),
            Id::new_v4(),
        )?))
    }
    pub fn account(&self) -> &Account {
        self.0.account()
    }
    pub fn local_message_id(&self) -> Id {
        self.0.local_message_id()
    }
    pub fn message_id(&self) -> &str {
        self.0.message_id()
    }
    pub fn file_id(&self) -> &str {
        self.0.source().id()
    }
    pub fn attachment(&self) -> &RemoteAttachment {
        self.0.attachment()
    }
    pub fn current(&self, state: &Snapshot, credentials: &crate::Credentials) -> bool {
        self.0.current(state, credentials)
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
    bytes: zeroize::Zeroizing<Vec<u8>>,
}
impl HistoryPartDownloaded {
    #[cfg(test)]
    pub(super) fn test_clone(&self) -> Self {
        Self {
            nonce: self.nonce,
            receipt: self.receipt.clone(),
            bytes: self.bytes.clone(),
        }
    }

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
        if self.nonce != plan.0.nonce
            || self.receipt.message_id != plan.message_id()
            || self.receipt.attachment_id != plan.attachment_id()
            || !plan.current(state, credentials)
        {
            return Err(Error::Conflict);
        }
        output.write(&self.bytes, MAX_DOWNLOAD as usize)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct HistoryFileReceipt {
    pub message_id: String,
    pub file_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachment_id: Option<String>,
    pub bytes: usize,
    pub sha256: String,
    pub mime_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transport_mime_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub room_declared_mime_type: Option<String>,
}
pub struct HistoryFileDownloaded {
    nonce: Id,
    receipt: HistoryFileReceipt,
    bytes: zeroize::Zeroizing<Vec<u8>>,
}
impl HistoryFileDownloaded {
    #[cfg(test)]
    pub(super) fn test_clone(&self) -> Self {
        Self {
            nonce: self.nonce,
            receipt: self.receipt.clone(),
            bytes: self.bytes.clone(),
        }
    }

    pub fn receipt(&self) -> &HistoryFileReceipt {
        &self.receipt
    }
    pub fn save_pinned(
        &self,
        plan: &HistoryFileDownloadPlan,
        state: &Snapshot,
        credentials: &crate::Credentials,
        output: &crate::export::PinnedOutput,
    ) -> Result<()> {
        if self.nonce != plan.0.nonce
            || self.receipt.message_id != plan.message_id()
            || self.receipt.file_id != plan.file_id()
            || self.receipt.attachment_id != plan.attachment().attachment_id
            || !plan.current(state, credentials)
        {
            return Err(Error::Conflict);
        }
        output.write(&self.bytes, MAX_DOWNLOAD as usize)
    }
}
/// Opaque sanitized Direct part-only result. No file ID, path, URL or
/// original body is exposed. Consumption requires the one exact matching
/// Direct plan and its current observed row/route/credential.
pub struct DirectHistoryPartPreview {
    nonce: Id,
    preview: Option<crate::download_preview::SavedPreview>,
}
impl DirectHistoryPartPreview {
    pub fn into_current(
        self,
        plan: &HistoryPartDownloadPlan,
        state: &Snapshot,
        credentials: &crate::Credentials,
    ) -> Result<Option<crate::download_preview::SavedPreview>> {
        if self.nonce != plan.0.nonce || !plan.direct_preview_current(state, credentials) {
            return Err(Error::Conflict);
        }
        Ok(self.preview)
    }
}
/// Opaque, sanitized public group preview. The original downloaded body
/// has already been dropped; display still requires the matching group
/// plan and its current exact source/credential/ownership.
pub struct GroupHistoryPreview {
    nonce: Id,
    preview: Option<crate::download_preview::SavedPreview>,
}
impl GroupHistoryPreview {
    fn current(
        self,
        plan: &HistoryUrlPlan,
        state: &Snapshot,
        credentials: &crate::Credentials,
    ) -> Result<Option<crate::download_preview::SavedPreview>> {
        if self.nonce != plan.nonce || plan.group.is_none() || !plan.current(state, credentials) {
            return Err(Error::Conflict);
        }
        Ok(self.preview)
    }
    pub fn into_current_part(
        self,
        plan: &HistoryPartDownloadPlan,
        state: &Snapshot,
        credentials: &crate::Credentials,
    ) -> Result<Option<crate::download_preview::SavedPreview>> {
        self.current(&plan.0, state, credentials)
    }
    pub fn into_current_file(
        self,
        plan: &HistoryFileDownloadPlan,
        state: &Snapshot,
        credentials: &crate::Credentials,
    ) -> Result<Option<crate::download_preview::SavedPreview>> {
        self.current(&plan.0, state, credentials)
    }
}
impl HistoryPartDownloaded {
    /// Background sanitizer consumes only the exact Direct part plan's
    /// authenticated bytes. The Zeroizing body drops on every path.
    pub fn sanitize_direct_preview(
        self,
        plan: &HistoryPartDownloadPlan,
    ) -> Result<DirectHistoryPartPreview> {
        if plan.0.group.is_some()
            || plan.0.direct_part_revision.is_none()
            || !self.matches_preview_plan(plan)
        {
            return Err(Error::Conflict);
        }
        Ok(DirectHistoryPartPreview {
            nonce: self.nonce,
            preview: self.sanitized_preview(),
        })
    }
    fn matches_preview_plan(&self, plan: &HistoryPartDownloadPlan) -> bool {
        self.nonce == plan.0.nonce
            && self.receipt.message_id == plan.message_id()
            && self.receipt.attachment_id == plan.attachment_id()
    }
    fn sanitized_preview(&self) -> Option<crate::download_preview::SavedPreview> {
        crate::download_preview::transient_text_image(
            crate::download_preview::PreviewBody {
                bytes: self.receipt.bytes,
                sha256: &self.receipt.sha256,
                mime_type: self.receipt.mime_type.as_deref(),
                transport_mime_type: self.receipt.transport_mime_type.as_deref(),
            },
            &self.bytes,
        )
    }
    /// Background sanitization can only consume the exact matching group
    /// download. No raw bytes, synthetic file ID, or path can escape.
    pub fn sanitize_group_preview(
        self,
        plan: &HistoryPartDownloadPlan,
    ) -> Result<GroupHistoryPreview> {
        if plan.0.group.is_none() || !self.matches_preview_plan(plan) {
            return Err(Error::Conflict);
        }
        Ok(GroupHistoryPreview {
            nonce: self.nonce,
            preview: self.sanitized_preview(),
        })
    }
}

impl HistoryFileDownloaded {
    pub fn sanitize_group_preview(
        self,
        plan: &HistoryFileDownloadPlan,
    ) -> Result<GroupHistoryPreview> {
        if plan.0.group.is_none()
            || self.nonce != plan.0.nonce
            || self.receipt.message_id != plan.message_id()
            || self.receipt.file_id != plan.file_id()
            || self.receipt.attachment_id != plan.attachment().attachment_id
        {
            return Err(Error::Conflict);
        }
        Ok(GroupHistoryPreview {
            nonce: self.nonce,
            preview: crate::download_preview::transient_text_image(
                crate::download_preview::PreviewBody {
                    bytes: self.receipt.bytes,
                    sha256: &self.receipt.sha256,
                    mime_type: self.receipt.mime_type.as_deref(),
                    transport_mime_type: self.receipt.transport_mime_type.as_deref(),
                },
                &self.bytes,
            ),
        })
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
fn scope_echoes(plan: &HistoryUrlPlan, doc: &Value) -> Result<()> {
    // Known route echoes only; no inference from a missing local identity.
    account_file_scope(plan.account(), &[doc])?;
    for (field, expected) in [
        ("room_id", plan.account().remote_room.as_deref()),
        ("profile_id", plan.account().remote_profile.as_deref()),
        ("aeon_id", plan.account().remote_profile.as_deref()),
        ("message_id", Some(plan.message_id())),
        ("attachment_id", plan.part.attachment_id.as_deref()),
    ] {
        if doc.get(field).is_some_and(|v| match expected {
            Some(expected) => v.as_str() != Some(expected),
            None => !v.is_null(),
        }) {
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
fn metadata_aliases(plan: &HistoryUrlPlan, part: &Value) -> Result<()> {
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
fn verify_url(
    plan: &HistoryUrlPlan,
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
            let mut parts = message
                .dot_attachments
                .iter()
                .filter(|a| overlaps(&plan.part, a));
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
            let explicit = part.get("attachment_id").filter(|v| !v.is_null());
            let file_aliases =
                [part.get("file_id"), part.pointer("/file/id")].map(|v| v.filter(|v| !v.is_null()));
            let pinned = [
                plan.part.file_id.as_deref(),
                plan.part.attachment_id.as_deref(),
            ];
            let overlaps_pinned = std::iter::once(explicit)
                .chain(file_aliases)
                .flatten()
                .any(|v| v.as_str().is_some_and(|id| pinned.contains(&Some(id))));
            if !overlaps_pinned {
                continue;
            }
            let exact_type = match plan.source() {
                SourceId::Part(id) => {
                    explicit.and_then(Value::as_str) == Some(id)
                        && file_aliases.iter().all(Option::is_none)
                }
                SourceId::File(id) => {
                    file_aliases
                        .iter()
                        .flatten()
                        .any(|v| v.as_str() == Some(id))
                        && file_aliases
                            .iter()
                            .flatten()
                            .all(|v| v.as_str() == Some(id))
                        && explicit.is_none_or(|v| {
                            plan.part
                                .attachment_id
                                .as_deref()
                                .is_some_and(|part_id| v.as_str() == Some(part_id))
                        })
                }
            };
            if !std::ptr::eq(candidate, row)
                || !exact_type
                || selected.replace(part).is_some()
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
    fn resolve_history_url(
        &self,
        plan: &HistoryUrlPlan,
        cancel: &AtomicBool,
    ) -> HistoryPartDownloadResult<DownloadUrl> {
        if !plan.matches_transport(self.account, Adapter::cred(self.account, self.secret)?) {
            return Err(Error::Conflict.into());
        }
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled.into());
        }
        let (verified, wire) = self.verified_history_page_with_wire(None, MAX_PAGE, cancel)?;
        verify_url(plan, verified.proof(), verified.page(), &wire)
    }
    pub(super) fn resolve_history_part(
        &self,
        plan: &HistoryPartDownloadPlan,
        cancel: &AtomicBool,
    ) -> HistoryPartDownloadResult<DownloadUrl> {
        self.resolve_history_url(&plan.0, cancel)
    }
    pub(super) fn resolve_history_file(
        &self,
        plan: &HistoryFileDownloadPlan,
        cancel: &AtomicBool,
    ) -> HistoryPartDownloadResult<DownloadUrl> {
        self.resolve_history_url(&plan.0, cancel)
    }
    fn download_history_file(
        &self,
        plan: &HistoryFileDownloadPlan,
        cancel: &AtomicBool,
    ) -> HistoryPartDownloadResult<HistoryFileDownloaded> {
        let url = self.resolve_history_file(plan, cancel)?;
        Ok(finish_history_file(self, plan, url, cancel)?)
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
        || !plan
            .0
            .matches_transport(http.account, Adapter::cred(http.account, http.secret)?)
    {
        return Err(Error::Conflict);
    }
    let body = fetch_file_body(http, url, cancel)?;
    Ok(HistoryPartDownloaded {
        nonce: plan.0.nonce,
        receipt: HistoryPartReceipt {
            message_id: plan.message_id().to_owned(),
            attachment_id: plan.attachment_id().to_owned(),
            bytes: body.bytes.len(),
            sha256: body.sha256,
            mime_type: body.mime_type,
            transport_mime_type: body.transport_mime_type,
            room_declared_mime_type: body.room_declared_mime_type,
        },
        bytes: zeroize::Zeroizing::new(body.bytes),
    })
}
pub(super) fn finish_history_file(
    http: &DotHttp<'_>,
    plan: &HistoryFileDownloadPlan,
    url: DownloadUrl,
    cancel: &AtomicBool,
) -> Result<HistoryFileDownloaded> {
    if url.send_bearer
        || !plan
            .0
            .matches_transport(http.account, Adapter::cred(http.account, http.secret)?)
    {
        return Err(Error::Conflict);
    }
    let body = fetch_file_body(http, url, cancel)?;
    Ok(HistoryFileDownloaded {
        nonce: plan.0.nonce,
        receipt: HistoryFileReceipt {
            message_id: plan.message_id().to_owned(),
            file_id: plan.file_id().to_owned(),
            attachment_id: plan.attachment().attachment_id.clone(),
            bytes: body.bytes.len(),
            sha256: body.sha256,
            mime_type: body.mime_type,
            transport_mime_type: body.transport_mime_type,
            room_declared_mime_type: body.room_declared_mime_type,
        },
        bytes: zeroize::Zeroizing::new(body.bytes),
    })
}
impl Adapter {
    /// Explicit alternative for an existing exact file ID when a current
    /// verified history row carries an allowed storage URL.
    pub fn dot_download_history_file(
        &self,
        a: &Account,
        secret: Option<&str>,
        plan: &HistoryFileDownloadPlan,
        cancel: &AtomicBool,
    ) -> HistoryPartDownloadResult<HistoryFileDownloaded> {
        DotHttp::new(self, a, secret)?.download_history_file(plan, cancel)
    }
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
        nonce: plan.0.nonce,
        receipt: HistoryPartReceipt {
            message_id: plan.message_id().to_owned(),
            attachment_id: plan.attachment_id().to_owned(),
            bytes: bytes.len(),
            sha256,
            mime_type: Some("application/octet-stream".into()),
            transport_mime_type: Some("application/octet-stream".into()),
            room_declared_mime_type: None,
        },
        bytes: zeroize::Zeroizing::new(bytes),
    })
}

/// Synthetic native save fixture for the distinct known-file review only.
#[cfg(feature = "desktop-smoke")]
#[doc(hidden)]
pub fn history_file_downloaded_for_desktop_fixture(
    plan: &HistoryFileDownloadPlan,
    bytes: Vec<u8>,
) -> Result<HistoryFileDownloaded> {
    if bytes.len() as u64 > MAX_DOWNLOAD {
        return Err(Error::Limit);
    }
    let sha256 = ring::digest::digest(&ring::digest::SHA256, &bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Ok(HistoryFileDownloaded {
        nonce: plan.0.nonce,
        receipt: HistoryFileReceipt {
            message_id: plan.message_id().to_owned(),
            file_id: plan.file_id().to_owned(),
            attachment_id: plan.attachment().attachment_id.clone(),
            bytes: bytes.len(),
            sha256,
            mime_type: Some("application/octet-stream".into()),
            transport_mime_type: Some("application/octet-stream".into()),
            room_declared_mime_type: None,
        },
        bytes: zeroize::Zeroizing::new(bytes),
    })
}

/// Synthetic native public group preview fixture. Never changes production transport.
#[cfg(feature = "desktop-smoke")]
#[doc(hidden)]
pub fn group_history_part_preview_for_desktop_fixture(
    plan: &HistoryPartDownloadPlan,
    bytes: Vec<u8>,
) -> Result<GroupHistoryPreview> {
    history_part_preview_fixture_body(plan, bytes)?.sanitize_group_preview(plan)
}
/// Synthetic native Direct part preview fixture, same exact body-only parser.
#[cfg(feature = "desktop-smoke")]
#[doc(hidden)]
pub fn direct_history_part_preview_for_desktop_fixture(
    plan: &HistoryPartDownloadPlan,
    bytes: Vec<u8>,
) -> Result<DirectHistoryPartPreview> {
    history_part_preview_fixture_body(plan, bytes)?.sanitize_direct_preview(plan)
}
#[cfg(feature = "desktop-smoke")]
fn history_part_preview_fixture_body(
    plan: &HistoryPartDownloadPlan,
    bytes: Vec<u8>,
) -> Result<HistoryPartDownloaded> {
    let mut item = history_part_downloaded_for_desktop_fixture(plan, bytes)?;
    let declared = plan.attachment().mime_type.as_deref();
    item.receipt.mime_type = effective_download_mime(
        Some("application/octet-stream"),
        true,
        declared,
        &item.bytes,
    );
    item.receipt.room_declared_mime_type = declared.map(str::to_owned);
    Ok(item)
}
/// Synthetic native public group preview fixture. Never changes production transport.
#[cfg(feature = "desktop-smoke")]
#[doc(hidden)]
pub fn group_history_file_preview_for_desktop_fixture(
    plan: &HistoryFileDownloadPlan,
    bytes: Vec<u8>,
) -> Result<GroupHistoryPreview> {
    let mut item = history_file_downloaded_for_desktop_fixture(plan, bytes)?;
    let declared = plan.attachment().mime_type.as_deref();
    item.receipt.mime_type = effective_download_mime(
        Some("application/octet-stream"),
        true,
        declared,
        &item.bytes,
    );
    item.receipt.room_declared_mime_type = declared.map(str::to_owned);
    item.sanitize_group_preview(plan)
}
