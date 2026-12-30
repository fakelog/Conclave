//! Explicit generic Dot room attachment upload. The room multipart wire
//! shape is independently documented by Beeper chatgpt-dots media.go and
//! also matches our sanitized-image route. The previous BotArk signed
//! storage implementation is an explicit separate generic-only transport, never a fallback. Raw files: the
//! caller must review their exact bytes/recipient/name before authorizing.
//! No network requests are made by preparation or approval.
use crate::Id;
use crate::provider::{path, validate_endpoint, validate_proxy};
use crate::{
    Account, Credentials, Delivery, DotFileJournal, Error, MAX_TEXT, Message, Provider, Result,
    Role, SendOutcome, Snapshot, Store,
    attachment::{ImageReceipt, PreparedImage},
};
use reqwest::blocking::Body;
use reqwest::blocking::{
    Client, RequestBuilder, Response,
    multipart::{Form, Part},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    io::{Cursor, Read},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use url::Url;
use zeroize::Zeroizing;

pub const MAX_FILES: usize = 8;
pub const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_BATCH_BYTES: u64 = 32 * 1024 * 1024;
const MAX_RESPONSE: u64 = 1024 * 1024;

/// The display name is independently chosen and reviewed by the user. Never
/// derive it from, or send, an arbitrary local source path.
pub struct FileSelection<'a> {
    pub path: &'a Path,
    pub name: &'a str,
    pub mime_type: &'a str,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileReceipt {
    pub name: String,
    pub mime_type: String,
    pub bytes: u64,
    pub sha256: String,
    /// Only the mixed assembler can provide sanitized image bytes. Absent on
    /// legacy generic receipts (old serialization/digest unchanged); a new
    /// mixed receipt is not guaranteed readable by older Conclave versions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sanitized_image: Option<ImageReceipt>,
}
impl FileReceipt {
    pub fn validate(&self) -> Result<()> {
        if !valid_name(&self.name)
            || self.bytes == 0
            || self.bytes > MAX_FILE_BYTES
            || self.sha256.len() != 64
            || !self
                .sha256
                .bytes()
                .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
        {
            return Err(Error::Invalid("Dot file metadata"));
        }
        match &self.sanitized_image {
            None if valid_mime(&self.mime_type) => {}
            Some(image)
                if self.mime_type == "image/png"
                    && self.name.ends_with(".png")
                    && image.bytes as u64 == self.bytes
                    && image.sha256 == self.sha256 =>
            {
                image.validate()?
            }
            _ => return Err(Error::Invalid("Dot file MIME or sanitized image metadata")),
        }
        Ok(())
    }
}
fn valid_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 200
        && s.trim() == s
        && !s.starts_with('.')
        && !s.ends_with('.')
        && !s.chars().any(|c| {
            c.is_control()
                || matches!(
                    c,
                    '/' | '\\'
                        | ':'
                        | '\u{202e}'
                        | '\u{202d}'
                        | '\u{2066}'
                        | '\u{2067}'
                        | '\u{2068}'
                        | '\u{2069}'
                )
        })
}
/// Validate the proposed upload metadata before local file reading.
pub fn validate_selection_metadata(name: &str, mime: &str) -> Result<()> {
    if !valid_name(name) || !valid_mime(mime) {
        return Err(Error::Invalid("Dot file selection"));
    }
    Ok(())
}
fn valid_mime(s: &str) -> bool {
    let Some((kind, subtype)) = s.split_once('/') else {
        return false;
    };
    matches!(kind, "application" | "text" | "video" | "audio")
        && !subtype.is_empty()
        && s.len() <= 127
        && subtype.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'+' | b'-' | b'_')
        })
}
fn target(a: &Account) -> Result<&str> {
    a.validate()?;
    if a.provider != Provider::Dot {
        return Err(Error::Unsupported);
    }
    let profile = a
        .remote_profile
        .as_deref()
        .filter(|s| crate::dot::valid_id(s))
        .ok_or(Error::Invalid("select exact Dot profile"))?;
    let room = a
        .remote_room
        .as_deref()
        .filter(|s| crate::dot::valid_id(s))
        .ok_or(Error::Invalid("select exact Dot room"))?;
    let _ = profile;
    Ok(room)
}
fn hash(bytes: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
/// image 0.25 recognizes PNM/PAM from its first two bytes alone.
/// A reviewed, UTF-8 text report beginning "P1:"…"P7:" cannot be PNM:
/// the pinned decoder requires a numeric/whitespace/comment header (P1–P6)
/// or a newline immediately after P7. Do not classify such plain text as an
/// image. Keep every other image guess, including ambiguous PNM, blocked.
fn requires_image_preparation(bytes: &[u8], mime: &str) -> bool {
    match image::guess_format(bytes) {
        Ok(image::ImageFormat::Pnm)
            if mime.starts_with("text/")
                && bytes.get(2) == Some(&b':')
                && std::str::from_utf8(bytes).is_ok_and(|text| {
                    !text
                        .chars()
                        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
                }) =>
        {
            false
        }
        Ok(_) => true,
        Err(_) => false,
    }
}

pub struct PreparedFiles {
    account: Account,
    receipts: Vec<FileReceipt>,
    contents: Vec<Zeroizing<Vec<u8>>>,
}
pub struct ApprovedFiles {
    prepared: PreparedFiles,
    message: Message,
    // Only the separate combined reply-file claim can mint this field.
    reply_target: Option<Message>,
}
impl PreparedFiles {
    pub fn open(
        scope: &crate::workspace::Scope,
        account: &Account,
        selected: &[FileSelection<'_>],
        explicit_read_approval: bool,
    ) -> Result<Self> {
        Self::open_with_reader(account, selected, explicit_read_approval, |path, limit| {
            scope.read_bytes(path, true, limit)
        })
    }
    /// Only exact paths returned from an explicit native chooser. No broad
    /// parent directory is approved, and no symlink/regular-file fallback.
    /// The caller retains and compares its chosen path list before this read.
    pub fn open_picker_selection(
        account: &Account,
        selected: &[FileSelection<'_>],
        chosen_paths: &[std::path::PathBuf],
        explicit_read_approval: bool,
    ) -> Result<Self> {
        if selected.len() != chosen_paths.len()
            || chosen_paths.iter().collect::<BTreeSet<_>>().len() != chosen_paths.len()
            || selected.iter().zip(chosen_paths).any(|(s, p)| {
                s.path != p
                    || !p.is_absolute()
                    || p.components().any(|c| {
                        matches!(
                            c,
                            std::path::Component::ParentDir | std::path::Component::CurDir
                        )
                    })
            })
        {
            return Err(Error::Conflict);
        }
        Self::open_with_reader(account, selected, explicit_read_approval, |path, limit| {
            let file = crate::workspace::read_pinned(path)?;
            let mut bytes = Vec::new();
            file.take(limit + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| Error::Local)?;
            if bytes.len() as u64 > limit {
                return Err(Error::Limit);
            }
            Ok(bytes)
        })
    }
    fn open_with_reader(
        account: &Account,
        selected: &[FileSelection<'_>],
        explicit_read_approval: bool,
        mut read: impl FnMut(&Path, u64) -> Result<Vec<u8>>,
    ) -> Result<Self> {
        target(account)?;
        if !explicit_read_approval {
            return Err(Error::Conflict);
        }
        if selected.is_empty() || selected.len() > MAX_FILES {
            return Err(Error::Limit);
        }
        let mut names = BTreeSet::new();
        for selection in selected {
            if !valid_name(selection.name)
                || !valid_mime(selection.mime_type)
                || !names.insert(selection.name)
            {
                return Err(Error::Invalid("Dot file selection"));
            }
        }
        let mut out = Self {
            account: account.clone(),
            receipts: Vec::new(),
            contents: Vec::new(),
        };
        let mut remaining = MAX_BATCH_BYTES;
        for selection in selected {
            let bytes = Zeroizing::new(read(selection.path, MAX_FILE_BYTES.min(remaining))?);
            if bytes.is_empty() {
                return Err(Error::Invalid("empty Dot file"));
            }
            // Supported image payloads continue through the separate, sanitized
            // image workflow; no generic binary bypass of that workflow.
            if requires_image_preparation(bytes.as_slice(), selection.mime_type) {
                return Err(Error::Invalid("use image preparation for images"));
            }
            let bytes_len = bytes.len() as u64;
            remaining = remaining.checked_sub(bytes_len).ok_or(Error::Limit)?;
            let receipt = FileReceipt {
                name: selection.name.into(),
                mime_type: selection.mime_type.into(),
                bytes: bytes_len,
                sha256: hash(bytes.as_slice()),
                sanitized_image: None,
            };
            receipt.validate()?;
            out.receipts.push(receipt);
            out.contents.push(bytes);
        }
        Ok(out)
    }
    pub fn target(&self) -> &Account {
        &self.account
    }
    pub fn receipts(&self) -> &[FileReceipt] {
        &self.receipts
    }
    /// Consume one reviewed batch, pinned to the exact journaled user turn.
    pub fn approve(
        self,
        account: &Account,
        latest: &Message,
        reviewed_receipts: &[FileReceipt],
        explicit_send_approval: bool,
    ) -> Result<ApprovedFiles> {
        target(account)?;
        if !explicit_send_approval
            || account != &self.account
            || reviewed_receipts != self.receipts
            || latest.role != Role::User
            || latest.delivery != Delivery::Sending
            || latest.text.len() > MAX_TEXT
            || latest.image.is_some()
            || latest.dot_image_approval.is_some()
            || latest.dot_reply_send.is_some()
            || !latest.dot_attachments.is_empty()
            || latest.dot_file_upload.as_ref().is_none_or(|j| {
                !j.matches(account, &latest.text, reviewed_receipts)
                    .unwrap_or(false)
            })
        {
            return Err(Error::Conflict);
        }
        Ok(ApprovedFiles {
            prepared: self,
            message: latest.clone(),
            reply_target: None,
        })
    }
}
/// One ordered immutable attachment source. Generic contents must originate
/// from the unchanged generic reader; images must be actual PreparedImage
/// values produced by the bounded PNG/JPEG sanitizer, not caller-supplied
/// raw bytes or a fabricated receipt. A JPEG becomes a reviewed PNG.
pub enum MixedAttachment {
    Generic(Box<PreparedFiles>),
    SanitizedImage { name: String, image: PreparedImage },
}
impl MixedAttachment {
    pub fn generic(files: PreparedFiles) -> Self {
        Self::Generic(Box::new(files))
    }
}
pub struct MixedPreparedFiles {
    prepared: PreparedFiles,
    generation: Id,
    lifecycle_revision: Option<Id>,
    caption: Zeroizing<String>,
}
/// Exact displayed caption, receipt order, affirmative send approval and
/// current in-memory owner/worker lease set.
#[derive(Clone, Copy)]
pub struct MixedBatchReview<'a> {
    pub caption: &'a str,
    pub receipts: &'a [FileReceipt],
    pub explicit_confirm: bool,
    pub blocked: &'a BTreeSet<Id>,
}
pub struct MixedFileClaim {
    approved: ApprovedFiles,
    generation: Id,
}
/// This one-shot worker owns only the exact claimed message/account and
/// targeted credential, never the whole Snapshot or credential vault.
pub struct MixedFileWorker {
    approved: ApprovedFiles,
    account: Account,
    message: Message,
    secret: Zeroizing<String>,
}
fn mixed_route<'a>(state: &'a Snapshot, id: Id, blocked: &BTreeSet<Id>) -> Result<&'a Account> {
    crate::room_dispatch_fence::require_direct_write_idle(state, id)?;
    let account = state
        .active_account(id, crate::active_route::RouteUse::Direct)?
        .account();
    target(account)?;
    if state
        .accounts
        .iter()
        .filter(|other| other.id == id || crate::room_dispatch_fence::dot_alias(account, other))
        .any(|other| blocked.contains(&other.id))
    {
        return Err(Error::Conflict);
    }
    Ok(account)
}
impl MixedPreparedFiles {
    /// Assemble already-read immutable data only; no filesystem, approval,
    /// persistence or provider calls. Must contain at least one sanitized
    /// image, keeping ordinary generic-only preparations on the old path.
    pub fn prepare(
        state: &Snapshot,
        credentials: &Credentials,
        id: Id,
        caption: &str,
        parts: Vec<MixedAttachment>,
        blocked: &BTreeSet<Id>,
    ) -> Result<Self> {
        if parts.is_empty() || parts.len() > MAX_FILES || caption.len() > MAX_TEXT {
            return Err(Error::Limit);
        }
        let account = mixed_route(state, id, blocked)?.clone();
        let generation = credentials.generation(id).ok_or(Error::MissingCredential)?;
        let mut prepared = PreparedFiles {
            account,
            receipts: Vec::new(),
            contents: Vec::new(),
        };
        let mut names = BTreeSet::new();
        let mut total = 0u64;
        let mut image_count = 0usize;
        for part in parts {
            let entries = match part {
                MixedAttachment::Generic(files) => {
                    if files.account != prepared.account
                        || files.receipts.is_empty()
                        || files.receipts.len() != files.contents.len()
                        || files
                            .receipts
                            .iter()
                            .any(|receipt| receipt.sanitized_image.is_some())
                    {
                        return Err(Error::Conflict);
                    }
                    files
                        .receipts
                        .into_iter()
                        .zip(files.contents)
                        .collect::<Vec<_>>()
                }
                MixedAttachment::SanitizedImage { name, image } => {
                    let receipt = image.receipt().clone();
                    receipt.validate()?;
                    let bytes = Zeroizing::new(image.png().to_vec());
                    if image::guess_format(&bytes).ok() != Some(image::ImageFormat::Png)
                        || bytes.len() != receipt.bytes
                        || hash(&bytes) != receipt.sha256
                    {
                        return Err(Error::Conflict);
                    }
                    image_count += 1;
                    vec![(
                        FileReceipt {
                            name,
                            mime_type: "image/png".into(),
                            bytes: receipt.bytes as u64,
                            sha256: receipt.sha256.clone(),
                            sanitized_image: Some(receipt),
                        },
                        bytes,
                    )]
                }
            };
            for (receipt, bytes) in entries {
                receipt.validate()?;
                if receipt.bytes != bytes.len() as u64
                    || receipt.sha256 != hash(&bytes)
                    || !names.insert(receipt.name.clone())
                {
                    return Err(Error::Conflict);
                }
                total = total.checked_add(receipt.bytes).ok_or(Error::Limit)?;
                if total > MAX_BATCH_BYTES || prepared.receipts.len() >= MAX_FILES {
                    return Err(Error::Limit);
                }
                prepared.receipts.push(receipt);
                prepared.contents.push(bytes);
            }
        }
        if image_count == 0 {
            return Err(Error::Invalid("mixed batch requires sanitized image"));
        }
        Ok(Self {
            prepared,
            generation,
            lifecycle_revision: state.account_lifecycle_revision(id)?,
            caption: Zeroizing::new(caption.to_owned()),
        })
    }
    pub fn target(&self) -> &Account {
        &self.prepared.account
    }
    pub fn caption(&self) -> &str {
        self.caption.as_str()
    }
    pub fn receipts(&self) -> &[FileReceipt] {
        &self.prepared.receipts
    }
    pub fn matches_current(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        review: &MixedBatchReview<'_>,
    ) -> bool {
        let account = &self.prepared.account;
        mixed_route(state, account.id, review.blocked).is_ok_and(|current| current == account)
            && credentials.generation(account.id) == Some(self.generation)
            && state
                .account_lifecycle_revision(account.id)
                .is_ok_and(|revision| revision == self.lifecycle_revision)
            && review.caption == self.caption.as_str()
            && review.receipts == self.prepared.receipts
    }
    /// One explicit reviewed claim. Existing durable file journal and claim
    /// path persist before any worker authority escapes. Bytes remain private.
    pub fn claim(
        self,
        store: &Store,
        state: &mut Snapshot,
        credentials: &Credentials,
        review: &MixedBatchReview<'_>,
    ) -> Result<MixedFileClaim> {
        if !review.explicit_confirm || !self.matches_current(state, credentials, review) {
            return Err(Error::Conflict);
        }
        let account = self.prepared.account.clone();
        let journal = DotFileJournal::new(&account, review.caption, review.receipts)?;
        let message = Message::new_dot_file(&account, review.caption.to_owned(), journal)?;
        let approved = self
            .prepared
            .approve(&account, &message, review.receipts, true)?;
        store.claim_dot_file_message(state, account.id, message)?;
        Ok(MixedFileClaim {
            approved,
            generation: self.generation,
        })
    }
}
impl MixedFileClaim {
    pub fn message(&self) -> &Message {
        &self.approved.message
    }
    /// Acquire the current exact direct route and credential just before
    /// handing one worker to the executor. The durable Sending row prevents
    /// local ownership switches; caller tracks cancellation and generation
    /// changes while the worker is active. On error, settle the existing
    /// Sending journal as Unknown rather than trying a new claim.
    pub fn authorize(
        self,
        state: &Snapshot,
        credentials: &Credentials,
        blocked: &BTreeSet<Id>,
    ) -> Result<MixedFileWorker> {
        let account = &self.approved.prepared.account;
        let current = state
            .active_account(account.id, crate::active_route::RouteUse::Direct)?
            .account();
        if current != account
            || credentials.generation(account.id) != Some(self.generation)
            || state.messages(account.id).last() != Some(&self.approved.message)
            || state
                .accounts
                .iter()
                .filter(|other| {
                    other.id == account.id || crate::room_dispatch_fence::dot_alias(account, other)
                })
                .any(|other| {
                    blocked.contains(&other.id)
                        || (other.id != account.id
                            && crate::room_dispatch_fence::pending_account(state, other.id))
                })
        {
            return Err(Error::Conflict);
        }
        let secret = credentials
            .get(account.id)
            .ok_or(Error::MissingCredential)?;
        let account = current.clone();
        let message = self.approved.message.clone();
        Ok(MixedFileWorker {
            approved: self.approved,
            account,
            message,
            secret,
        })
    }
}
impl MixedFileWorker {
    pub fn message(&self) -> &Message {
        &self.message
    }
    pub fn send_report(self, cancel: &AtomicBool) -> FileSendReport {
        self.approved.send_report(
            &self.account,
            &self.message,
            Some(self.secret.as_str()),
            cancel,
        )
    }
    /// Fixed synthetic challenge for a genuinely admitted desktop worker.
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    #[doc(hidden)]
    pub fn challenge_before_transport_fixture(self) -> Result<FileSendReport> {
        self.approved.challenge_before_transport_fixture(
            &self.account,
            &self.message,
            self.secret.as_str(),
        )
    }
    /// Desktop synthetic fixture only. Deterministically generates the
    /// exact claimed worker's preflight cancellation report without calling
    /// any transport or creating a client. Cannot produce successful ACK.
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    pub fn cancelled_before_transport_fixture(self) -> FileSendReport {
        FileProgress::new(self.approved.prepared.receipts.len(), &self.message)
            .finish(Err(Error::Cancelled))
    }
    #[cfg(test)]
    fn send_fixture(self, cancel: &AtomicBool, root: Url) -> FileSendReport {
        self.approved.send_room_inner_report(
            &self.account,
            &self.message,
            Some(self.secret.as_str()),
            cancel,
            root,
        )
    }
}

/// Independent explicit generic reply+files preparation. Text-only reply and
/// ordinary/sanitized file builders cannot consume this combined intent.
pub struct ReplyFilePrepared {
    draft: crate::dot_reply_send::ReplyDraft,
    prepared: PreparedFiles,
    caption: Zeroizing<String>,
    aliases: Vec<Account>,
}
#[derive(Clone, Copy)]
pub struct ReplyFileReview<'a> {
    pub target: Id,
    pub caption: &'a str,
    pub receipts: &'a [FileReceipt],
    pub explicit_confirm: bool,
    pub blocked: &'a BTreeSet<Id>,
}
pub struct ReplyFileClaim {
    draft: crate::dot_reply_send::ReplyDraft,
    aliases: Vec<Account>,
    approved: ApprovedFiles,
}
pub struct ReplyFileWorker {
    claim: ReplyFileClaim,
    secret: Zeroizing<String>,
}
pub struct ReplyFileCompletion {
    draft: crate::dot_reply_send::ReplyDraft,
    aliases: Vec<Account>,
    expected: Message,
    credential_sha: Option<ring::digest::Digest>,
    report: FileSendReport,
}
fn reply_file_aliases(state: &Snapshot, account: &Account) -> Vec<Account> {
    state
        .accounts
        .iter()
        .filter(|other| crate::room_dispatch_fence::dot_alias(account, other))
        .cloned()
        .collect()
}
/// The claim itself is the sole allowed pending row. Reject a new direct or
/// alias claim, observer lease, schedule or Native work before authorization.
fn reply_file_claim_current(
    state: &Snapshot,
    credentials: &Credentials,
    draft: &crate::dot_reply_send::ReplyDraft,
    aliases: &[Account],
    message: &Message,
    blocked: &BTreeSet<Id>,
) -> bool {
    let account = draft.account();
    let id = account.id;
    draft.current(state, credentials)
        && reply_file_aliases(state, account) == aliases
        && state.messages(id).last() == Some(message)
        && !blocked.contains(&id)
        && !crate::room_dispatch_fence::active_wire_claim(state, id)
        && !state.messages(id).iter().any(|row| {
            row.id != message.id && matches!(row.delivery, Delivery::Pending | Delivery::Sending)
        })
        && !state
            .saved_sessions
            .values()
            .filter(|c| c.account == id)
            .any(|c| {
                c.messages
                    .iter()
                    .any(|row| matches!(row.delivery, Delivery::Pending | Delivery::Sending))
            })
        && !state
            .schedules
            .iter()
            .any(|s| s.target.id == id && s.pending())
        && !aliases.iter().any(|other| {
            blocked.contains(&other.id)
                || crate::room_dispatch_fence::pending_account(state, other.id)
        })
}
impl ReplyFilePrepared {
    pub fn prepare(
        state: &Snapshot,
        credentials: &Credentials,
        draft: crate::dot_reply_send::ReplyDraft,
        prepared: PreparedFiles,
        caption: &str,
        blocked: &BTreeSet<Id>,
    ) -> Result<Self> {
        let account = mixed_route(state, draft.account_id(), blocked)?;
        if caption.len() > MAX_TEXT
            || account != draft.account()
            || &prepared.account != account
            || !draft.current(state, credentials)
            || prepared.receipts.is_empty()
            || prepared.receipts.len() != prepared.contents.len()
            || prepared
                .receipts
                .iter()
                .any(|file| file.sanitized_image.is_some())
        {
            return Err(Error::Conflict);
        }
        Ok(Self {
            aliases: reply_file_aliases(state, account),
            draft,
            prepared,
            caption: Zeroizing::new(caption.to_owned()),
        })
    }
    pub fn account(&self) -> &Account {
        self.draft.account()
    }
    pub fn target_id(&self) -> Id {
        self.draft.target_id()
    }
    pub fn target_preview(&self) -> String {
        self.draft.preview()
    }
    pub fn caption(&self) -> &str {
        self.caption.as_str()
    }
    pub fn receipts(&self) -> &[FileReceipt] {
        &self.prepared.receipts
    }
    pub fn matches_current(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        review: &ReplyFileReview<'_>,
    ) -> bool {
        mixed_route(state, self.account().id, review.blocked).is_ok_and(|a| a == self.account())
            && self.draft.current(state, credentials)
            && reply_file_aliases(state, self.account()) == self.aliases
            && review.target == self.target_id()
            && review.caption == self.caption()
            && review.receipts == self.receipts()
    }
    pub fn claim(
        self,
        store: &Store,
        state: &mut Snapshot,
        credentials: &Credentials,
        review: &ReplyFileReview<'_>,
    ) -> Result<ReplyFileClaim> {
        if !review.explicit_confirm || !self.matches_current(state, credentials, review) {
            return Err(Error::Conflict);
        }
        let account = self.account().clone();
        let message = Message::new_dot_reply_file(
            &account,
            review.caption.to_owned(),
            review.receipts,
            self.draft.target(),
        )?;
        let approved = ApprovedFiles {
            prepared: self.prepared,
            message: message.clone(),
            reply_target: Some(self.draft.target().clone()),
        };
        store.claim_dot_reply_file_message(state, account.id, message, self.draft.target())?;
        Ok(ReplyFileClaim {
            draft: self.draft,
            aliases: self.aliases,
            approved,
        })
    }
}
impl ReplyFileClaim {
    pub fn message(&self) -> &Message {
        &self.approved.message
    }
    fn fail(self, error: Error) -> ReplyFileCompletion {
        let expected = self.approved.message.clone();
        let report =
            FileProgress::new(self.approved.prepared.receipts.len(), &expected).finish(Err(error));
        ReplyFileCompletion {
            draft: self.draft,
            aliases: self.aliases,
            expected,
            credential_sha: None,
            report,
        }
    }
    /// Failed authorization returns a completion for that same durable
    /// Sending row, not a reusable request.
    pub fn authorize(
        self,
        state: &Snapshot,
        credentials: &Credentials,
        blocked: &BTreeSet<Id>,
    ) -> std::result::Result<ReplyFileWorker, Box<ReplyFileCompletion>> {
        if !reply_file_claim_current(
            state,
            credentials,
            &self.draft,
            &self.aliases,
            &self.approved.message,
            blocked,
        ) {
            return Err(Box::new(self.fail(Error::Conflict)));
        }
        let Some(secret) = credentials.get(self.draft.account_id()) else {
            return Err(Box::new(self.fail(Error::MissingCredential)));
        };
        Ok(ReplyFileWorker {
            claim: self,
            secret,
        })
    }
    pub fn cancel_before_transport(self) -> ReplyFileCompletion {
        self.fail(Error::Cancelled)
    }
}
impl ReplyFileWorker {
    pub fn message(&self) -> &Message {
        self.claim.message()
    }
    pub fn send(self, cancel: &AtomicBool) -> ReplyFileCompletion {
        let Self { claim, secret } = self;
        let ReplyFileClaim {
            draft,
            aliases,
            approved,
        } = claim;
        let expected = approved.message.clone();
        let credential_sha = Some(ring::digest::digest(
            &ring::digest::SHA256,
            secret.as_bytes(),
        ));
        let report =
            approved.send_report(draft.account(), &expected, Some(secret.as_str()), cancel);
        ReplyFileCompletion {
            draft,
            aliases,
            expected,
            credential_sha,
            report,
        }
    }
    /// Fixed synthetic challenge for a genuinely admitted desktop worker.
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    #[doc(hidden)]
    pub fn challenge_before_transport_fixture(self) -> Result<ReplyFileCompletion> {
        let Self { claim, secret } = self;
        let ReplyFileClaim {
            draft,
            aliases,
            approved,
        } = claim;
        let expected = approved.message.clone();
        let credential_sha = Some(ring::digest::digest(
            &ring::digest::SHA256,
            secret.as_bytes(),
        ));
        let report = approved.challenge_before_transport_fixture(
            draft.account(),
            &expected,
            secret.as_str(),
        )?;
        Ok(ReplyFileCompletion {
            draft,
            aliases,
            expected,
            credential_sha,
            report,
        })
    }
    /// Native fixture only: same durable claim, deterministic preflight
    /// cancellation, no Adapter creation or provider traffic.
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    #[doc(hidden)]
    pub fn cancelled_before_transport_fixture(self) -> ReplyFileCompletion {
        self.claim.fail(Error::Cancelled)
    }
    #[cfg(test)]
    fn send_fixture(self, cancel: &AtomicBool, root: Url) -> ReplyFileCompletion {
        let Self { claim, secret } = self;
        let ReplyFileClaim {
            draft,
            aliases,
            approved,
        } = claim;
        let expected = approved.message.clone();
        let credential_sha = Some(ring::digest::digest(
            &ring::digest::SHA256,
            secret.as_bytes(),
        ));
        let report = approved.send_room_inner_report(
            draft.account(),
            &expected,
            Some(secret.as_str()),
            cancel,
            root,
        );
        ReplyFileCompletion {
            draft,
            aliases,
            expected,
            credential_sha,
            report,
        }
    }
}
impl ReplyFileCompletion {
    pub fn message(&self) -> &Message {
        &self.expected
    }
    pub fn diagnostic(&self) -> Option<&FileSendDiagnostic> {
        self.report.diagnostic()
    }
    /// Current local claim evidence only; caller must also validate the
    /// original worker route and lease before retiring that worker.
    pub fn current_dot_challenge_account(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
    ) -> Option<Id> {
        let id = self.draft.account_id();
        (self.report.reported_dot_challenge_for(&self.expected)
            && self
                .expected
                .dot_file_upload
                .as_ref()
                .is_some_and(|j| j.reply_intent.is_some())
            && current_file_claim_row(state, id, &self.expected)
            && reply_file_claim_current(
                state,
                credentials,
                &self.draft,
                &self.aliases,
                &self.expected,
                &BTreeSet::new(),
            )
            && self.credential_sha.as_ref().is_some_and(|digest| {
                credentials.get(id).is_some_and(|secret| {
                    ring::digest::digest(&ring::digest::SHA256, secret.as_bytes()).as_ref()
                        == digest.as_ref()
                })
            }))
        .then_some(id)
    }
    /// A stale/cancelled owner may only downgrade the exact completion.
    /// Never fabricate an ACK or convert an existing failure into success.
    pub fn invalidate_route(mut self) -> Self {
        if self.report.result.is_ok() {
            self.report.result = Err(Error::Conflict);
        }
        self
    }
}
impl Store {
    /// Only this opaque completion may settle the combined intent. Stale
    /// route/target/credential or ambiguous remote receipt becomes Unknown.
    pub fn finish_dot_reply_files(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        completion: ReplyFileCompletion,
    ) -> Result<SendOutcome> {
        let ReplyFileCompletion {
            draft,
            aliases,
            expected,
            credential_sha,
            report,
        } = completion;
        let id = draft.account_id();
        if !report.matches(&expected)
            || expected
                .dot_file_upload
                .as_ref()
                .is_none_or(|j| j.reply_intent.is_none())
            || !state.messages(id).iter().any(|row| row == &expected)
        {
            return Err(Error::Conflict);
        }
        let (mut result, diagnostic) = report.split();
        if result.is_ok()
            && (!reply_file_claim_current(
                state,
                credentials,
                &draft,
                &aliases,
                &expected,
                &BTreeSet::new(),
            ) || !credential_sha.as_ref().is_some_and(|digest| {
                credentials.get(id).is_some_and(|key| {
                    ring::digest::digest(&ring::digest::SHA256, key.as_bytes()).as_ref()
                        == digest.as_ref()
                })
            }))
        {
            result = Err(Error::Conflict);
        }
        self.finish_dot_file_message_inner(state, id, &expected, result, diagnostic)
    }
}

/// Only bounded counts and closed categories; no filenames, request bodies,
/// provider diagnostic strings, remote identifiers, URLs or credentials.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileSendPhase {
    Preflight,
    Multipart,
    SignedInitialize,
    SignedStoragePut,
    SignedFinalize,
    BeforeMessage,
    MessagePost,
    MessageReceipt,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileFailureCause {
    Http(u16),
    Challenge,
    Transport,
    Protocol,
    Cancelled,
    Invalid,
    Conflict,
    Limit,
    Local,
    MissingCredential,
    Unsupported,
}
impl FileFailureCause {
    fn from_error(e: &Error) -> Self {
        match e {
            Error::Http(code) if (100..=599).contains(code) => Self::Http(*code),
            Error::Http(_) => Self::Protocol,
            Error::DotChallenge => Self::Challenge,
            Error::Transport => Self::Transport,
            Error::Protocol => Self::Protocol,
            Error::Cancelled => Self::Cancelled,
            Error::Invalid(_) => Self::Invalid,
            Error::Conflict | Error::NotFound | Error::WorkspaceLocked => Self::Conflict,
            Error::Limit => Self::Limit,
            Error::Local => Self::Local,
            Error::MissingCredential => Self::MissingCredential,
            Error::Unsupported => Self::Unsupported,
        }
    }
    fn label(self) -> String {
        match self {
            Self::Http(code) => format!("HTTP {code}"),
            Self::Challenge => "provider challenge (HTTP 403)".into(),
            Self::Transport => "transport or timeout".into(),
            Self::Protocol => "unrecognized or unmatched receipt".into(),
            Self::Cancelled => "cancelled".into(),
            Self::Invalid => "invalid local input".into(),
            Self::Conflict => "target or state changed".into(),
            Self::Limit => "bounded input or response limit".into(),
            Self::Local => "local I/O error".into(),
            Self::MissingCredential => "credential unavailable".into(),
            Self::Unsupported => "unsupported operation".into(),
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileSendDiagnostic {
    pub phase: FileSendPhase,
    pub confirmed_uploads: usize,
    pub total_files: usize,
    pub cause: FileFailureCause,
}
impl FileSendDiagnostic {
    pub fn validate(&self, total: usize) -> Result<()> {
        if total != self.total_files
            || !(1..=MAX_FILES).contains(&total)
            || self.confirmed_uploads > total
            || matches!(self.cause, FileFailureCause::Http(code) if !(100..=599).contains(&code))
        {
            return Err(Error::Conflict);
        }
        let count_ok = match self.phase {
            FileSendPhase::Preflight => self.confirmed_uploads == 0,
            FileSendPhase::Multipart
            | FileSendPhase::SignedInitialize
            | FileSendPhase::SignedStoragePut
            | FileSendPhase::SignedFinalize => self.confirmed_uploads < total,
            FileSendPhase::BeforeMessage
            | FileSendPhase::MessagePost
            | FileSendPhase::MessageReceipt => self.confirmed_uploads == total,
        };
        if !count_ok {
            return Err(Error::Conflict);
        }
        Ok(())
    }
    pub fn message_may_have_been_attempted(&self) -> bool {
        matches!(
            self.phase,
            FileSendPhase::MessagePost | FileSendPhase::MessageReceipt
        )
    }
    pub fn label(&self) -> String {
        let phase = match self.phase {
            FileSendPhase::Preflight => "Room verification/preflight".into(),
            FileSendPhase::Multipart => format!(
                "Multipart upload {}/{}",
                self.confirmed_uploads + 1,
                self.total_files
            ),
            FileSendPhase::SignedInitialize => format!(
                "Signed file initialization {}/{}",
                self.confirmed_uploads + 1,
                self.total_files
            ),
            FileSendPhase::SignedStoragePut => format!(
                "Signed storage PUT {}/{}",
                self.confirmed_uploads + 1,
                self.total_files
            ),
            FileSendPhase::SignedFinalize => format!(
                "Signed file registration {}/{}",
                self.confirmed_uploads + 1,
                self.total_files
            ),
            FileSendPhase::BeforeMessage => "Before final message POST".into(),
            FileSendPhase::MessagePost => "Final message POST".into(),
            FileSendPhase::MessageReceipt => "Final message receipt".into(),
        };
        let delivery = if self.message_may_have_been_attempted() {
            "Final message delivery unconfirmed."
        } else {
            "Final message POST was not attempted by this client."
        };
        format!(
            "{phase}: {}. {}/{} uploads confirmed. {delivery} No automatic retry; uploaded files may remain.",
            self.cause.label(),
            self.confirmed_uploads,
            self.total_files
        )
    }
}
/// Opaque completion of precisely one approved attempt. The Store consumes
/// this to persist a last-attempt diagnostic alongside the original Unknown.
pub struct FileSendReport {
    result: Result<SendOutcome>,
    diagnostic: Option<FileSendDiagnostic>,
    expected: crate::Id,
    approval_sha256: String,
}
impl FileSendReport {
    pub fn diagnostic(&self) -> Option<&FileSendDiagnostic> {
        self.diagnostic.as_ref()
    }
    pub fn into_result(self) -> Result<SendOutcome> {
        self.result
    }
    /// A stale or cancelled original worker cannot accept a remote receipt.
    /// Preserve any actual preceding failure and its bounded diagnostic.
    pub fn invalidate_route(mut self) -> Self {
        if self.result.is_ok() {
            self.result = Err(Error::Conflict);
        }
        self
    }
    /// Exact private transport error for this original Sending attempt,
    /// never a diagnostic from persisted history. The caller must also
    /// prove the current account, original row and worker lease.
    pub fn reported_dot_challenge_for(&self, expected: &Message) -> bool {
        matches!(&self.result, Err(Error::DotChallenge))
            && expected.delivery == Delivery::Sending
            && self.matches(expected)
            && expected.dot_file_upload.as_ref().is_some_and(|journal| {
                self.diagnostic.as_ref().is_some_and(|d| {
                    d.cause == FileFailureCause::Challenge
                        && d.phase != FileSendPhase::SignedStoragePut
                        && d.validate(journal.files.len()).is_ok()
                })
            })
    }
    pub(crate) fn matches(&self, expected: &Message) -> bool {
        self.expected == expected.id
            && expected
                .dot_file_upload
                .as_ref()
                .is_some_and(|j| j.approval_sha256 == self.approval_sha256)
    }
    pub(crate) fn split(self) -> (Result<SendOutcome>, Option<FileSendDiagnostic>) {
        (self.result, self.diagnostic)
    }
}
fn current_file_claim_row(state: &Snapshot, id: Id, expected: &Message) -> bool {
    state.conversations.get(&id).is_some_and(|conversation| {
        conversation.account == id
            && conversation
                .messages
                .iter()
                .filter(|row| row.id == expected.id)
                .eq(std::iter::once(expected))
    })
}
struct FileProgress {
    phase: FileSendPhase,
    confirmed_uploads: usize,
    total_files: usize,
    expected: crate::Id,
    approval_sha256: String,
}
impl FileProgress {
    fn new(total_files: usize, message: &Message) -> Self {
        Self {
            phase: FileSendPhase::Preflight,
            confirmed_uploads: 0,
            total_files,
            expected: message.id,
            approval_sha256: message
                .dot_file_upload
                .as_ref()
                .map(|j| j.approval_sha256.clone())
                .unwrap_or_default(),
        }
    }
    fn finish(self, result: Result<SendOutcome>) -> FileSendReport {
        let diagnostic = result.as_ref().err().map(|e| FileSendDiagnostic {
            phase: self.phase,
            confirmed_uploads: self.confirmed_uploads,
            total_files: self.total_files,
            cause: FileFailureCause::from_error(e),
        });
        FileSendReport {
            result,
            diagnostic,
            expected: self.expected,
            approval_sha256: self.approval_sha256,
        }
    }
}
/// Only the exact designated synthetic desktop identity may receive this
/// fixed preflight result. Never create an adapter, consult a provider, or
/// accept a caller-supplied result/endpoint.
#[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
fn desktop_file_challenge_report(
    account: &Account,
    expected: &Message,
    receipts: &[FileReceipt],
    secret: &str,
) -> Result<FileSendReport> {
    if account.provider != Provider::Dot
        || account.name != "fixture-file-challenge"
        || account.base_url != Provider::Dot.default_url()
        || account.remote_profile.as_deref() != Some("fixture-file-challenge-profile")
        || account.remote_room.as_deref() != Some("fixture-file-challenge-room")
        || account.dot_account_id.as_deref() != Some("fixture-file-challenge-workspace")
        || account.proxy.is_some()
        || secret != "synthetic-file-challenge-token"
        || expected.delivery != Delivery::Sending
        || expected.role != Role::User
        || expected.dot_file_upload.as_ref().is_none_or(|journal| {
            journal.files.as_slice() != receipts
                || !journal.matches_outbound(account, expected).unwrap_or(false)
        })
    {
        return Err(Error::Conflict);
    }
    Ok(FileProgress::new(receipts.len(), expected).finish(Err(Error::DotChallenge)))
}

impl ApprovedFiles {
    /// Consumes the exact immutable approved row; fixed synthetic result
    /// only, no adapter or provider traffic.
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    #[doc(hidden)]
    pub fn challenge_before_transport_fixture(
        self,
        account: &Account,
        expected: &Message,
        secret: &str,
    ) -> Result<FileSendReport> {
        if account != &self.prepared.account || expected != &self.message {
            return Err(Error::Conflict);
        }
        desktop_file_challenge_report(account, expected, &self.prepared.receipts, secret)
    }
    pub fn send(
        self,
        account: &Account,
        latest: &Message,
        secret: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<SendOutcome> {
        self.send_report(account, latest, secret, cancel)
            .into_result()
    }
    pub fn send_report(
        self,
        account: &Account,
        latest: &Message,
        secret: Option<&str>,
        cancel: &AtomicBool,
    ) -> FileSendReport {
        let mut progress = FileProgress::new(self.prepared.receipts.len(), &self.message);
        let result = validate_endpoint(account.provider, &account.base_url).and_then(|root| {
            self.send_room_inner_tracked(account, latest, secret, cancel, root, &mut progress)
        });
        progress.finish(result)
    }
    /// One reviewed room multipart upload per selected file, then one POST
    /// containing all returned IDs. A partial batch, invalid upload receipt,
    /// cancellation or transport failure never sends text-only/partial data.
    /// Uploaded or registered files may remain remotely; no delete/retry.
    #[cfg(test)]
    fn send_room_inner(
        self,
        account: &Account,
        latest: &Message,
        secret: Option<&str>,
        cancel: &AtomicBool,
        root: Url,
    ) -> Result<SendOutcome> {
        self.send_room_inner_report(account, latest, secret, cancel, root)
            .into_result()
    }
    #[cfg(test)]
    fn send_room_inner_report(
        self,
        account: &Account,
        latest: &Message,
        secret: Option<&str>,
        cancel: &AtomicBool,
        root: Url,
    ) -> FileSendReport {
        let mut progress = FileProgress::new(self.prepared.receipts.len(), &self.message);
        let result =
            self.send_room_inner_tracked(account, latest, secret, cancel, root, &mut progress);
        progress.finish(result)
    }
    fn send_room_inner_tracked(
        self,
        account: &Account,
        latest: &Message,
        secret: Option<&str>,
        cancel: &AtomicBool,
        root: Url,
        progress: &mut FileProgress,
    ) -> Result<SendOutcome> {
        target(account)?;
        if account != &self.prepared.account || latest != &self.message {
            return Err(Error::Conflict);
        }
        let journal = latest.dot_file_upload.as_ref().ok_or(Error::Conflict)?;
        if journal.botark_signed_request.is_some() {
            return Err(Error::Conflict);
        }
        match (&self.reply_target, &journal.reply_intent) {
            (None, None) => {}
            (Some(target), Some(intent))
                if journal.matches_outbound(account, latest)?
                    && intent.matches_target(target)
                    && journal.files.iter().all(|r| r.sanitized_image.is_none()) => {}
            _ => return Err(Error::Conflict),
        }
        let key = crate::Adapter::cred(account, secret)?;
        cancelled(cancel)?;
        // Re-read the selected active profile and exact DM membership before
        // any multipart POST. Same account, credential and endpoint as the
        // upload; no cached proof or unverified fallback.
        let adapter = crate::Adapter::for_account(account)?;
        #[cfg(not(test))]
        let proof = adapter.dot_verify_room(account, secret, cancel)?;
        #[cfg(test)]
        let proof = adapter.dot_verify_room_fixture(account, secret, cancel, root.clone())?;
        if !proof.matches(account, key) {
            return Err(Error::Conflict);
        }
        let initial_scope = if let Some(target) = &self.reply_target {
            #[cfg(not(test))]
            let scope =
                adapter.dot_verify_reply_file_target(account, secret, &proof, target, cancel)?;
            #[cfg(test)]
            let scope = adapter.dot_verify_reply_file_target_fixture(
                account,
                secret,
                &proof,
                target,
                cancel,
                root.clone(),
            )?;
            scope
        } else {
            None
        };
        cancelled(cancel)?;
        let room = proof.room();
        let client = client(account)?;
        let upload = path(&root, &["messaging", "rooms", room, "files"])?;
        let send = path(&root, &["messaging", "rooms", room, "messages"])?;
        let mut ids = BTreeSet::new();
        let mut attachments = Vec::new();
        for (receipt, bytes) in self
            .prepared
            .receipts
            .into_iter()
            .zip(self.prepared.contents)
        {
            progress.phase = FileSendPhase::Multipart;
            cancelled(cancel)?;
            let part = Part::reader_with_length(Cursor::new(bytes), receipt.bytes)
                .file_name(receipt.name)
                .mime_str(&receipt.mime_type)
                .map_err(|_| Error::Invalid("Dot file MIME"))?;
            let request = authenticated_post(&client, account, key, upload.clone())
                .multipart(Form::new().part("file", part));
            cancelled(cancel)?;
            let response = read_response(crate::Adapter::checked_dot(request.send())?)?;
            let id = room_file_id(&response, room)?;
            if !ids.insert(id.clone()) {
                return Err(Error::Protocol);
            }
            attachments.push(json!({"type":"file","file_id":id}));
            progress.confirmed_uploads += 1;
        }
        progress.phase = FileSendPhase::BeforeMessage;
        cancelled(cancel)?;
        let rid = latest.id.to_string();
        let mut body = json!({"content":{"text":latest.text,"attachments":attachments},
            "request_id":rid,"idempotency_token":rid});
        // Upload may take time. Every multipart batch needs a second fresh
        // exact DM proof before its final message POST; an optional reply
        // also needs a new exact target read. Never send to changed members
        // or fall back to text/partial files. Orphan uploads may remain.
        #[cfg(not(test))]
        let fresh = adapter.dot_verify_room(account, secret, cancel)?;
        #[cfg(test)]
        let fresh = adapter.dot_verify_room_fixture(account, secret, cancel, root.clone())?;
        if !fresh.matches(account, key)
            || fresh.profile() != proof.profile()
            || fresh.room() != room
            || fresh.dot_member() != proof.dot_member()
            || fresh.human_member() != proof.human_member()
        {
            return Err(Error::Conflict);
        }
        if let Some(target) = &self.reply_target {
            #[cfg(not(test))]
            let fresh_scope =
                adapter.dot_verify_reply_file_target(account, secret, &fresh, target, cancel)?;
            #[cfg(test)]
            let fresh_scope = adapter.dot_verify_reply_file_target_fixture(
                account,
                secret,
                &fresh,
                target,
                cancel,
                root.clone(),
            )?;
            if fresh_scope != initial_scope {
                return Err(Error::Conflict);
            }
            body["reply_to"] =
                json!({"message_id":target.remote_id.as_deref().ok_or(Error::Conflict)?});
        }
        cancelled(cancel)?;
        let request = authenticated_post(&client, account, key, send).json(&body);
        progress.phase = FileSendPhase::MessagePost;
        let response = crate::Adapter::checked_dot(request.send())?;
        progress.phase = FileSendPhase::MessageReceipt;
        let result = read_response(response)?;
        let remote = crate::dot::accepted_verified_message(&result, &fresh, latest.id)?;
        if let Some(target) = &self.reply_target
            && (result
                .pointer("/reply_to/message_id")
                .and_then(Value::as_str)
                != target.remote_id.as_deref()
                || !matches!(
                    crate::dot_reply::parse(&result, room, &remote),
                    Some(crate::dot_reply::ReplyObservation::Reference {
                        kind: crate::dot_reply::ReplyKind::Direct,
                        ..
                    })
                ))
        {
            return Err(Error::Protocol);
        }
        Ok(SendOutcome::Accepted {
            remote_id: Some(remote),
        })
    }
    // Historical BotArk signed-storage path preserved solely as a local
    // fixture/oracle until an independently explicit transport protocol is
    // introduced. Production must never fall back after an ambiguous write.
    #[cfg(test)]
    fn send_inner(
        self,
        account: &Account,
        latest: &Message,
        secret: Option<&str>,
        cancel: &AtomicBool,
        root: Url,
        policy: StoragePolicy,
    ) -> Result<SendOutcome> {
        if self.reply_target.is_some()
            || latest
                .dot_file_upload
                .as_ref()
                .is_some_and(|j| j.botark_signed_request.is_some())
        {
            return Err(Error::Conflict);
        }
        let room = target(account)?;
        if account != &self.prepared.account || latest != &self.message {
            return Err(Error::Conflict);
        }
        let key = crate::Adapter::cred(account, secret)?;
        cancelled(cancel)?;
        let client = client(account)?;
        let mut ids = BTreeSet::new();
        let mut attachments = Vec::new();
        let initialize = path(&root, &["files"])?;
        let send = path(&root, &["messaging", "rooms", room, "messages"])?;
        for (receipt, bytes) in self
            .prepared
            .receipts
            .into_iter()
            .zip(self.prepared.contents)
        {
            cancelled(cancel)?;
            let response = post(
                &client,
                account,
                key,
                initialize.clone(),
                json!({
                    "file_name": receipt.name,
                    "file_size": receipt.bytes,
                    "use_case": "my_files",
                    // Explicit UTC rather than discovering locale or timezone.
                    "timezone_offset_min": 0
                }),
            )?;
            let id = response
                .get("file_id")
                .and_then(Value::as_str)
                .filter(|s| valid_file_id(s))
                .ok_or(Error::Protocol)?
                .to_owned();
            if !ids.insert(id.clone()) {
                return Err(Error::Protocol);
            }
            let upload = response
                .get("upload_url")
                .and_then(Value::as_str)
                .ok_or(Error::Protocol)?;
            let (upload_url, azure) = signed_url(upload, &policy)?;
            cancelled(cancel)?;
            // Separate bare storage request: never use authenticated Dot API
            // request helper for this URL. No auth, account ID, Origin, Referer
            // or cookie, and no redirect / retry.
            let mut put = client
                .put(upload_url)
                .header("Content-Type", receipt.mime_type.as_str())
                .body(Body::sized(Cursor::new(bytes), receipt.bytes));
            if azure {
                put = put.header("x-ms-blob-type", "BlockBlob");
            }
            checked(put.send())?;
            cancelled(cancel)?;
            // BotArk tolerated failure here; fail closed because incomplete
            // file registration must not become a text-only/partial send.
            let finalize = path(&root, &["files", &id, "uploaded"])?;
            post(&client, account, key, finalize, json!({}))?;
            attachments.push(json!({"attachment_id": Id::new_v4().to_string(), "type":"file", "file_id": id,
                "file":{"id":id,"name":receipt.name,"mime_type":receipt.mime_type,"size":receipt.bytes}}));
        }
        cancelled(cancel)?;
        let rid = latest.id.to_string();
        let result = post(
            &client,
            account,
            key,
            send,
            json!({"content":{"text": latest.text,"attachments":attachments},"request_id":rid,"idempotency_token":rid}),
        )?;
        let remote = crate::dot::accepted_message(&result, room, latest.id)?;
        Ok(SendOutcome::Accepted {
            remote_id: Some(remote),
        })
    }
}
fn cancelled(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}
fn room_file_id(v: &Value, room: &str) -> Result<String> {
    if v.get("room_id").is_some_and(|r| r.as_str() != Some(room)) {
        return Err(Error::Protocol);
    }
    // Backend route is pinned by URL and credential. An omitted room_id is
    // not independent remote room attestation; an explicit mismatch fails.
    let id = v
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| crate::dot::valid_id(id))
        .ok_or(Error::Protocol)?;
    // Do not accept a contradictory ID alias if one is present.
    if v.get("file_id")
        .is_some_and(|other| other.as_str() != Some(id))
    {
        return Err(Error::Protocol);
    }
    Ok(id.to_owned())
}
#[cfg(test)]
fn valid_file_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 256
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}
fn client(a: &Account) -> Result<Client> {
    let mut builder = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(120))
        .user_agent(concat!("Conclave/", env!("CARGO_PKG_VERSION")));
    if let Some(proxy) = &a.proxy {
        builder = builder.proxy(
            reqwest::Proxy::all(validate_proxy(proxy)?.as_str())
                .map_err(|_| Error::Invalid("proxy configuration"))?,
        );
    }
    builder.build().map_err(|_| Error::Transport)
}
#[cfg(test)]
fn checked(result: std::result::Result<Response, reqwest::Error>) -> Result<Response> {
    let r = result.map_err(|_| Error::Transport)?;
    if !r.status().is_success() {
        return Err(Error::Http(r.status().as_u16()));
    }
    Ok(r)
}
fn authenticated_post(
    client: &Client,
    account: &Account,
    secret: &str,
    url: Url,
) -> RequestBuilder {
    crate::Adapter::dot_workspace_headers(
        client
            .post(url)
            .bearer_auth(secret)
            .header("Accept", "application/json")
            .header("Origin", "https://chatgpt.com")
            .header("Referer", "https://chatgpt.com/dots"),
        account,
    )
}
#[cfg(test)]
fn post(client: &Client, account: &Account, secret: &str, url: Url, body: Value) -> Result<Value> {
    read_response(crate::Adapter::checked_dot(
        authenticated_post(client, account, secret, url)
            .json(&body)
            .send(),
    )?)
}
fn read_response(r: Response) -> Result<Value> {
    if r.content_length().is_some_and(|n| n > MAX_RESPONSE) {
        return Err(Error::Limit);
    }
    let mut bytes = Zeroizing::new(Vec::new());
    r.take(MAX_RESPONSE + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::Transport)?;
    if bytes.len() as u64 > MAX_RESPONSE {
        return Err(Error::Limit);
    }
    if bytes.is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_slice(&bytes).map_err(|_| Error::Protocol)
}
enum StoragePolicy {
    Production,
    #[cfg(test)]
    Fixture(Url),
}
fn signed_url(raw: &str, policy: &StoragePolicy) -> Result<(Url, bool)> {
    if raw.is_empty()
        || raw.len() > 8192
        || raw
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return Err(Error::Protocol);
    }
    let u = Url::parse(raw).map_err(|_| Error::Protocol)?;
    if !u.username().is_empty()
        || u.password().is_some()
        || u.fragment().is_some()
        || u.query().is_none_or(str::is_empty)
        || u.path() == "/"
    {
        return Err(Error::Protocol);
    }
    #[cfg(test)]
    if let StoragePolicy::Fixture(origin) = policy {
        if u.origin() == origin.origin() {
            return Ok((u, true));
        }
        return Err(Error::Protocol);
    }
    let _ = policy;
    if u.scheme() != "https" || u.port_or_known_default() != Some(443) {
        return Err(Error::Protocol);
    }
    let host = u.host_str().ok_or(Error::Protocol)?;
    let single_label = |s: &str| {
        !s.is_empty()
            && s.len() <= 63
            && !s.starts_with('-')
            && !s.ends_with('-')
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    let azure = host == "files.oaiusercontent.com"
        || host
            .strip_suffix(".blob.core.windows.net")
            .is_some_and(single_label)
        || host
            .strip_suffix(".oaiusercontent.com")
            .is_some_and(|s| s.starts_with("sdmnt") && single_label(s));
    if !azure {
        return Err(Error::Protocol);
    }
    Ok((u, true))
}
#[cfg(test)]
#[path = "dot_upload_tests.rs"]
mod tests;

#[path = "dot_signed_upload.rs"]
mod signed;
pub use signed::{
    SignedFileClaim, SignedFileCompletion, SignedFilePrepared, SignedFileReview, SignedFileWorker,
};
