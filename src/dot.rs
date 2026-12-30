//! ChatGPT Dot (Calpico) native profile / history subset, adapted from the
//! MIT BotArk dotClient.ts and dotNormalizers.ts. No implicit profile creation,
//! credentials, retries, or default selection. The upstream "after" cursor is
//! a provider message ID, not a locally fabricated offset.
use crate::dot_tombstone::{RemoteTombstone, has_deletion_marker};
use crate::provider::{path, validate_endpoint};
use crate::{
    Account, Adapter, Delivery, Error, Id, MAX_TEXT, Message, Provider, Result, Role, Snapshot,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

pub const MAX_PAGE: usize = 32;
pub const MAX_PROFILES: usize = 25;
pub fn valid_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 256
        && !matches!(s, "." | "..")
        && !s
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '/' | '\\' | '?' | '#'))
}
fn string<'a>(v: &'a Value, paths: &[&str]) -> Option<&'a str> {
    paths
        .iter()
        .find_map(|p| v.pointer(p).and_then(Value::as_str))
}
fn clean(s: &str, max: usize) -> bool {
    s.len() <= max && !s.chars().any(char::is_control)
}
pub(crate) fn message_id(v: &Value) -> Option<String> {
    let raw = v.get("id").or_else(|| v.get("message_id"))?;
    let id = raw
        .as_str()
        .map(str::to_owned)
        .or_else(|| raw.as_u64().map(|n| n.to_string()))?;
    valid_id(&id).then_some(id)
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    pub room: String,
    pub primary: bool,
    pub thread: Option<String>,
    pub status: Option<String>,
    pub paused: Option<bool>,
}
impl Profile {
    fn validate(&self) -> Result<()> {
        if !valid_id(&self.id)
            || !valid_id(&self.room)
            || self.name.trim().is_empty()
            || !clean(&self.name, 256)
            || self
                .color
                .as_ref()
                .is_some_and(|c| !clean(c, 64) || c.trim().is_empty())
            || self.thread.as_ref().is_some_and(|s| !valid_id(s))
            || self
                .status
                .as_ref()
                .is_some_and(|s| !clean(s, 64) || s == "deleting")
        {
            return Err(Error::Protocol);
        }
        Ok(())
    }
}
pub fn parse_profile(v: &Value) -> Result<Profile> {
    let p = Profile {
        id: string(v, &["/id"]).unwrap_or_default().into(),
        name: string(
            v,
            &[
                "/display_name",
                "/displayName",
                "/messaging_room_preview/name",
            ],
        )
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Dot")
        .trim()
        .into(),
        color: string(v, &["/color"]).map(str::to_owned),
        room: string(v, &["/messaging_room_id", "/messagingRoomId"])
            .unwrap_or_default()
            .into(),
        primary: v
            .get("is_primary")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        thread: string(v, &["/active_root_thread_id", "/activeRootThreadId"])
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        status: string(v, &["/status"]).map(str::to_owned),
        paused: v.get("is_paused").and_then(Value::as_bool),
    };
    p.validate()?;
    Ok(p)
}
/// A visible, non-routable profile observation. No room is invented and
/// this type deliberately cannot be passed to profile selection or mutations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RoomlessProfile {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}
/// One bounded discovery response, partitioned without guessing a room.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProfileRoster {
    pub profiles: Vec<Profile>,
    pub roomless: Vec<RoomlessProfile>,
}
pub fn parse_profile_roster(v: &Value) -> Result<ProfileRoster> {
    let items = v
        .get("items")
        .and_then(Value::as_array)
        .ok_or(Error::Protocol)?;
    if items.len() > MAX_PROFILES {
        return Err(Error::Limit);
    }
    let mut ids = BTreeSet::new();
    let mut rooms = BTreeSet::new();
    let mut out = ProfileRoster {
        profiles: Vec::new(),
        roomless: Vec::new(),
    };
    for row in items {
        if row.get("status").and_then(Value::as_str) == Some("deleting") {
            continue;
        }
        let id = row
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| valid_id(id))
            .ok_or(Error::Protocol)?;
        // Duplicate identities are conflicts even across actionable and
        // roomless rows, never silently dropped to obtain a selectable row.
        if !ids.insert(id) {
            return Err(Error::Conflict);
        }
        let room_field = |key| match row.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(room)) => Ok(Some(room.as_str())),
            _ => Err(Error::Protocol),
        };
        let snake = room_field("messaging_room_id")?;
        let camel = room_field("messagingRoomId")?;
        if snake.zip(camel).is_some_and(|(a, b)| a != b) {
            return Err(Error::Conflict);
        }
        if snake.or(camel).is_none_or(str::is_empty) {
            let name = string(
                row,
                &[
                    "/display_name",
                    "/displayName",
                    "/messaging_room_preview/name",
                ],
            )
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Dot")
            .trim();
            let status = match row.get("status") {
                None | Some(Value::Null) => None,
                Some(Value::String(status)) if clean(status, 64) => Some(status.clone()),
                _ => return Err(Error::Protocol),
            };
            if !clean(name, 256) {
                return Err(Error::Protocol);
            }
            out.roomless.push(RoomlessProfile {
                id: id.into(),
                name: name.into(),
                status,
            });
        } else {
            let p = parse_profile(row)?;
            if !rooms.insert(p.room.clone()) {
                return Err(Error::Conflict);
            }
            out.profiles.push(p);
        }
    }
    Ok(out)
}
pub fn parse_roster(v: &Value) -> Result<Vec<Profile>> {
    Ok(parse_profile_roster(v)?.profiles)
}
/// A creation preview is deliberately not Clone or Serialize: the caller must
/// explicitly review it and move it once into the mutation method. Account,
/// credential and the observed roster are pinned; no implicit first Dot.
pub struct ProfileCreateDraft {
    account: Account,
    name: String,
    color: Option<String>,
    roster: Vec<Profile>,
    credential_digest: ring::digest::Digest,
}
impl ProfileCreateDraft {
    /// Local account identity for invalidating cached observations after a
    /// credential change, even when the remote route has since changed.
    pub fn account_id(&self) -> Id {
        self.account.id
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn color(&self) -> Option<&str> {
        self.color.as_deref()
    }
    pub fn matches_inputs(&self, name: &str, color: Option<&str>) -> bool {
        self.name == name.trim()
            && self.color.as_deref() == color.map(str::trim).filter(|c| !c.is_empty())
    }
    pub fn existing_count(&self) -> usize {
        self.roster.len()
    }
    pub fn additional(&self) -> bool {
        !self.roster.is_empty()
    }
    pub fn matches(&self, account: &Account) -> bool {
        &self.account == account
    }
}
/// POST acknowledgement only, not activation or proof of completed setup.
/// A newly-created Dot may still have no messaging room.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProfileCreateReceipt {
    pub id: String,
    pub observed_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requested_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub observed_color: Option<String>,
    pub room: Option<String>,
    pub thread: Option<String>,
    pub requested_additional: bool,
}
fn creation_roster(value: &Value) -> Result<Vec<Profile>> {
    // Unlike ordinary discovery, a creation preview must not ignore deleting
    // or provisioning rows. The upstream POST changes create_additional based
    // on actual roster presence; any incomplete listing fails closed.
    let items = value
        .get("items")
        .and_then(Value::as_array)
        .ok_or(Error::Protocol)?;
    if value
        .get("has_more")
        .is_some_and(|v| v.as_bool() != Some(false))
        || items.len() >= MAX_PROFILES
    {
        return Err(Error::Limit);
    }
    let mut roster = parse_roster(value)?;
    if roster.len() != items.len() {
        return Err(Error::Conflict);
    }
    roster.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(roster)
}
fn profile_creation_inputs<'a>(
    name: &'a str,
    color: Option<&'a str>,
) -> Result<(&'a str, Option<&'a str>)> {
    let name = name.trim();
    let color = color.map(str::trim).filter(|c| !c.is_empty());
    if color.is_some_and(|c| {
        c.len() > 64
            || !c
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'#' | b'_' | b'-'))
    }) {
        return Err(Error::Invalid("optional Dot color token"));
    }
    if name.is_empty() || !clean(name, 256) {
        return Err(Error::Invalid("Dot display name"));
    }
    Ok((name, color))
}

/// Pure parser bridge for desktop smoke; no HTTP, no mutation receipt, and
/// production preview still requires a fresh authenticated complete roster.
#[cfg(feature = "desktop-smoke")]
#[doc(hidden)]
pub fn profile_create_draft_for_desktop_fixture(
    account: &Account,
    secret: &str,
    name: &str,
    color: Option<&str>,
    value: &Value,
) -> Result<ProfileCreateDraft> {
    base(account)?;
    let (name, color) = profile_creation_inputs(name, color)?;
    let credential = Adapter::cred(account, Some(secret))?;
    let roster = creation_roster(value)?;
    Ok(ProfileCreateDraft {
        account: account.clone(),
        name: name.into(),
        color: color.map(str::to_owned),
        roster,
        credential_digest: ring::digest::digest(&ring::digest::SHA256, credential.as_bytes()),
    })
}

fn create_profile_receipt(draft: &ProfileCreateDraft, v: &Value) -> Result<ProfileCreateReceipt> {
    let id = string(v, &["/id"])
        .filter(|id| valid_id(id))
        .ok_or(Error::Protocol)?;
    let name = string(
        v,
        &[
            "/display_name",
            "/displayName",
            "/messaging_room_preview/name",
        ],
    )
    .filter(|s| *s == draft.name)
    .ok_or(Error::Protocol)?;
    let room = string(v, &["/messaging_room_id", "/messagingRoomId"]).filter(|s| !s.is_empty());
    let thread =
        string(v, &["/active_root_thread_id", "/activeRootThreadId"]).filter(|s| !s.is_empty());
    if room.is_some_and(|s| !valid_id(s))
        || thread.is_some_and(|s| !valid_id(s))
        || draft
            .roster
            .iter()
            .any(|p| p.id == id || room == Some(p.room.as_str()))
    {
        return Err(Error::Conflict);
    }
    Ok(ProfileCreateReceipt {
        id: id.into(),
        observed_name: name.into(),
        requested_color: draft.color.clone(),
        observed_color: string(v, &["/color"])
            .filter(|c| !c.trim().is_empty() && clean(c, 64))
            .map(str::to_owned),
        room: room.map(str::to_owned),
        thread: thread.map(str::to_owned),
        requested_additional: draft.additional(),
    })
}
/// Explicit thread listing scoped to the freshly verified Dot profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DotThread {
    pub id: String,
    pub title: String,
    pub updated_at_ms: Option<u64>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ThreadRoster {
    pub profile: String,
    pub room: String,
    pub active_root_thread: Option<String>,
    pub items: Vec<DotThread>,
}
fn parse_threads(p: &Profile, v: &Value) -> Result<ThreadRoster> {
    if v.get("dot_id").is_some_and(|x| x.as_str() != Some(&p.id))
        || v.get("room_id")
            .is_some_and(|x| x.as_str() != Some(&p.room))
    {
        return Err(Error::Conflict);
    }
    let rows = v
        .get("items")
        .and_then(Value::as_array)
        .ok_or(Error::Protocol)?;
    if rows.len() > 200 {
        return Err(Error::Limit);
    }
    let mut seen = BTreeSet::new();
    let mut items = Vec::new();
    for row in rows {
        if row.get("dot_id").is_some_and(|x| x.as_str() != Some(&p.id))
            || row
                .get("room_id")
                .is_some_and(|x| x.as_str() != Some(&p.room))
        {
            return Err(Error::Conflict);
        }
        let id = string(row, &["/thread_id", "/id"])
            .filter(|id| valid_id(id))
            .ok_or(Error::Protocol)?;
        if !seen.insert(id.to_owned()) {
            return Err(Error::Conflict);
        }
        let title = string(row, &["/title", "/summary"])
            .filter(|s| !s.trim().is_empty() && clean(s, 512))
            .unwrap_or("Untitled thread")
            .to_owned();
        let updated_at_ms = string(row, &["/updated_at"])
            .and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok())
            .and_then(|t| u64::try_from(t.unix_timestamp_nanos() / 1_000_000).ok());
        items.push(DotThread {
            id: id.into(),
            title,
            updated_at_ms,
        });
    }
    Ok(ThreadRoster {
        profile: p.id.clone(),
        room: p.room.clone(),
        active_root_thread: p.thread.clone(),
        items,
    })
}
fn target(a: &Account) -> Result<(&str, &str)> {
    if a.provider != Provider::Dot {
        return Err(Error::Unsupported);
    }
    let (Some(profile), Some(room)) = (&a.remote_profile, &a.remote_room) else {
        return Err(Error::Invalid("select an exact Dot profile and room"));
    };
    if !valid_id(profile) || !valid_id(room) {
        return Err(Error::Invalid("Dot target"));
    }
    Ok((profile, room))
}
fn base(a: &Account) -> Result<url::Url> {
    if a.provider != Provider::Dot {
        return Err(Error::Unsupported);
    }
    validate_endpoint(a.provider, &a.base_url)
}
/// Persist only stable attachment identity and display metadata. Signed URLs,
/// local paths, bytes and arbitrary provider extras are never stored.
pub const MAX_ATTACHMENTS: usize = 16;
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoteAttachment {
    pub attachment_id: Option<String>,
    pub file_id: Option<String>,
    pub name: Option<String>,
    pub mime_type: Option<String>,
}
fn attachment_name(s: &str) -> bool {
    !s.trim().is_empty()
        && clean(s, 256)
        && !matches!(s, "." | "..")
        && !s.contains(['/', '\\', ':'])
}
fn mime_name(s: &str) -> bool {
    s.len() <= 128
        && s.split_once('/')
            .is_some_and(|(a, b)| !a.is_empty() && !b.is_empty())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'+' | b'-' | b'.' | b'_'))
}
impl RemoteAttachment {
    pub fn validate(&self) -> Result<()> {
        if self.attachment_id.is_none() && self.file_id.is_none()
            || self.attachment_id.as_ref().is_some_and(|s| !valid_id(s))
            || self.file_id.as_ref().is_some_and(|s| !valid_id(s))
            || self.name.as_ref().is_some_and(|s| !attachment_name(s))
            || self.mime_type.as_ref().is_some_and(|s| !mime_name(s))
        {
            return Err(Error::Protocol);
        }
        Ok(())
    }
}
/// Separate file identities from attachment-only part identities, even if
/// their literal strings happen to match. A sparse attachment-only update
/// never inherits a prior file capability or metadata from another file.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum AttachmentIdentity {
    File(String),
    Part(String),
}
impl RemoteAttachment {
    fn identity(&self) -> Option<AttachmentIdentity> {
        self.file_id
            .as_ref()
            .map(|id| AttachmentIdentity::File(id.clone()))
            .or_else(|| {
                self.attachment_id
                    .as_ref()
                    .map(|id| AttachmentIdentity::Part(id.clone()))
            })
    }
    /// Current explicit metadata always wins. Only fill missing display
    /// details for the same exact identity; never infer a file ID or URL.
    fn retain_missing_details(&mut self, evidence: &Self) {
        if self.file_id.is_none() || self.file_id != evidence.file_id {
            return;
        }
        if self.name.is_none() {
            self.name = evidence.name.clone();
        }
        if self.mime_type.is_none() {
            self.mime_type = evidence.mime_type.clone();
        }
    }
}
fn retain_attachment_details(
    current: &[RemoteAttachment],
    previous: &[RemoteAttachment],
) -> Vec<RemoteAttachment> {
    // Only the current nonempty membership is retained. Missing identities
    // are not revived as current download capabilities.
    let mut current = current.to_vec();
    for item in &mut current {
        if let Some(file) = item.file_id.as_deref() {
            let mut known = previous
                .iter()
                .filter(|p| p.file_id.as_deref() == Some(file));
            if let Some(prior) = known.next()
                && known.next().is_none()
            {
                item.retain_missing_details(prior);
            }
        }
    }
    current
}
fn attachments(
    v: &Value,
) -> Result<(
    Vec<RemoteAttachment>,
    Option<u8>,
    Option<crate::dot_observation::NonFileAttachmentCounts>,
)> {
    let mut seen: BTreeMap<AttachmentIdentity, usize> = BTreeMap::new();
    let mut out: Vec<RemoteAttachment> = Vec::new();
    let mut widget_entries: Option<u8> = None;
    let mut non_files = crate::dot_observation::NonFileAttachmentCounts::default();
    for key in ["attachments", "images", "videos", "media", "files"] {
        let loc = format!("/content/{key}");
        let Some(rows) = v.pointer(&loc) else {
            continue;
        };
        // Optional provider collections may be explicitly null. Null is
        // absent evidence, not a reset or deletion of known attachments.
        if rows.is_null() {
            continue;
        }
        let rows = rows.as_array().ok_or(Error::Protocol)?;
        let widget_count = widget_entries.get_or_insert(0);
        if rows.len() > MAX_ATTACHMENTS {
            return Err(Error::Limit);
        }
        for row in rows {
            // Native discriminators keep non-file link/thread/widget parts
            // out of the file domain, even if malformed payloads also carry
            // attachment_id or file_id fields. Do not retain raw contents.
            match row.get("type").and_then(Value::as_str) {
                Some("widget") => {
                    *widget_count = widget_count.checked_add(1).ok_or(Error::Limit)?;
                    continue;
                }
                Some("link") => {
                    non_files.links = non_files.links.checked_add(1).ok_or(Error::Limit)?;
                    continue;
                }
                Some("thread") => {
                    non_files.threads = non_files.threads.checked_add(1).ok_or(Error::Limit)?;
                    continue;
                }
                _ => {}
            }
            let file_id = string(row, &["/file_id", "/file/id"])
                .filter(|s| valid_id(s))
                .map(str::to_owned);
            let attachment_id = string(row, &["/attachment_id", "/file/id"])
                .filter(|s| valid_id(s))
                .map(str::to_owned);
            let name = string(row, &["/file/name", "/name", "/file_name"])
                .filter(|s| attachment_name(s))
                .map(str::to_owned);
            let mime_type = string(row, &["/file/mime_type", "/mime_type", "/content_type"])
                .and_then(normalized_media_mime);
            let item = RemoteAttachment {
                attachment_id,
                file_id,
                name,
                mime_type,
            };
            let Some(key) = item.identity() else {
                continue;
            };
            item.validate()?;
            if let Some(&index) = seen.get(&key) {
                let existing = &mut out[index];
                // Within the same current observation, a second reference
                // may supply its missing part ID. Never carry old part IDs
                // across separate message observations.
                if existing.file_id.is_some()
                    && existing.file_id == item.file_id
                    && existing.attachment_id.is_none()
                {
                    existing.attachment_id = item.attachment_id.clone();
                }
                existing.retain_missing_details(&item);
                continue;
            }
            seen.insert(key, out.len());
            out.push(item);
            if out.len() > MAX_ATTACHMENTS {
                return Err(Error::Limit);
            }
        }
    }
    Ok((
        out,
        widget_entries,
        non_files.has_entries().then_some(non_files),
    ))
}
#[cfg(any(test, feature = "desktop-smoke"))]
pub(crate) fn normalize_message(v: &Value, room: &str) -> Option<Message> {
    normalize_message_with_role(v, room, None)
}
fn normalize_message_with_role(
    v: &Value,
    room: &str,
    verified_role: Option<Role>,
) -> Option<Message> {
    if has_deletion_marker(v) || v.get("room_id").is_some_and(|r| r.as_str() != Some(room)) {
        return None;
    }
    let id = message_id(v)?;
    // One native creation-date parse serves both existing verified date
    // retention and the stricter option-picker attribution below.
    let native_created =
        string(v, &["/created_at"]).and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok());
    let native_created_ns =
        native_created.and_then(|t| u64::try_from(t.unix_timestamp_nanos()).ok());
    let (attachments, widget_entries, non_file_attachments) = attachments(v).ok()?;
    let has_non_file = non_file_attachments.is_some();
    let has_attachment = !attachments.is_empty() || has_non_file;
    // Never parse card data from heuristic/legacy attribution or user rows.
    let elicitation = if verified_role == Some(Role::Assistant) {
        crate::dot_elicitation::parse(v)
    } else {
        None
    };
    let reply = verified_role
        .filter(|r| matches!(r, Role::Assistant | Role::User))
        .and_then(|_| crate::dot_reply::parse(v, room, &id));
    let card_only = elicitation
        .as_ref()
        .is_some_and(|e| !matches!(e, crate::dot_elicitation::PassiveElicitation::Cleared));
    let raw_text = string(v, &["/content/text", "/text"]);
    // Native option metadata is not a widget or a response. Unlike legacy
    // inferred roles, require the exact proved assistant, actual native
    // string ID, verified room scope and a usable explicit creation date.
    // Malformed text entries cannot create a metadata-only placeholder.
    let option_picker = if verified_role == Some(Role::Assistant)
        && v.get("id").and_then(Value::as_str) == Some(id.as_str())
        && valid_id(room)
        && native_created_ns.is_some_and(|ns| ns >= 1_000_000)
        && ["/content/text", "/text"].iter().all(|field| {
            v.pointer(field)
                .is_none_or(|v| v.is_null() || v.is_string())
        }) {
        crate::dot_option_picker::parse(v)
    } else {
        None
    };
    // A missing/null caption in a sparse attachment observation is not an
    // explicit provider edit to empty text. Keep that distinction before
    // introducing the local media-only display placeholder.
    let attachment_caption_omitted = has_attachment
        && raw_text.is_none()
        && ["/content/text", "/text"]
            .iter()
            .all(|field| v.pointer(field).is_none_or(Value::is_null));
    if has_attachment && raw_text.is_none() && !attachment_caption_omitted {
        // A present malformed text value is not omission evidence; never
        // convert it into an explicit caption clear.
        return None;
    }
    let text = raw_text.unwrap_or_default();
    if text.len() > MAX_TEXT
        || (text.trim().is_empty()
            && !has_attachment
            && !card_only
            && elicitation.is_none()
            && reply.is_none()
            && option_picker.is_none())
    {
        return None;
    }
    let mut option_picker_only = false;
    let text = if text.trim().is_empty() {
        if !attachments.is_empty() {
            "[Attachment only]"
        } else if card_only {
            "[Interactive request]"
        } else if has_non_file {
            crate::dot_observation::NON_FILE_ATTACHMENT_NOTICE
        } else if elicitation.is_some() {
            "[Interactive request no longer observed]"
        } else if let Some(picker) = &option_picker {
            // Whitespace/empty or omitted caption with only a picker is
            // metadata evidence, not a body edit or a delivered reply.
            // Record provenance here, never infer it from the literal text.
            option_picker_only = true;
            match picker {
                crate::dot_option_picker::PassiveOptionPicker::Cleared => {
                    crate::dot_option_picker::OPTION_PICKER_CLEARED_NOTICE
                }
                _ => crate::dot_option_picker::OPTION_PICKER_NOTICE,
            }
        } else {
            "[Reply relation observed]"
        }
    } else {
        text
    };
    let role = if let Some(role) = verified_role {
        role
    } else {
        let actor = string(v, &["/author"]).unwrap_or_default();
        let account_user = string(v, &["/account_user_id"]).unwrap_or_default();
        let role = string(v, &["/role"]).unwrap_or_default();
        if account_user.starts_with("calpico-member-")
            || role == "assistant"
            || matches!(actor, "aeon" | "assistant" | "bot")
        {
            Role::Assistant
        } else if role == "user" || actor == "user" || !account_user.is_empty() {
            Role::User
        } else {
            return None;
        }
    };
    let mut msg = Message::new(role, text.into(), None, Delivery::Accepted).ok()?;
    msg.remote_id = Some(id);
    msg.dot_attachments = attachments;
    msg.dot_observation =
        crate::dot_observation::parse(v, widget_entries, elicitation, reply).ok()?;
    if let Some(counts) = non_file_attachments {
        let observation = msg.dot_observation.as_mut()?;
        observation.non_file_attachments = Some(counts);
        observation.validate().ok()?;
    }
    if attachment_caption_omitted {
        // Real media and known non-file entries always provide an observed
        // attachment category.
        msg.dot_observation.as_mut()?.attachment_caption_omitted = true;
    }
    msg.created_at_ms = native_created
        .and_then(|t| u64::try_from(t.unix_timestamp_nanos() / 1_000_000).ok())
        .unwrap_or(0);
    if verified_role.is_some()
        && msg.created_at_ms != 0
        && let Some(ns) = native_created_ns
    {
        crate::dot_observation::record_verified_created_at(&mut msg, room, ns).ok()?;
    }
    if option_picker.is_some() {
        // Only a correctly bound, recorded native creation witness may
        // accompany a passive picker state, including cleared/unsupported.
        crate::dot_observation::verified_created_at_ns(&msg, room)?;
        let observation = msg.dot_observation.as_mut()?;
        observation.observe_option_picker(option_picker).ok()?;
        observation.option_picker_only = option_picker_only;
        observation.validate().ok()?;
    }
    Some(msg)
}
/// A live signal may carry a full normal row. Only an exact proven actor
/// can be attributed; an incomplete/malformed row is never merged.
pub(crate) fn verified_live_message(
    proof: &crate::dot_room_proof::DotRoomProof,
    raw: &Value,
) -> Result<Message> {
    let role = proof.role_for_message(raw)?;
    if let (Some(id), Some(alias)) = (raw.get("id"), raw.get("message_id"))
        && id != alias
    {
        return Err(Error::Conflict);
    }
    normalize_message_with_role(raw, proof.room(), Some(role)).ok_or(Error::Protocol)
}
/// Pure parser bridge for native desktop-smoke fixtures. Not available in
/// production/default builds; cannot perform transport or provider actions.
#[cfg(feature = "desktop-smoke")]
#[doc(hidden)]
pub fn normalize_message_for_desktop_fixture(v: &Value, room: &str) -> Option<Message> {
    normalize_message(v, room)
}

/// Pure synthetic proof/parser bridge for native smoke only, no transport.
#[cfg(feature = "desktop-smoke")]
#[doc(hidden)]
pub fn verified_message_for_desktop_fixture(a: &Account, v: &Value) -> Result<Message> {
    verified_live_message(&crate::dot_room_proof::live_fixture(a), v)
}
/// Synthetic verified page for native UI cursor lifecycle tests; not a
/// provider read, ordinary runtime builds have no such entry point.
#[cfg(feature = "desktop-smoke")]
#[doc(hidden)]
pub fn verified_older_page_for_desktop_fixture(
    scope: crate::dot_history_older::OlderHistoryScope,
    raw: &Value,
) -> Result<crate::dot_history_older::OlderHistoryPage> {
    let account = scope.account();
    let proof = crate::dot_room_proof::live_fixture(account);
    let page = parse_page_with_proof(account, None, MAX_PAGE, raw, Some(&proof))?;
    crate::dot_history_older::OlderHistoryPage::from_verified(scope, page)
}
/// Synthetic actorless tombstone page for actual native projection tests.
/// Pure existing verified parser; no credentials or transport.
#[cfg(feature = "desktop-smoke")]
#[doc(hidden)]
pub fn tombstone_page_for_desktop_fixture(a: &Account, remote_id: &str) -> Result<HistoryPage> {
    let proof = crate::dot_room_proof::live_fixture(a);
    parse_page_with_proof(
        a,
        None,
        MAX_PAGE,
        &serde_json::json!({
            "items": [{"id":remote_id, "room_id":proof.room(), "deleted_at":"2026-01-02T00:00:00Z"}]
        }),
        Some(&proof),
    )
}
/// Session-only read watcher, fixed to one exact account and room. The UI
/// stops on the first error or selection/identity change; no background POST.
#[derive(Debug, Clone)]
pub struct Watch {
    target: Account,
    next_ms: u64,
}
impl Watch {
    pub fn new(a: &Account, now: u64) -> Result<Self> {
        target(a)?;
        Ok(Self {
            target: a.clone(),
            next_ms: now,
        })
    }
    pub fn matches(&self, a: &Account) -> bool {
        &self.target == a
    }
    pub fn account(&self) -> Id {
        self.target.id
    }
    pub fn claim(&mut self, now: u64) -> bool {
        if now < self.next_ms {
            return false;
        }
        self.next_ms = now.saturating_add(10_000);
        true
    }
}
/// Page bound to exact account/profile/room when parsed; no untrusted cursor
/// can change the path. has_more is observational, not automatic pagination.
#[derive(Debug, Clone)]
pub struct HistoryPage {
    account: Id,
    profile: String,
    room: String,
    after: Option<String>,
    messages: Vec<Message>,
    tombstones: Vec<RemoteTombstone>,
    reply_history: crate::dot_reply_send::ReplyHistoryBatch,
    cursors: crate::dot_history_cursor::PageCursors,
    has_more: bool,
    skipped: usize,
}
impl HistoryPage {
    pub fn messages(&self) -> &[Message] {
        &self.messages
    }
    pub(crate) fn reply_request_counts(&self) -> &BTreeMap<Id, usize> {
        &self.reply_history.requests
    }
    pub(crate) fn exclude_deleted_reply_requests(
        &self,
        deletions: &BTreeMap<String, u64>,
        counts: &mut BTreeMap<Id, usize>,
    ) {
        for evidence in &self.reply_history.evidence {
            if evidence.has_observed_deletion(deletions) {
                counts.remove(&evidence.request);
            }
        }
    }

    pub fn tombstones(&self) -> &[RemoteTombstone] {
        &self.tombstones
    }
    /// Return live rows only when the workspace has not already observed
    /// their exact remote deletion. For read-only frontends; merge also
    /// independently enforces this durable fence.
    pub fn visible_messages<'a>(
        &'a self,
        state: &'a Snapshot,
    ) -> impl Iterator<Item = &'a Message> + 'a {
        self.messages.iter().filter(move |m| {
            m.remote_id
                .as_deref()
                .is_some_and(|id| state.dot_message_deleted_at(self.account, id).is_none())
        })
    }
    pub fn has_more(&self) -> bool {
        self.has_more
    }
    pub fn has_next_cursor(&self) -> bool {
        self.cursors.has_next()
    }
    pub fn has_previous_cursor(&self) -> bool {
        self.cursors.has_previous()
    }
    pub(crate) fn cursors(&self) -> &crate::dot_history_cursor::PageCursors {
        &self.cursors
    }
    pub(crate) fn matches_account(&self, a: &Account) -> bool {
        target(a).is_ok_and(|(profile, room)| {
            a.id == self.account && profile == self.profile && room == self.room
        })
    }
    pub fn skipped(&self) -> usize {
        self.skipped
    }
    pub fn after(&self) -> Option<&str> {
        self.after.as_deref()
    }
    pub fn room(&self) -> &str {
        &self.room
    }
}
/// Pure synthetic parser bridge for the verified-memory desktop fixture.
/// Only compiled with desktop-smoke; no transport or external data.
#[cfg(feature = "desktop-smoke")]
pub(crate) fn verified_memory_observation_for_desktop_fixture(
    account: &Account,
) -> Result<(AccountMemoryObservation, VerifiedHistoryPage)> {
    let proof = crate::dot_room_proof::live_fixture(account);
    let global = parse_account_memories(
        account,
        &serde_json::json!({"memories":[{"content":"Synthetic memory preview"}]}),
    )?;
    let page = parse_page_with_proof(
        account,
        None,
        MAX_PAGE,
        &serde_json::json!({"items":[
        {"id":"fixture-verified-row","room_id":proof.room(),"account_user_id":"fixture-dot-member","text":"Synthetic verified room text","created_at":"2026-01-01T00:00:03Z"}
    ],"has_more":false}),
        Some(&proof),
    )?;
    Ok((global, VerifiedHistoryPage { proof, page }))
}

/// Explicit verified history read: carries transient proof and its page.
pub struct VerifiedHistoryPage {
    proof: crate::dot_room_proof::DotRoomProof,
    page: HistoryPage,
}
impl VerifiedHistoryPage {
    pub fn proof(&self) -> &crate::dot_room_proof::DotRoomProof {
        &self.proof
    }
    pub fn page(&self) -> &HistoryPage {
        &self.page
    }
    pub fn into_parts(self) -> (crate::dot_room_proof::DotRoomProof, HistoryPage) {
        (self.proof, self.page)
    }
    /// Verified full HTTP reads only, with the current exact credential.
    /// Callers also fence worker credential generation.
    pub fn merge_direct(
        self,
        state: &mut Snapshot,
        credentials: &crate::Credentials,
    ) -> Result<Merge> {
        let id = self.proof.account_id();
        let account = state
            .active_account(id, crate::active_route::RouteUse::Direct)?
            .account();
        let secret = credentials.get(id).ok_or(Error::MissingCredential)?;
        if !self.proof.matches(account, secret.as_str()) {
            return Err(Error::Conflict);
        }
        if let Some(anchor) = self.page.after() {
            crate::dot_history_cursor::check_direct_after_anchor(state, id, anchor)?;
        }
        // An incomplete single-page read cannot disambiguate other matching
        // requests in the unread portion; merge transcript normally only.
        let counts = if self.page.has_more() || self.page.skipped() != 0 {
            BTreeMap::new()
        } else {
            self.page.reply_request_counts().clone()
        };
        state.merge_dot_page_with_reply_history(id, self.page, &counts)
    }
}
#[cfg(test)]
fn parse_page(a: &Account, after: Option<&str>, limit: usize, v: &Value) -> Result<HistoryPage> {
    parse_page_with_proof(a, after, limit, v, None)
}
#[cfg(test)]
pub(crate) fn verified_group_unread_page_fixture(
    account: &Account,
    after: Option<&str>,
    raw: &Value,
) -> Result<HistoryPage> {
    let proof = crate::dot_room_proof::live_fixture(account);
    parse_page_with_proof(account, after, MAX_PAGE, raw, Some(&proof))
}
fn parse_page_with_proof(
    a: &Account,
    after: Option<&str>,
    limit: usize,
    v: &Value,
    proof: Option<&crate::dot_room_proof::DotRoomProof>,
) -> Result<HistoryPage> {
    let (profile, room) = target(a)?;
    if !(1..=MAX_PAGE).contains(&limit) || after.is_some_and(|id| !valid_id(id)) {
        return Err(Error::Invalid("history page"));
    }
    if v.get("room_id").is_some_and(|r| r.as_str() != Some(room)) {
        return Err(Error::Conflict);
    }
    let list = v
        .get("items")
        .or_else(|| v.get("data"))
        .and_then(Value::as_array)
        .ok_or(Error::Protocol)?;
    if list.len() > limit {
        return Err(Error::Limit);
    }
    let cursors = crate::dot_history_cursor::PageCursors::parse(v, list.len() == limit)?;
    let has_more = cursors.has_more();
    let mut seen = BTreeSet::new();
    let mut messages = Vec::new();
    let mut skipped = 0;
    let mut tombstones = Vec::new();
    let mut reply_history = crate::dot_reply_send::ReplyHistoryBatch::default();
    for row in list {
        // BotArk accepts either id or message_id; the independently observed
        // native Message shape uses id. An ambiguous pair is not an exact
        // verified row. Match the live, older-history and tombstone fences
        // before collecting request evidence or normalizing any row.
        if proof.is_some()
            && let (Some(id), Some(alias)) = (row.get("id"), row.get("message_id"))
            && id != alias
        {
            return Err(Error::Conflict);
        }
        if proof.is_some()
            && let Some(request) = crate::dot_reply_send::history_request(row)
        {
            *reply_history.requests.entry(request).or_default() += 1;
        }
        if let Some(tombstone) = RemoteTombstone::from_wire(a, row)? {
            let remote = tombstone.remote_id();
            if Some(remote) == after || !seen.insert(remote.to_owned()) {
                return Err(Error::Conflict);
            }
            tombstones.push(tombstone);
        } else {
            // Valid tombstones need no message actor: they are deletion
            // evidence only. Ordinary rows must have an exact known member.
            let role = proof.map(|p| p.role_for_message(row)).transpose()?;
            if let Some(m) = normalize_message_with_role(row, room, role) {
                let remote = m.remote_id.as_ref().ok_or(Error::Protocol)?;
                if Some(remote.as_str()) == after || !seen.insert(remote.clone()) {
                    return Err(Error::Conflict);
                }
                if role == Some(Role::User)
                    && let Some(evidence) =
                        crate::dot_reply_send::ReplyHistoryEvidence::from_verified_row(
                            row, room, &m,
                        )
                {
                    reply_history.evidence.push(evidence);
                }
                messages.push(m);
            } else {
                skipped += 1;
            }
        }
    }
    messages.reverse();
    Ok(HistoryPage {
        account: a.id,
        profile: profile.into(),
        room: room.into(),
        after: after.map(str::to_owned),
        messages,
        tombstones,
        reply_history,
        cursors,
        has_more,
        skipped,
    })
}
/// A POST receipt is evidence for this exact outbound request only when
/// the provider returns its request_id verbatim. A remote message ID, an
/// idempotency token alone, or a successful HTTP status cannot establish
/// that association. Shared by text, image and reviewed generic-file sends.
pub(crate) fn accepted_message(v: &Value, room: &str, request: Id) -> Result<String> {
    let rid = request.to_string();
    if has_deletion_marker(v)
        || v.get("request_id").and_then(Value::as_str) != Some(rid.as_str())
        || v.get("idempotency_token")
            .is_some_and(|r| r.as_str() != Some(rid.as_str()))
        || v.get("room_id").is_some_and(|r| r.as_str() != Some(room))
        || v.get("role").is_some_and(|r| r.as_str() != Some("user"))
        || string(v, &["/account_user_id"]).is_some_and(|s| s.starts_with("calpico-member-"))
        || string(v, &["/author"]).is_some_and(|s| matches!(s, "bot" | "assistant" | "aeon"))
    {
        // The message POST may already have succeeded. All such invalid
        // receipts are Protocol/Unknown, never a known-unsent failure.
        return Err(Error::Protocol);
    }
    let id = message_id(v).ok_or(Error::Protocol)?;
    if let Some(alias) = v.get("message_id") {
        let alias = alias
            .as_str()
            .map(str::to_owned)
            .or_else(|| alias.as_u64().map(|n| n.to_string()));
        if alias.as_deref() != Some(id.as_str()) {
            return Err(Error::Protocol);
        }
    }
    Ok(id)
}
/// The existing strict request echo remains mandatory. If a receipt also
/// supplies an actor, it must be the proven human member; absence alone
/// does not negate the exact request echo.
pub(crate) fn accepted_verified_message(
    v: &Value,
    proof: &crate::dot_room_proof::DotRoomProof,
    request: Id,
) -> Result<String> {
    let remote = accepted_message(v, proof.room(), request)?;
    if v.get("account_user_id").is_some() && proof.role_for_message(v).ok() != Some(Role::User) {
        return Err(Error::Protocol);
    }
    Ok(remote)
}
fn send_body(text: &str, id: Id, attachments: Vec<Value>) -> Result<Value> {
    if (text.trim().is_empty() && attachments.is_empty())
        || text.len() > MAX_TEXT
        || attachments.len() > 1
    {
        return Err(Error::Invalid("Dot message"));
    }
    let rid = id.to_string();
    Ok(
        json!({"content":{"text":text,"attachments":attachments},"request_id":rid,"idempotency_token":rid}),
    )
}
fn room_attachment(v: &Value, room: &str) -> Result<Value> {
    if v.get("room_id").is_some_and(|r| r.as_str() != Some(room)) {
        return Err(Error::Protocol);
    }
    let id = v
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| valid_id(id))
        .ok_or(Error::Protocol)?;
    Ok(json!({"type":"file","file_id":id}))
}
fn image_form(
    image: &crate::attachment::ApprovedImage<'_>,
) -> Result<reqwest::blocking::multipart::Form> {
    // Fixed safe filename; source basename and metadata never leave the client.
    let file = reqwest::blocking::multipart::Part::bytes(image.png().to_vec())
        .file_name("image.png")
        .mime_str("image/png")
        .map_err(|_| Error::Invalid("image MIME"))?;
    Ok(reqwest::blocking::multipart::Form::new().part("file", file))
}
/// Exact observed room attachment capability; no arbitrary URL or filename
/// lookup. Created only from the selected transcript in the locked workspace.
#[derive(Debug, Clone)]
pub struct DownloadTarget {
    account: Account,
    message_id: Option<String>,
    library_node_id: Option<String>,
    file_id: String,
}
impl DownloadTarget {
    pub fn capture_pdf_scope(
        &self,
        state: &Snapshot,
        credentials: &crate::Credentials,
    ) -> Result<crate::download_preview::SavedPdfScope> {
        self.capture_media_scope(state, credentials)
    }
    pub fn capture_media_scope(
        &self,
        state: &Snapshot,
        credentials: &crate::Credentials,
    ) -> Result<crate::download_preview::SavedMediaScope> {
        crate::download_preview::SavedMediaScope::capture(
            state,
            credentials,
            &self.account,
            self.message_id.clone(),
            self.library_node_id.clone(),
            self.file_id.clone(),
        )
    }
}
impl Snapshot {
    pub fn dot_download_target(&self, id: Id, message: &str, file: &str) -> Result<DownloadTarget> {
        let a = self
            .active_account(id, crate::active_route::RouteUse::Direct)?
            .account();
        target(a)?;
        // Room file identities are opaque (including CalpicoFile_*).
        // Authorization comes from the exact observed row, not a prefix.
        if !valid_id(message) || !valid_id(file) {
            return Err(Error::Invalid("observed Dot file ID"));
        }
        if self.dot_message_deleted_at(id, message).is_some() {
            return Err(Error::Conflict);
        }
        let mut rows = self
            .messages(id)
            .iter()
            .filter(|m| m.remote_id.as_deref() == Some(message));
        let m = rows.next().ok_or(Error::NotFound)?;
        if rows.next().is_some()
            || !m
                .dot_attachments
                .iter()
                .any(|a| a.file_id.as_deref() == Some(file))
        {
            return Err(Error::Conflict);
        }
        Ok(DownloadTarget {
            account: a.clone(),
            message_id: Some(message.into()),
            library_node_id: None,
            file_id: file.into(),
        })
    }
}
/// BotArk account-file metadata IDs are not a proof of transport origin.
/// This shape only makes the separately reviewed account-file route eligible.
pub fn account_file_id(id: &str) -> bool {
    valid_id(id)
        && id
            .strip_prefix("file_")
            .or_else(|| id.strip_prefix("file-"))
            .is_some_and(|suffix| {
                !suffix.is_empty()
                    && suffix
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            })
}

/// Specific result of the separately reviewed account-file route. A
/// missing target in an otherwise valid verified latest page is not a
/// metadata 404, local missing record, deletion, or generic route failure.
#[derive(Debug, thiserror::Error)]
pub enum AccountFileDownloadError {
    #[error("message not verified in the latest Dot history page")]
    LatestPageMiss,
    #[error(transparent)]
    Other(#[from] Error),
}
pub type AccountFileDownloadResult<T> = std::result::Result<T, AccountFileDownloadError>;

enum AccountFileHistoryObservation {
    ExactScope(Option<String>),
    LatestPageMiss,
}

/// Explicit alternative to the normal room attachment route. The exact
/// local source and session credential are pinned; no filename or arbitrary
/// URL may mint this capability. A fresh verified DM observation is required.
pub struct AccountFileDownloadPlan {
    target: DownloadTarget,
    local_message: Id,
    role: Role,
    attachment: RemoteAttachment,
    generation: Id,
    lifecycle_revision: Option<Id>,
    credential_sha: ring::digest::Digest,
}
impl AccountFileDownloadPlan {
    pub fn prepare(
        state: &Snapshot,
        credentials: &crate::Credentials,
        id: Id,
        message: &str,
        file: &str,
    ) -> Result<Self> {
        if !account_file_id(file) {
            return Err(Error::Invalid("account-file ID"));
        }
        crate::room_dispatch_fence::require_direct_write_idle(state, id)?;
        let target = state.dot_download_target(id, message, file)?;
        // This alternative reaches an account-wide metadata route. Refuse
        // a second local alias of either remote profile or room, even idle.
        if state
            .accounts
            .iter()
            .any(|other| crate::room_dispatch_fence::dot_alias(&target.account, other))
        {
            return Err(Error::Conflict);
        }
        let row = state
            .messages(id)
            .iter()
            .find(|row| row.remote_id.as_deref() == Some(message))
            .ok_or(Error::NotFound)?;
        if row.delivery != Delivery::Accepted || !matches!(row.role, Role::User | Role::Assistant) {
            return Err(Error::Conflict);
        }
        let mut attachments = row
            .dot_attachments
            .iter()
            .filter(|a| a.file_id.as_deref() == Some(file));
        let attachment = attachments.next().ok_or(Error::NotFound)?;
        if attachments.next().is_some()
            || attachment.attachment_id.as_ref().is_some_and(|part| {
                row.dot_attachments
                    .iter()
                    .filter(|other| other.attachment_id.as_ref() == Some(part))
                    .count()
                    != 1
            })
        {
            return Err(Error::Conflict);
        }
        attachment.validate()?;
        let credential = credentials.get(id).ok_or(Error::MissingCredential)?;
        crate::dot_room_proof::check_account_hint(&target.account, credential.as_str())?;
        Ok(Self {
            target,
            local_message: row.id,
            role: row.role,
            attachment: attachment.clone(),
            generation: credentials.generation(id).ok_or(Error::MissingCredential)?,
            lifecycle_revision: state.account_lifecycle_revision(id)?,
            credential_sha: ring::digest::digest(&ring::digest::SHA256, credential.as_bytes()),
        })
    }
    pub fn account(&self) -> &Account {
        &self.target.account
    }
    pub fn message_id(&self) -> &str {
        self.target
            .message_id
            .as_deref()
            .expect("account-file plan has message")
    }
    pub fn file_id(&self) -> &str {
        &self.target.file_id
    }
    pub fn attachment(&self) -> &RemoteAttachment {
        &self.attachment
    }
    /// Recheck exact local source, route, alias/durable claim and credential
    /// generation immediately before dispatch and before writing output.
    pub fn current(&self, state: &Snapshot, credentials: &crate::Credentials) -> bool {
        Self::prepare(
            state,
            credentials,
            self.account().id,
            self.message_id(),
            self.file_id(),
        )
        .is_ok_and(|fresh| {
            fresh.account() == self.account()
                && fresh.local_message == self.local_message
                && fresh.role == self.role
                && fresh.attachment == self.attachment
                && fresh.generation == self.generation
                && fresh.lifecycle_revision == self.lifecycle_revision
                && fresh.credential_sha.as_ref() == self.credential_sha.as_ref()
        })
    }
    fn matches_transport(&self, account: &Account, secret: &str) -> bool {
        self.account() == account
            && self.credential_sha.as_ref()
                == ring::digest::digest(&ring::digest::SHA256, secret.as_bytes()).as_ref()
    }
}

/// Scope fields are evidence only, never a selector for the credential's
/// default workspace. Explicit scope evidence requires an already pinned
/// local workspace; Default is supported only when both authenticated
/// history and metadata omit scope, with the exact same credential and DM.
fn account_file_scope<'a>(a: &'a Account, docs: &[&'a Value]) -> Result<Option<&'a str>> {
    let scope = a.dot_account_id.as_deref();
    for doc in docs {
        for key in ["account_id", "workspace_id"] {
            if let Some(value) = doc.get(key) {
                let id = value
                    .as_str()
                    .filter(|id| valid_id(id))
                    .ok_or(Error::Protocol)?;
                if scope != Some(id) {
                    return Err(Error::Conflict);
                }
            }
        }
    }
    Ok(scope)
}
/// The ordinary history normalizer coalesces repeated attachment metadata.
/// This account-wide capability needs exactly one raw occurrence, with no
/// contradictory aliases concealed by that normalizer.
fn verify_account_file_history(
    plan: &AccountFileDownloadPlan,
    proof: &crate::dot_room_proof::DotRoomProof,
    page: &HistoryPage,
    wire: &Value,
) -> Result<AccountFileHistoryObservation> {
    let rows = match (wire.get("items"), wire.get("data")) {
        (Some(rows), None) | (None, Some(rows)) => rows.as_array().ok_or(Error::Protocol)?,
        _ => return Err(Error::Protocol),
    };
    if page.skipped() != 0
        || page
            .tombstones()
            .iter()
            .any(|t| t.remote_id() == plan.message_id())
    {
        return Err(Error::Conflict);
    }
    // Match either native alias independently before counting rows. This
    // cannot use the legacy primary-field helper, which would conceal an
    // alternate target identity behind a different primary ID.
    let mut exact_row = None;
    for row in rows {
        let ids = [row.get("id"), row.get("message_id")];
        let normalized = ids.map(|raw| {
            raw.and_then(|value| {
                value
                    .as_str()
                    .map(str::to_owned)
                    .or_else(|| value.as_u64().map(|n| n.to_string()))
            })
        });
        if !normalized
            .iter()
            .any(|id| id.as_deref() == Some(plan.message_id()))
        {
            continue;
        }
        if ids
            .iter()
            .zip(normalized.iter())
            .any(|(raw, id)| raw.is_some() && id.as_deref() != Some(plan.message_id()))
            || exact_row.replace(row).is_some()
        {
            return Err(Error::Conflict);
        }
    }
    let mut local = page
        .messages()
        .iter()
        .filter(|m| m.remote_id.as_deref() == Some(plan.message_id()));
    let row = match (exact_row, local.next()) {
        (None, None) => {
            // Do not disguise foreign/malformed scope as "older message".
            // The underlying verified parser has already checked actor,
            // room, cursor, aliases and row limits for the whole page.
            account_file_scope(plan.account(), &[wire])?;
            for row in rows {
                account_file_scope(plan.account(), &[row])?;
            }
            return Ok(AccountFileHistoryObservation::LatestPageMiss);
        }
        (Some(raw), Some(observed)) => {
            if local.next().is_some() || observed.role != plan.role {
                return Err(Error::Conflict);
            }
            let mut attachments = observed
                .dot_attachments
                .iter()
                .filter(|a| a.file_id.as_deref() == Some(plan.file_id()));
            if attachments.next() != Some(&plan.attachment) || attachments.next().is_some() {
                return Err(Error::Conflict);
            }
            raw
        }
        _ => return Err(Error::Conflict),
    };
    if has_deletion_marker(row) || proof.role_for_message(row)? != plan.role {
        return Err(Error::Conflict);
    }
    let mut exact_part = None;
    for key in ["attachments", "images", "videos", "media", "files"] {
        let Some(parts) = row
            .pointer(&format!("/content/{key}"))
            .filter(|v| !v.is_null())
        else {
            continue;
        };
        let parts = parts.as_array().ok_or(Error::Protocol)?;
        for part in parts {
            let top = part.get("file_id").filter(|v| !v.is_null());
            let nested = part.pointer("/file/id").filter(|v| !v.is_null());
            let matching = [top, nested]
                .into_iter()
                .flatten()
                .any(|v| v.as_str() == Some(plan.file_id()));
            let same_part =
                plan.attachment.attachment_id.as_deref().is_some_and(|id| {
                    part.get("attachment_id").and_then(Value::as_str) == Some(id)
                });
            if !matching && !same_part {
                continue;
            }
            if !matching
                || [top, nested]
                    .into_iter()
                    .flatten()
                    .any(|v| v.as_str() != Some(plan.file_id()))
                || part
                    .get("type")
                    .is_some_and(|v| !v.is_null() && v.as_str() != Some("file"))
            {
                return Err(Error::Conflict);
            }
            if exact_part.replace(part).is_some() {
                return Err(Error::Conflict);
            }
        }
    }
    let part = exact_part.ok_or(Error::Conflict)?;
    let mut scope_documents = vec![wire, row, part];
    if let Some(file) = part.get("file").filter(|value| !value.is_null()) {
        if !file.is_object() {
            return Err(Error::Protocol);
        }
        scope_documents.push(file);
    }
    Ok(AccountFileHistoryObservation::ExactScope(
        account_file_scope(plan.account(), &scope_documents)?.map(str::to_owned),
    ))
}
fn resolve_account_file_metadata(
    plan: &AccountFileDownloadPlan,
    history_scope: Option<&str>,
    v: &Value,
) -> Result<DownloadUrl> {
    if !v.is_object() {
        return Err(Error::Protocol);
    }
    for (key, expected) in [
        ("id", Some(plan.file_id())),
        ("file_id", Some(plan.file_id())),
        ("room_id", plan.account().remote_room.as_deref()),
        ("profile_id", plan.account().remote_profile.as_deref()),
        ("aeon_id", plan.account().remote_profile.as_deref()),
        ("message_id", Some(plan.message_id())),
        ("attachment_id", plan.attachment.attachment_id.as_deref()),
    ] {
        if v.get(key)
            .is_some_and(|value| expected.is_none() || value.as_str() != expected)
        {
            return Err(Error::Conflict);
        }
    }
    let scope = account_file_scope(plan.account(), &[v])?;
    if scope.is_some_and(|s| Some(s) != history_scope) {
        return Err(Error::Conflict);
    }
    let resolved = download_url(
        v.get("download_url")
            .and_then(Value::as_str)
            .ok_or(Error::Protocol)?,
    )?;
    // The account-file route may return signed storage only. Do not widen
    // any existing room/library authenticated same-origin URL capability.
    if resolved.send_bearer {
        return Err(Error::Protocol);
    }
    Ok(resolved)
}
const MAX_DOWNLOAD: u64 = 16 * 1024 * 1024;
struct DownloadUrl {
    url: url::Url,
    send_bearer: bool,
    /// Explicit MIME declaration returned by exact authenticated room-file
    /// metadata; never from filename, URL or a stored attachment hint.
    room_declared_mime: Option<String>,
}
fn download_url(raw: &str) -> Result<DownloadUrl> {
    scoped_download_url(raw, false)
}
/// Only verified room-file metadata may grant the exact Estuary content path.
/// Never grant a generic ChatGPT API URL or follow redirects.
fn scoped_download_url(raw: &str, verified_room_file: bool) -> Result<DownloadUrl> {
    if raw.len() > 8192 {
        return Err(Error::Limit);
    }
    let relative_estuary = verified_room_file
        && matches!(
            raw.split('?').next(),
            Some("/backend-api/estuary/content" | "/backend-api/estuary/content/")
        );
    let u = if relative_estuary {
        url::Url::parse(&format!("https://chatgpt.com{raw}"))
    } else {
        url::Url::parse(raw)
    }
    .map_err(|_| Error::Protocol)?;
    if u.scheme() != "https"
        || u.port_or_known_default() != Some(443)
        || !u.username().is_empty()
        || u.password().is_some()
        || u.fragment().is_some()
    {
        return Err(Error::Protocol);
    }
    let host = u.host_str().ok_or(Error::Protocol)?;
    // Narrow supported origin subset. Do not follow redirects or arbitrary
    // blob hosts. Same-origin bearer only on the explicit file route.
    let same = host == "chatgpt.com"
        && if verified_room_file {
            matches!(
                u.path(),
                "/backend-api/estuary/content" | "/backend-api/estuary/content/"
            )
        } else {
            u.path().starts_with("/backend-api/files/")
        };
    let storage = host == "files.oaiusercontent.com"
        || host
            .strip_suffix(".oaiusercontent.com")
            .is_some_and(|label| {
                label.starts_with("sdmnt")
                    && label
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            });
    if !same && !storage {
        return Err(Error::Protocol);
    }
    Ok(DownloadUrl {
        url: u,
        send_bearer: same,
        room_declared_mime: None,
    })
}
fn resolve_download_metadata(v: &Value, file: &str, room: Option<&str>) -> Result<DownloadUrl> {
    if !v.is_object()
        || v.get("file_id").is_some_and(|id| id.as_str() != Some(file))
        || room.is_some_and(|room| {
            // At least one independent identity must be present. Both
            // aliases must agree when both exist; room may be omitted but
            // must match exactly when supplied.
            (v.get("id").is_none() && v.get("file_id").is_none())
                || v.get("id").is_some_and(|id| id.as_str() != Some(file))
                || v.get("room_id").is_some_and(|id| id.as_str() != Some(room))
        })
    {
        return Err(Error::Protocol);
    }
    let raw = v
        .get("download_url")
        .and_then(Value::as_str)
        .ok_or(Error::Protocol)?;
    match room {
        Some(_) => {
            let mut resolved = scoped_download_url(raw, true)?;
            resolved.room_declared_mime = v
                .get("mime_type")
                .and_then(Value::as_str)
                .and_then(normalized_media_mime);
            Ok(resolved)
        }
        None => download_url(raw),
    }
}
/// Normalized declared MIME base type. Keep no arbitrary header parameters
/// or unbounded metadata, and never infer by filename.
fn normalized_media_mime(raw: &str) -> Option<String> {
    if raw.len() > 512 || raw.chars().any(|c| c.is_control() && c != '\t') {
        return None;
    }
    let base = raw.split(';').next()?.trim();
    if base.matches('/').count() != 1 || !mime_name(base) {
        return None;
    }
    Some(base.to_ascii_lowercase())
}
/// The explicit room metadata may substitute only for absent or generic
/// storage MIME. This is a bounded display hint, not a claim that an image
/// decoded successfully or that text is valid executable markup.
fn effective_download_mime(
    transport: Option<&str>,
    header_present: bool,
    declared: Option<&str>,
    bytes: &[u8],
) -> Option<String> {
    // A present malformed/ambiguous header is NOT equivalent to absent.
    let may_fallback = !header_present || transport == Some("application/octet-stream");
    if may_fallback {
        let compatible = match declared {
            Some("image/png") => image::guess_format(bytes).ok() == Some(image::ImageFormat::Png),
            Some("image/jpeg") => image::guess_format(bytes).ok() == Some(image::ImageFormat::Jpeg),
            Some("text/plain" | "text/markdown" | "text/csv" | "application/json") => {
                bytes.len() <= crate::download_preview::MAX_PREVIEW_BYTES
                    && std::str::from_utf8(bytes).is_ok()
            }
            _ => false,
        };
        if compatible {
            return declared.map(str::to_owned);
        }
    }
    transport.map(str::to_owned)
}
#[derive(Debug, Serialize)]
pub struct DownloadReceipt {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub library_node_id: Option<String>,
    pub file_id: String,
    pub bytes: usize,
    pub sha256: String,
    /// Effective display MIME: transport base type or an explicitly declared,
    /// compatible room metadata fallback when transport is generic/absent.
    pub mime_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transport_mime_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub room_declared_mime_type: Option<String>,
}
pub struct Downloaded {
    receipt: DownloadReceipt,
    bytes: Vec<u8>,
    // Transient origin of an actual authenticated download, never serialized.
    // Synthetic generic preview fixtures need no authority to create a PDF.
    source: Option<(Account, ring::digest::Digest)>,
}
/// Successful URL-only library object receipt, distinct from typed file_id
/// receipts. No unobserved file identity, URL, storage hint or credential.
#[derive(Debug, Serialize)]
pub struct LibraryUrlOnlyReceipt {
    pub library_node_id: String,
    pub bytes: usize,
    pub sha256: String,
    pub mime_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transport_mime_type: Option<String>,
}
pub struct LibraryUrlOnlyDownloaded {
    receipt: LibraryUrlOnlyReceipt,
    bytes: zeroize::Zeroizing<Vec<u8>>,
    // Present only on the distinct Preview fetch, never on ordinary Save.
    preview_nonce: Option<Id>,
}
impl LibraryUrlOnlyDownloaded {
    pub fn receipt(&self) -> &LibraryUrlOnlyReceipt {
        &self.receipt
    }
    pub fn save_new(&self, path: &std::path::Path) -> Result<()> {
        self.save_pinned(&crate::export::PinnedOutput::prepare(path)?)
    }
    pub fn save_pinned(&self, output: &crate::export::PinnedOutput) -> Result<()> {
        output.write(&self.bytes, MAX_DOWNLOAD as usize)
    }
}
/// Synthetic authenticated-shape roster for native pointer tests only.
#[cfg(feature = "desktop-smoke")]
#[doc(hidden)]
pub fn library_url_only_roster_for_desktop_fixture(
    a: &Account,
    secret: &str,
) -> Result<LibraryRoster> {
    library_url_only_roster_batch_for_desktop_fixture(a, secret, 1)
}
/// Same synthetic observation with a bounded full roster for native scope
/// differential/performance tests; never used by production transport.
#[cfg(feature = "desktop-smoke")]
#[doc(hidden)]
pub fn library_url_only_roster_batch_for_desktop_fixture(
    a: &Account,
    secret: &str,
    count: usize,
) -> Result<LibraryRoster> {
    if !(1..=25).contains(&count) {
        return Err(Error::Limit);
    }
    let rows: Vec<_> = (0..count).map(|i| {
        let node_id = if i == 0 { "libfile_native_fixture".to_owned() } else { format!("libfile_native_fixture_{i}") };
        let mut row = json!({"node_id":node_id,"title":"Native fixture file","node_type":"file","download_url":"https://files.oaiusercontent.com/synthetic-only"});
        if let Some(workspace) = &a.dot_account_id {
            row["account_id"] = json!(workspace);
        }
        row
    }).collect();
    let mut roster = parse_library(a, 25, &json!({"items":rows}))?;
    roster.credential_pin = Some(LibraryCredentialPin(ring::digest::digest(
        &ring::digest::SHA256,
        secret.as_bytes(),
    )));
    Ok(roster)
}
/// Synthetic byte result for the same native callback/lease/save path.
#[cfg(feature = "desktop-smoke")]
#[doc(hidden)]
pub fn library_url_only_downloaded_for_desktop_fixture(
    target: &LibraryUrlOnlyTarget,
    bytes: Vec<u8>,
) -> Result<LibraryUrlOnlyDownloaded> {
    if bytes.len() as u64 > MAX_DOWNLOAD {
        return Err(Error::Limit);
    }
    let sha256 = ring::digest::digest(&ring::digest::SHA256, &bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Ok(LibraryUrlOnlyDownloaded {
        receipt: LibraryUrlOnlyReceipt {
            library_node_id: target.node_id().to_owned(),
            bytes: bytes.len(),
            sha256,
            mime_type: Some("application/octet-stream".into()),
            transport_mime_type: Some("application/octet-stream".into()),
        },
        bytes: zeroize::Zeroizing::new(bytes),
        preview_nonce: None,
    })
}
/// Synthetic canonical Library-file receipt for native chooser tests only.
#[cfg(feature = "desktop-smoke")]
#[doc(hidden)]
pub fn library_known_downloaded_for_desktop_fixture(
    target: &DownloadTarget,
    bytes: Vec<u8>,
) -> Result<Downloaded> {
    if target.message_id.is_some()
        || target.library_node_id.is_none()
        || bytes.len() > crate::download_preview::MAX_PREVIEW_BYTES
    {
        return Err(Error::Conflict);
    }
    let mut downloaded = desktop_fixture_downloaded("text/plain", bytes)?;
    downloaded.receipt.message_id = target.message_id.clone();
    downloaded.receipt.library_node_id = target.library_node_id.clone();
    downloaded.receipt.file_id = target.file_id.clone();
    Ok(downloaded)
}
/// Synthetic ordinary room-file receipt; preserves exact source and opaque ID.
#[cfg(feature = "desktop-smoke")]
#[doc(hidden)]
pub fn room_known_downloaded_for_desktop_fixture(
    target: &DownloadTarget,
    secret: &str,
    bytes: Vec<u8>,
) -> Result<Downloaded> {
    if target.message_id.is_none()
        || target.library_node_id.is_some()
        || bytes.len() > crate::download_preview::MAX_PREVIEW_BYTES
    {
        return Err(Error::Conflict);
    }
    let mut downloaded = desktop_fixture_downloaded("text/plain", bytes)?;
    downloaded.receipt.message_id = target.message_id.clone();
    downloaded.receipt.library_node_id = None;
    downloaded.receipt.file_id = target.file_id.clone();
    downloaded.source = Some((
        target.account.clone(),
        ring::digest::digest(&ring::digest::SHA256, secret.as_bytes()),
    ));
    Ok(downloaded)
}
/// Synthetic native URL-only preview fixture; retains the actual body-only
/// sanitizer and exact reviewed plan binding. No production transport bypass.
#[cfg(feature = "desktop-smoke")]
#[doc(hidden)]
pub fn library_url_only_preview_for_desktop_fixture(
    plan: &LibraryUrlOnlyPreviewPlan,
    mime: &str,
    bytes: Vec<u8>,
) -> Result<LibraryUrlOnlyPreview> {
    let mut download = library_url_only_downloaded_for_desktop_fixture(&plan.target, bytes)?;
    let mime = normalized_media_mime(mime);
    download.receipt.mime_type = mime.clone();
    download.receipt.transport_mime_type = mime;
    download.preview_nonce = Some(plan.nonce);
    plan.sanitize(download)
}
/// Synthetic native account-file result. The actual transport path is
/// separately tested over loopback; this cannot grant a real credential
/// or bypass the exact local review/lease/save fences.
#[cfg(feature = "desktop-smoke")]
#[doc(hidden)]
pub fn account_file_downloaded_for_desktop_fixture(
    plan: &AccountFileDownloadPlan,
    secret: &str,
    bytes: Vec<u8>,
) -> Result<Downloaded> {
    if secret != "synthetic-account-file-native-only"
        || !plan.matches_transport(plan.account(), secret)
        || bytes.len() as u64 > MAX_DOWNLOAD
    {
        return Err(Error::Conflict);
    }
    let sha256 = ring::digest::digest(&ring::digest::SHA256, &bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Ok(Downloaded {
        receipt: DownloadReceipt {
            message_id: Some(plan.message_id().into()),
            library_node_id: None,
            file_id: plan.file_id().into(),
            bytes: bytes.len(),
            sha256,
            mime_type: Some("text/plain".into()),
            transport_mime_type: Some("text/plain".into()),
            room_declared_mime_type: None,
        },
        bytes,
        source: None,
    })
}
/// Synthetic exact Preview receipt for native tests. No transport or disk write.
#[cfg(feature = "desktop-smoke")]
#[doc(hidden)]
pub fn transient_preview_for_desktop_fixture(
    target: &DownloadTarget,
    secret: &str,
    scope: crate::download_preview::SavedMediaScope,
    mime: &str,
    bytes: Vec<u8>,
) -> Result<Option<crate::download_preview::SavedPreview>> {
    if secret != "synthetic-preview-native-only" || bytes.len() as u64 > MAX_DOWNLOAD {
        return Err(Error::Conflict);
    }
    let sha256 = ring::digest::digest(&ring::digest::SHA256, &bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Downloaded {
        receipt: DownloadReceipt {
            message_id: target.message_id.clone(),
            library_node_id: target.library_node_id.clone(),
            file_id: target.file_id.clone(),
            bytes: bytes.len(),
            sha256,
            mime_type: Some(mime.into()),
            transport_mime_type: Some(mime.into()),
            room_declared_mime_type: None,
        },
        bytes,
        source: Some((
            target.account.clone(),
            ring::digest::digest(&ring::digest::SHA256, secret.as_bytes()),
        )),
    }
    .into_transient_preview(scope)
}
/// Test-only synthetic saved-text bridge. It cannot contact a provider; the
/// desktop smoke must still use the real exclusive pinned save operation.
#[cfg(feature = "desktop-smoke")]
#[doc(hidden)]
pub fn downloaded_text_for_desktop_fixture(mime: &str, bytes: Vec<u8>) -> Result<Downloaded> {
    if !matches!(
        mime,
        "text/plain" | "text/markdown" | "text/csv" | "application/json"
    ) || bytes.len() > crate::download_preview::MAX_PREVIEW_BYTES
    {
        return Err(Error::Invalid("desktop text fixture"));
    }
    desktop_fixture_downloaded(mime, bytes)
}
/// Synthetic bounded saved-image bridge for desktop-smoke only. No transport.
#[cfg(feature = "desktop-smoke")]
#[doc(hidden)]
pub fn downloaded_image_for_desktop_fixture(mime: &str, bytes: Vec<u8>) -> Result<Downloaded> {
    if !matches!(mime, "image/png" | "image/jpeg" | "image/bmp")
        || bytes.len() as u64 > crate::attachment::MAX_INPUT
    {
        return Err(Error::Invalid("desktop image fixture"));
    }
    desktop_fixture_downloaded(mime, bytes)
}
/// Synthetic immutable source for native PDF dialog pointer tests only;
/// no provider request and no PDF parse. Uses the actual pinned save API.
#[cfg(all(
    feature = "desktop-smoke",
    feature = "pdf-preview",
    target_os = "linux",
    target_arch = "x86_64"
))]
#[doc(hidden)]
pub fn downloaded_pdf_for_desktop_fixture(
    target: &DownloadTarget,
    credentials: &crate::Credentials,
    bytes: Vec<u8>,
) -> Result<Downloaded> {
    if bytes.len() > crate::download_preview::MAX_PDF_SOURCE_BYTES || !bytes.starts_with(b"%PDF-") {
        return Err(Error::Invalid("desktop PDF source fixture"));
    }
    let secret = credentials
        .get(target.account.id)
        .ok_or(Error::MissingCredential)?;
    let mut item = desktop_fixture_downloaded("application/pdf", bytes)?;
    item.receipt.message_id = target.message_id.clone();
    item.receipt.library_node_id = target.library_node_id.clone();
    item.receipt.file_id = target.file_id.clone();
    item.source = Some((
        target.account.clone(),
        ring::digest::digest(&ring::digest::SHA256, secret.as_bytes()),
    ));
    Ok(item)
}
#[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
#[doc(hidden)]
pub fn downloaded_audio_for_desktop_fixture(
    target: &DownloadTarget,
    credentials: &crate::Credentials,
    bytes: Vec<u8>,
) -> Result<Downloaded> {
    if bytes.len() > crate::audio_pcm::MAX_WAV_BYTES {
        return Err(Error::Invalid("desktop WAV fixture"));
    }
    let secret = credentials
        .get(target.account.id)
        .ok_or(Error::MissingCredential)?;
    let mut item = desktop_fixture_downloaded("audio/wav", bytes)?;
    item.receipt.message_id = target.message_id.clone();
    item.receipt.library_node_id = target.library_node_id.clone();
    item.receipt.file_id = target.file_id.clone();
    item.source = Some((
        target.account.clone(),
        ring::digest::digest(&ring::digest::SHA256, secret.as_bytes()),
    ));
    Ok(item)
}
#[cfg(feature = "desktop-smoke")]
fn desktop_fixture_downloaded(mime: &str, bytes: Vec<u8>) -> Result<Downloaded> {
    let sha256 = ring::digest::digest(&ring::digest::SHA256, &bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Ok(Downloaded {
        source: None,
        receipt: DownloadReceipt {
            message_id: Some("fixture-message".into()),
            library_node_id: None,
            file_id: "fixture-file".into(),
            bytes: bytes.len(),
            sha256,
            mime_type: Some(mime.into()),
            transport_mime_type: Some(mime.into()),
            room_declared_mime_type: None,
        },
        bytes,
    })
}
impl Downloaded {
    pub fn receipt(&self) -> &DownloadReceipt {
        &self.receipt
    }
    fn into_transient_preview(
        mut self,
        scope: crate::download_preview::SavedMediaScope,
    ) -> Result<Option<crate::download_preview::SavedPreview>> {
        use zeroize::Zeroize as _;
        let (account, credential_sha) = self.source.as_ref().ok_or(Error::Conflict)?;
        if !scope.matches_download(account, credential_sha, &self.receipt) {
            self.bytes.zeroize();
            return Err(Error::Conflict);
        }
        let preview =
            crate::download_preview::SavedPreview::transient(scope, &self.receipt, &self.bytes);
        self.bytes.zeroize();
        Ok(preview)
    }
    /// Save exactly once and optionally retain a bounded plaintext snapshot of
    /// the bytes that were successfully written. No later path read.
    pub fn save_new_with_text_preview(
        &self,
        path: &std::path::Path,
    ) -> Result<Option<crate::download_preview::SavedTextPreview>> {
        self.save_new(path)?;
        Ok(crate::download_preview::SavedTextPreview::after_save(
            path,
            &self.receipt,
            &self.bytes,
        ))
    }
    /// Save exactly once and retain an optional bounded display-only text/image
    /// snapshot from the same successfully written bytes. No later path read.
    pub fn save_new_with_preview(
        &self,
        path: &std::path::Path,
    ) -> Result<Option<crate::download_preview::SavedPreview>> {
        self.save_new(path)?;
        Ok(crate::download_preview::SavedPreview::after_save(
            path,
            &self.receipt,
            &self.bytes,
        ))
    }
    /// Explicit caller-chosen new local file. Never use a provider filename
    /// as a path, auto-open, overwrite, or run downloaded content.
    pub fn save_new(&self, path: &std::path::Path) -> Result<()> {
        self.save_pinned(&crate::export::PinnedOutput::prepare(path)?)
    }
    pub fn save_pinned(&self, output: &crate::export::PinnedOutput) -> Result<()> {
        output.write(&self.bytes, MAX_DOWNLOAD as usize)
    }
    /// Exclusive write, then optional inert PDF candidate. The captured scope
    /// must match the actual authenticated download; no parse or reread.
    pub fn save_pinned_with_pdf_candidate(
        &self,
        output: &crate::export::PinnedOutput,
        scope: crate::download_preview::SavedPdfScope,
    ) -> Result<Option<crate::download_preview::SavedPdfSource>> {
        let (account, credential_sha) = self.source.as_ref().ok_or(Error::Conflict)?;
        if !scope.matches_download(account, credential_sha, &self.receipt) {
            return Err(Error::Conflict);
        }
        self.save_pinned(output)?;
        Ok(crate::download_preview::SavedPdfSource::after_save(
            scope,
            output.path(),
            &self.receipt,
            &self.bytes,
        ))
    }
    /// Exclusive successful save, then optional bounded inert PCM candidate.
    /// No playback, path reread, implicit media fetch or UI activation.
    pub fn save_pinned_with_audio_candidate(
        &self,
        output: &crate::export::PinnedOutput,
    ) -> Result<Option<crate::download_preview::SavedAudioCandidate>> {
        self.save_pinned(output)?;
        Ok(crate::download_preview::SavedAudioCandidate::after_save(
            output.path(),
            &self.receipt,
            &self.bytes,
        ))
    }
    /// Exclusive save once, exact authenticated receipt scope, then inert
    /// WAV source admission. No provider call, path reread or audio output.
    #[cfg(target_os = "linux")]
    pub fn save_pinned_with_scoped_audio_candidate(
        &self,
        output: &crate::export::PinnedOutput,
        scope: crate::download_preview::SavedMediaScope,
    ) -> Result<Option<crate::download_preview::SavedAudioSource>> {
        let (account, credential_sha) = self.source.as_ref().ok_or(Error::Conflict)?;
        if !scope.matches_download(account, credential_sha, &self.receipt) {
            return Err(Error::Conflict);
        }
        self.save_pinned(output)?;
        Ok(crate::download_preview::SavedAudioSource::after_save(
            scope,
            output.path(),
            &self.receipt,
            &self.bytes,
        ))
    }
    pub fn save_pinned_with_preview(
        &self,
        output: &crate::export::PinnedOutput,
    ) -> Result<Option<crate::download_preview::SavedPreview>> {
        self.save_pinned(output)?;
        Ok(crate::download_preview::SavedPreview::after_save(
            output.path(),
            &self.receipt,
            &self.bytes,
        ))
    }
}
struct FetchedFileBody {
    bytes: Vec<u8>,
    sha256: String,
    mime_type: Option<String>,
    transport_mime_type: Option<String>,
    room_declared_mime_type: Option<String>,
}
/// Shared exact full-object fetch. Callers must supply a privately validated
/// URL capability from their own authenticated metadata route. No redirects,
/// arbitrary caller URLs, partial bodies, over-limit receipts or file writes.
fn fetch_file_body(
    http: &DotHttp<'_>,
    url: DownloadUrl,
    cancel: &AtomicBool,
) -> Result<FetchedFileBody> {
    use std::io::Read;
    http.adapter.check_route(http.account)?;
    if cancel.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    // File bytes are the user-approved original object, not an HTTP
    // content-coded representation. This client has no content decoders.
    let mut req = http
        .adapter
        .client
        .get(url.url)
        .header(reqwest::header::ACCEPT_ENCODING, "identity");
    if url.send_bearer {
        req = req
            .bearer_auth(Adapter::cred(http.account, http.secret)?)
            .header("Origin", "https://chatgpt.com")
            .header("Referer", "https://chatgpt.com/dots");
        req = Adapter::dot_workspace_headers(req, http.account);
    }
    let response = req.send().map_err(|_| Error::Transport)?;
    if url.send_bearer {
        Adapter::dot_status(&response)?;
    } else if !response.status().is_success() {
        return Err(Error::Http(response.status().as_u16()));
    }
    // This GET requests a whole object, never a byte range. A successful
    // status class alone cannot certify a complete file (206 may be partial,
    // 204 has no representation). Reject unsolicited range evidence even
    // with status 200 before creating a receipt or inspecting any body.
    if response.status() != reqwest::StatusCode::OK
        || response
            .headers()
            .contains_key(reqwest::header::CONTENT_RANGE)
    {
        return Err(Error::Protocol);
    }
    // A compliant server sends identity (normally no header). Do not
    // hash/save encoded or ambiguous representations as the original.
    // An actual .gz file without Content-Encoding remains ordinary bytes.
    let mut codings = response
        .headers()
        .get_all(reqwest::header::CONTENT_ENCODING)
        .iter();
    if codings
        .next()
        .is_some_and(|coding| !coding.as_bytes().eq_ignore_ascii_case(b"identity"))
        || codings.next().is_some()
    {
        return Err(Error::Protocol);
    }
    if response.content_length().is_some_and(|n| n > MAX_DOWNLOAD) {
        return Err(Error::Limit);
    }
    let mut mime_headers = response.headers().get_all("content-type").iter();
    let first_mime = mime_headers.next();
    let header_present = first_mime.is_some();
    let transport_mime_type = if mime_headers.next().is_some() {
        None
    } else {
        first_mime
            .and_then(|v| v.to_str().ok())
            .and_then(normalized_media_mime)
    };
    let mut bytes = Vec::new();
    response
        .take(MAX_DOWNLOAD + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::Transport)?;
    if bytes.len() as u64 > MAX_DOWNLOAD {
        return Err(Error::Limit);
    }
    if cancel.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    let sha256 = ring::digest::digest(&ring::digest::SHA256, &bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let mime_type = effective_download_mime(
        transport_mime_type.as_deref(),
        header_present,
        url.room_declared_mime.as_deref(),
        &bytes,
    );
    Ok(FetchedFileBody {
        bytes,
        sha256,
        mime_type,
        transport_mime_type,
        room_declared_mime_type: url.room_declared_mime,
    })
}
fn fetch_file(
    http: &DotHttp<'_>,
    target: &DownloadTarget,
    url: DownloadUrl,
    cancel: &AtomicBool,
) -> Result<Downloaded> {
    if http.account != &target.account || cancel.load(Ordering::Acquire) {
        return Err(Error::Conflict);
    }
    let body = fetch_file_body(http, url, cancel)?;
    let receipt = DownloadReceipt {
        message_id: target.message_id.clone(),
        library_node_id: target.library_node_id.clone(),
        file_id: target.file_id.clone(),
        bytes: body.bytes.len(),
        sha256: body.sha256,
        mime_type: body.mime_type,
        transport_mime_type: body.transport_mime_type,
        room_declared_mime_type: body.room_declared_mime_type,
    };
    Ok(Downloaded {
        receipt,
        bytes: body.bytes,
        source: http.secret.map(|secret| {
            (
                target.account.clone(),
                ring::digest::digest(&ring::digest::SHA256, secret.as_bytes()),
            )
        }),
    })
}

fn finish_library_url_only(
    http: &DotHttp<'_>,
    target: &LibraryUrlOnlyTarget,
    url: DownloadUrl,
    cancel: &AtomicBool,
) -> Result<LibraryUrlOnlyDownloaded> {
    finish_library_url_only_fetch(http, target, url, cancel, None)
}
fn finish_library_url_only_fetch(
    http: &DotHttp<'_>,
    target: &LibraryUrlOnlyTarget,
    url: DownloadUrl,
    cancel: &AtomicBool,
    preview_nonce: Option<Id>,
) -> Result<LibraryUrlOnlyDownloaded> {
    if http.account != &target.account
        || url.send_bearer
        || url.room_declared_mime.is_some()
        || target.credential_pin.0.as_ref() != http.library_credential_pin()?.0.as_ref()
    {
        return Err(Error::Conflict);
    }
    let body = fetch_file_body(http, url, cancel)?;
    Ok(LibraryUrlOnlyDownloaded {
        receipt: LibraryUrlOnlyReceipt {
            library_node_id: target.node.id.clone(),
            bytes: body.bytes.len(),
            sha256: body.sha256,
            mime_type: body.mime_type,
            transport_mime_type: body.transport_mime_type,
        },
        bytes: zeroize::Zeroizing::new(body.bytes),
        preview_nonce,
    })
}

/// Live observation is not proof of turn completion. Message pages carry
/// the same exact history scope; activity is ephemeral.
#[derive(Debug, Clone)]
pub enum LiveObservation {
    Message(Box<HistoryPage>),
    Activity {
        busy: bool,
        label: Option<String>,
    },
    /// Exact scoped change signal only: no message, actor, timestamp or
    /// delivery evidence. The user may explicitly refresh history later.
    RefreshHint,
}

/// Independent wire evidence: Beeper a0b5a40f pkg/chatgpt/signals.go
/// Signal.Payload.{Room,MessageID}, connector/signals.go update/task signal.
/// BotArk skips updates without a full message. We retain only a unit hint,
/// never the raw ID or any authority to fetch it automatically.
/// Some(false) denotes a recognized but unscoped hint (ignore).
pub(crate) fn id_only_change_hint(kind: &str, data: &Value, scoped: bool) -> Result<Option<bool>> {
    if !matches!(
        kind,
        "calpico-message-update" | "calpico-message-task-associated"
    ) {
        return Ok(None);
    }
    if data.get("message").is_some_and(|value| !value.is_null()) {
        return if kind == "calpico-message-task-associated" {
            if scoped {
                Err(Error::Protocol)
            } else {
                Ok(Some(false))
            }
        } else {
            Ok(None)
        };
    }
    if !scoped {
        return Ok(Some(false));
    }
    data.get("message_id")
        .and_then(Value::as_str)
        .filter(|id| valid_id(id))
        .ok_or(Error::Protocol)?;
    Ok(Some(true))
}
/// When a full event also names its message at the envelope level, it must
/// identify the exact same row. Tombstones and normal messages share this fence.
pub(crate) fn check_live_envelope_message_id(data: &Value, raw: &Value) -> Result<()> {
    if let Some(id) = data.get("message_id") {
        let remote = message_id(raw).ok_or(Error::Protocol)?;
        if id.as_str() != Some(remote.as_str()) {
            return Err(Error::Conflict);
        }
    }
    Ok(())
}
/// Heartbeat source fields independently observed in Beeper a0b5a40f
/// pkg/chatgpt/signals.go and connector/signals.go. The literal wire role
/// "user" is not our local message Role::User: the member must be the exact
/// verified Dot. BotArk does not require source, so absent source preserves
/// legacy observation; an explicitly malformed or foreign source never
/// emits busy/idle or interrupts the stream.
pub(crate) fn accepts_heartbeat_source(
    data: &Value,
    proof: &crate::dot_room_proof::DotRoomProof,
) -> bool {
    data.get("source").is_none_or(|source| {
        source.get("role").and_then(Value::as_str) == Some("user")
            && source.get("account_user_id").and_then(Value::as_str) == Some(proof.dot_member())
    })
}

fn live_event(
    a: &Account,
    proof: &crate::dot_room_proof::DotRoomProof,
    v: &Value,
) -> Result<Option<LiveObservation>> {
    let (profile, room) = target(a)?;
    if proof.account_id() != a.id || proof.profile() != profile || proof.room() != room {
        return Err(Error::Conflict);
    }
    if !v.is_object() {
        return Err(Error::Protocol);
    }
    let kind = v.get("type").and_then(Value::as_str).unwrap_or_default();
    let data = v.get("payload").unwrap_or(v);
    if data
        .get("room_id")
        .is_some_and(|r| r.as_str() != Some(room))
        || v.get("room_id").is_some_and(|r| r.as_str() != Some(room))
        || data
            .pointer("/room/id")
            .is_some_and(|r| r.as_str() != Some(room))
    {
        return Ok(None);
    }
    let scoped = [v, data]
        .iter()
        .any(|value| value.get("room_id").and_then(Value::as_str) == Some(room));
    if let Some(hint) = id_only_change_hint(kind, data, scoped)? {
        return Ok(hint.then_some(LiveObservation::RefreshHint));
    }
    match kind {
        "calpico-message-add" | "calpico-message-update" => {
            let raw = data
                .get("message")
                .filter(|v| v.is_object())
                .ok_or(Error::Protocol)?;
            if raw.get("room_id").is_some_and(|r| r.as_str() != Some(room)) {
                return Ok(None);
            }
            check_live_envelope_message_id(data, raw)?;
            let (messages, tombstones) =
                if let Some(tombstone) = RemoteTombstone::from_wire(a, raw)? {
                    // Unlike a normal row on this already pinned SSE URL,
                    // an actorless deletion must carry explicit room evidence.
                    if ![v, data, raw]
                        .iter()
                        .any(|v| v.get("room_id").and_then(Value::as_str) == Some(room))
                    {
                        return Err(Error::Protocol);
                    }
                    (Vec::new(), vec![tombstone])
                } else {
                    let msg = verified_live_message(proof, raw)?;
                    if msg.role != Role::Assistant {
                        return Ok(None);
                    }
                    (vec![msg], Vec::new())
                };
            Ok(Some(LiveObservation::Message(Box::new(HistoryPage {
                account: a.id,
                profile: profile.into(),
                room: room.into(),
                after: None,
                messages,
                tombstones,
                reply_history: Default::default(),
                cursors: Default::default(),
                has_more: false,
                skipped: 0,
            }))))
        }
        "calpico-is-responding-heartbeat" => {
            if !accepts_heartbeat_source(data, proof) {
                return Ok(None);
            }
            let Some(busy) = data.get("typing").and_then(Value::as_bool) else {
                return Ok(None);
            };
            Ok(Some(LiveObservation::Activity { busy, label: None }))
        }
        "calpico-room-live" | "calpico-room-live-state" => {
            let Some(first) = data.pointer("/threads/0") else {
                return Ok(None);
            };
            let status = string(first, &["/activity_status/status_type"]).filter(|s| !s.is_empty());
            let turn = string(first, &["/turn_status"]);
            // Match the Celsius admission rule: a turn state other than
            // in_progress alone is not evidence of an idle (or busy) Dot.
            // BotArk's normalizer also compares lowercased status_type.
            let busy = match (status, turn) {
                (_, Some("in_progress")) => true,
                (Some(s), _) => !s.eq_ignore_ascii_case("ready"),
                _ => return Ok(None),
            };
            let label = string(first, &["/activity_status/status_label", "/summary"])
                .filter(|s| clean(s, 512))
                .map(str::to_owned);
            Ok(Some(LiveObservation::Activity { busy, label }))
        }
        _ => Ok(None),
    }
}
fn read_live(
    a: &Account,
    proof: &crate::dot_room_proof::DotRoomProof,
    reader: impl std::io::Read,
    cancel: &AtomicBool,
    mut observe: impl FnMut(LiveObservation) -> Result<()>,
) -> Result<usize> {
    use std::io::Read;
    let mut bounded = reader.take(8 * 1024 * 1024 + 1);
    let mut buffer = [0u8; 8192];
    let mut line = Vec::new();
    let mut count = 0;
    let mut total = 0usize;
    // Calpico emits one JSON envelope per data line, not text deltas.
    let mut process = |line: &[u8]| -> Result<()> {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let text = std::str::from_utf8(line).map_err(|_| Error::Protocol)?;
        let Some(data) = text.strip_prefix("data:") else {
            return Ok(());
        };
        let data = data.trim();
        if data.is_empty() || data == "[DONE]" {
            return Ok(());
        }
        let v: Value = serde_json::from_str(data).map_err(|_| Error::Protocol)?;
        if let Some(event) = live_event(a, proof, &v)? {
            if count >= 512 {
                return Err(Error::Limit);
            }
            observe(event)?;
            count += 1;
        }
        Ok(())
    };
    loop {
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let n = bounded.read(&mut buffer).map_err(|_| Error::Transport)?;
        if n == 0 {
            break;
        }
        total += n;
        if total > 8 * 1024 * 1024 {
            return Err(Error::Limit);
        }
        for &b in &buffer[..n] {
            if b == b'\n' {
                process(&line)?;
                line.clear();
            } else {
                if line.len() >= 1024 * 1024 {
                    return Err(Error::Limit);
                }
                line.push(b);
            }
        }
    }
    if !line.is_empty() {
        return Err(Error::Protocol);
    }
    Ok(count)
}
/// Actual observed pause state on the selected profile. Unknown state is
/// never guessed from status text. Pausing a runtime is not cancellation of
/// one turn and does not erase local schedules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RuntimeObservation {
    pub profile: String,
    pub room: String,
    pub paused: bool,
}
fn runtime_observation(a: &Account, p: &Profile) -> Result<RuntimeObservation> {
    let (profile, room) = target(a)?;
    if p.id != profile || p.room != room {
        return Err(Error::Conflict);
    }
    Ok(RuntimeObservation {
        profile: profile.into(),
        room: room.into(),
        paused: p.paused.ok_or(Error::Protocol)?,
    })
}
#[derive(Debug, Clone)]
pub struct RuntimeChange {
    account: Account,
    before: RuntimeObservation,
    desired_paused: bool,
}
impl RuntimeChange {
    /// Local account identity for invalidating cached observations after a
    /// credential change, even when the remote route has since changed.
    pub fn account_id(&self) -> Id {
        self.account.id
    }
    pub fn new(a: &Account, before: RuntimeObservation, desired_paused: bool) -> Result<Self> {
        let (profile, room) = target(a)?;
        if before.profile != profile || before.room != room || before.paused == desired_paused {
            return Err(Error::Conflict);
        }
        Ok(Self {
            account: a.clone(),
            before,
            desired_paused,
        })
    }
    pub fn matches(&self, a: &Account) -> bool {
        &self.account == a
    }
    pub fn before(&self) -> &RuntimeObservation {
        &self.before
    }
    pub fn desired_paused(&self) -> bool {
        self.desired_paused
    }
}
/// Review one *non-selected* profile from the explicitly displayed roster,
/// using BotArk DotInfoSections.tsx handlePauseResume and dotClient.ts
/// pauseDotRuntime/resumeDotRuntime. No implicit profile switch, thread or
/// room mutation, no cancellation pulse, no effect on local scheduling.
pub struct OtherProfileRuntimeDraft {
    account: Account,
    before: Profile,
    desired_paused: bool,
    lifecycle_revision: Option<Id>,
    credential_digest: ring::digest::Digest,
}
impl OtherProfileRuntimeDraft {
    pub fn new(state: &Snapshot, owner: Id, observed: &Profile, secret: &str) -> Result<Self> {
        let account = state
            .active_account(owner, crate::active_route::RouteUse::Direct)?
            .account();
        state.check_unpinned_profile_runtime(account, observed)?;
        let credential = Adapter::cred(account, Some(secret))?;
        let paused = observed.paused.ok_or(Error::Protocol)?;
        Ok(Self {
            account: account.clone(),
            before: observed.clone(),
            desired_paused: !paused,
            lifecycle_revision: state.account_lifecycle_revision(owner)?,
            credential_digest: ring::digest::digest(&ring::digest::SHA256, credential.as_bytes()),
        })
    }
    pub fn account_id(&self) -> Id {
        self.account.id
    }
    pub fn before(&self) -> &Profile {
        &self.before
    }
    pub fn desired_paused(&self) -> bool {
        self.desired_paused
    }
    fn matches(&self, account: &Account, secret: Option<&str>) -> bool {
        &self.account == account
            && Adapter::cred(account, secret).is_ok_and(|credential| {
                self.credential_digest.as_ref()
                    == ring::digest::digest(&ring::digest::SHA256, credential.as_bytes()).as_ref()
            })
    }
    pub fn current(&self, state: &Snapshot, secret: &str) -> bool {
        state.account(self.account.id).is_ok_and(|account| {
            self.matches(account, Some(secret))
                && state
                    .account_lifecycle_revision(account.id)
                    .is_ok_and(|r| r == self.lifecycle_revision)
                && state
                    .check_unpinned_profile_runtime(account, &self.before)
                    .is_ok()
        })
    }
}
impl Snapshot {
    /// Conservative local fence across every configured Dot account and
    /// schedule, not merely the selected alias. A locally pinned profile is
    /// managed from its exact selected account instead of this roster route.
    pub fn check_unpinned_profile_runtime(&self, owner: &Account, profile: &Profile) -> Result<()> {
        if owner.provider != Provider::Dot {
            return Err(Error::Conflict);
        }
        self.active_account_for(owner, crate::active_route::RouteUse::Direct)?;
        profile.validate()?;
        if profile.paused.is_none()
            || self
                .accounts
                .iter()
                .chain(self.schedules.iter().map(|s| &s.target))
                .any(|a| {
                    a.provider == Provider::Dot
                        && (a.remote_profile.as_deref() == Some(profile.id.as_str())
                            || a.remote_room.as_deref() == Some(profile.room.as_str()))
                })
        {
            return Err(Error::Conflict);
        }
        Ok(())
    }
}
/// Library is account/workspace-scoped, not a particular Dot room. Keep only
/// display metadata and stable identities; never persist signed download URLs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LibraryNode {
    pub id: String,
    pub title: String,
    pub kind: Option<String>,
    pub file_id: Option<String>,
    pub updated_at_ms: Option<u64>,
    /// Only a candidate flag; no URL or file ID is fabricated or retained.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub url_only_downloadable: bool,
}
#[derive(Clone)]
struct LibraryCredentialPin(ring::digest::Digest);
impl std::fmt::Debug for LibraryCredentialPin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LibraryCredentialPin(<redacted>)")
    }
}
#[derive(Debug, Clone, Serialize)]
pub struct LibraryRoster {
    #[serde(skip_serializing)]
    account: Account,
    #[serde(skip_serializing)]
    observation_id: Id,
    #[serde(skip_serializing)]
    credential_pin: Option<LibraryCredentialPin>,
    // Private exact observation witness; public display rows cannot mint an
    // unobserved capability by being edited or copied by a caller.
    #[serde(skip_serializing)]
    url_only_observed: Vec<LibraryUrlObservation>,
    pub items: Vec<LibraryNode>,
    pub has_more: bool,
}
impl LibraryRoster {
    /// Local account identity for invalidating cached observations after a
    /// credential change, even when the remote route has since changed.
    pub fn account_id(&self) -> Id {
        self.account.id
    }
    pub fn matches(&self, a: &Account) -> bool {
        &self.account == a
    }
    pub fn observation_id(&self) -> Id {
        self.observation_id
    }
    pub fn matches_credential(&self, a: &Account, secret: &str) -> bool {
        self.matches(a)
            && self.credential_pin.as_ref().is_some_and(|pin| {
                pin.0.as_ref()
                    == ring::digest::digest(&ring::digest::SHA256, secret.as_bytes()).as_ref()
            })
    }
}
impl LibraryRoster {
    /// Account-wide library selection is exact stable node and file IDs.
    /// No URL capability can be fabricated from a title or a library page.
    pub fn download_target(&self, a: &Account, node: &str, file: &str) -> Result<DownloadTarget> {
        if !self.matches(a)
            || !valid_id(node)
            || !valid_id(file)
            || !(file.starts_with("file_") || file.starts_with("file-"))
        {
            return Err(Error::Conflict);
        }
        let row = self
            .items
            .iter()
            .find(|n| n.id == node)
            .ok_or(Error::NotFound)?;
        if row.file_id.as_deref() != Some(file) {
            return Err(Error::Conflict);
        }
        Ok(DownloadTarget {
            account: a.clone(),
            message_id: None,
            library_node_id: Some(node.into()),
            file_id: file.into(),
        })
    }
}
#[derive(Clone)]
struct LibraryUrlObservation {
    node: LibraryNode,
    // Scope evidence is never a routing selector. In the default workspace,
    // a changed or newly appearing/disappearing reported scope requires a
    // fresh explicit observation instead of silently downloading.
    workspace_pin: Option<String>,
}
impl std::fmt::Debug for LibraryUrlObservation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LibraryUrlObservation(<redacted>)")
    }
}
/// Exact authenticated library node with no server file_id. The capability
/// contains only scoped display/identity metadata and a redacted credential
/// pin, never a signed URL. Revalidation must fetch a fresh exact roster.
pub struct LibraryUrlOnlyTarget {
    account: Account,
    node: LibraryNode,
    workspace_pin: Option<String>,
    credential_pin: LibraryCredentialPin,
}
impl LibraryUrlOnlyTarget {
    pub fn node_id(&self) -> &str {
        &self.node.id
    }
    pub fn title(&self) -> &str {
        &self.node.title
    }
}
impl LibraryRoster {
    pub fn url_only_target(&self, a: &Account, node: &str) -> Result<LibraryUrlOnlyTarget> {
        if !self.matches(a) || !library_url_node_id(node) {
            return Err(Error::Conflict);
        }
        let mut rows = self.items.iter().filter(|n| n.id == node);
        let row = rows.next().ok_or(Error::NotFound)?;
        if rows.next().is_some()
            || !row.url_only_downloadable
            || row.file_id.is_some()
            || row.kind.as_deref() != Some("file")
        {
            return Err(Error::Conflict);
        }
        let observed = self
            .url_only_observed
            .iter()
            .find(|observed| &observed.node == row)
            .ok_or(Error::Conflict)?;
        Ok(LibraryUrlOnlyTarget {
            account: a.clone(),
            node: row.clone(),
            workspace_pin: observed.workspace_pin.clone(),
            credential_pin: self.credential_pin.clone().ok_or(Error::Conflict)?,
        })
    }
}
/// One explicit in-memory preview of a URL-only Library node. The original
/// exact observed node is retained privately (no signed URL or fake file ID).
/// Direct ownership and current credential generation remain required.
pub struct LibraryUrlOnlyPreviewPlan {
    target: LibraryUrlOnlyTarget,
    observation: Id,
    generation: Id,
    lifecycle_revision: Option<Id>,
    nonce: Id,
}
impl LibraryUrlOnlyPreviewPlan {
    pub fn prepare(
        state: &Snapshot,
        credentials: &crate::Credentials,
        roster: &LibraryRoster,
        account_id: Id,
        node_id: &str,
    ) -> Result<Self> {
        Self::capture(
            state,
            credentials,
            roster,
            account_id,
            node_id,
            Id::new_v4(),
        )
    }
    fn capture(
        state: &Snapshot,
        credentials: &crate::Credentials,
        roster: &LibraryRoster,
        account_id: Id,
        node_id: &str,
        nonce: Id,
    ) -> Result<Self> {
        crate::room_dispatch_fence::require_direct_write_idle(state, account_id)?;
        let account = state
            .active_account(account_id, crate::active_route::RouteUse::Direct)?
            .account();
        target(account)?;
        if state
            .accounts
            .iter()
            .any(|other| crate::room_dispatch_fence::dot_alias(account, other))
        {
            return Err(Error::Conflict);
        }
        let generation = credentials
            .generation(account_id)
            .ok_or(Error::MissingCredential)?;
        let secret = credentials
            .get(account_id)
            .ok_or(Error::MissingCredential)?;
        crate::dot_room_proof::check_account_hint(account, secret.as_str())?;
        if !roster.matches_credential(account, secret.as_str()) {
            return Err(Error::Conflict);
        }
        Ok(Self {
            target: roster.url_only_target(account, node_id)?,
            observation: roster.observation_id(),
            generation,
            lifecycle_revision: state.account_lifecycle_revision(account_id)?,
            nonce,
        })
    }
    pub fn account(&self) -> &Account {
        &self.target.account
    }
    pub fn node(&self) -> &LibraryNode {
        &self.target.node
    }
    pub fn observation_id(&self) -> Id {
        self.observation
    }
    pub fn current(
        &self,
        state: &Snapshot,
        credentials: &crate::Credentials,
        roster: &LibraryRoster,
    ) -> bool {
        if roster.observation_id() != self.observation {
            return false;
        }
        Self::capture(
            state,
            credentials,
            roster,
            self.account().id,
            self.target.node_id(),
            self.nonce,
        )
        .is_ok_and(|fresh| {
            fresh.target.account == self.target.account
                && fresh.target.node == self.target.node
                && fresh.target.workspace_pin == self.target.workspace_pin
                && fresh.target.credential_pin.0.as_ref() == self.target.credential_pin.0.as_ref()
                && fresh.generation == self.generation
                && fresh.lifecycle_revision == self.lifecycle_revision
        })
    }
    fn sanitize(&self, download: LibraryUrlOnlyDownloaded) -> Result<LibraryUrlOnlyPreview> {
        if download.preview_nonce != Some(self.nonce)
            || download.receipt.library_node_id != self.target.node_id()
        {
            return Err(Error::Conflict);
        }
        // The authenticated exact full-body result is consumed and its
        // original Zeroizing bytes dropped on all paths.
        Ok(LibraryUrlOnlyPreview {
            nonce: self.nonce,
            preview: crate::download_preview::transient_text_image(
                crate::download_preview::PreviewBody {
                    bytes: download.receipt.bytes,
                    sha256: &download.receipt.sha256,
                    mime_type: download.receipt.mime_type.as_deref(),
                    transport_mime_type: download.receipt.transport_mime_type.as_deref(),
                },
                &download.bytes,
            ),
        })
    }
}
/// Opaque text/image snapshot; only the matching current Direct plan may
/// consume it. Unsupported types return None, never a file path or fallback.
pub struct LibraryUrlOnlyPreview {
    nonce: Id,
    preview: Option<crate::download_preview::SavedPreview>,
}
impl LibraryUrlOnlyPreview {
    pub fn into_current(
        self,
        plan: &LibraryUrlOnlyPreviewPlan,
        state: &Snapshot,
        credentials: &crate::Credentials,
        roster: &LibraryRoster,
    ) -> Result<Option<crate::download_preview::SavedPreview>> {
        if self.nonce != plan.nonce || !plan.current(state, credentials, roster) {
            return Err(Error::Conflict);
        }
        Ok(self.preview)
    }
}
fn library_url_node_id(id: &str) -> bool {
    valid_id(id)
        && id
            .strip_prefix("libfile_")
            .is_some_and(|suffix| !suffix.is_empty())
}
/// Narrower than ordinary typed file metadata: without an independent
/// server file_id, only explicit HTTPS storage URLs are supported. Never
/// send the bearer to storage or grant a generic same-origin API path.
struct ResolvedLibraryNodeUrl {
    download: DownloadUrl,
    workspace_pin: Option<String>,
}
fn resolve_library_node_url(
    a: &Account,
    value: &Value,
    node: &str,
) -> Result<ResolvedLibraryNodeUrl> {
    if !library_url_node_id(node) {
        return Err(Error::Conflict);
    }
    let rows = match (value.get("items"), value.get("nodes")) {
        (Some(v), None) | (None, Some(v)) => v.as_array().ok_or(Error::Protocol)?,
        _ => return Err(Error::Protocol),
    };
    if rows.len() > 25 {
        return Err(Error::Limit);
    }
    // A conflicting secondary identity in another row must not disappear
    // behind the general roster's primary-field normalization.
    let mut matches = rows.iter().filter(|row| {
        ["id", "node_id", "page_id", "file_id"]
            .iter()
            .any(|key| row.get(key).and_then(Value::as_str) == Some(node))
    });
    let row = matches.next().ok_or(Error::NotFound)?;
    if matches.next().is_some()
        || !row.is_object()
        || !["id", "node_id"]
            .iter()
            .any(|key| row.get(key).and_then(Value::as_str) == Some(node))
        || ["id", "node_id"].iter().any(|key| {
            row.get(key)
                .is_some_and(|v| !v.is_null() && v.as_str() != Some(node))
        })
        || ["page_id", "file_id", "layout"]
            .iter()
            .any(|key| row.get(key).is_some_and(|v| !v.is_null()))
        || !["node_type", "type"]
            .iter()
            .any(|key| row.get(key).and_then(Value::as_str) == Some("file"))
        || ["node_type", "type"].iter().any(|key| {
            row.get(key)
                .is_some_and(|v| !v.is_null() && v.as_str() != Some("file"))
        })
    {
        return Err(Error::Conflict);
    }
    // Omitted account_id is allowed on the authenticated fixed route. Any
    // supplied scope must be well-formed and agree with explicit workspace
    // and with the other envelope/row scope; never infer a default workspace.
    let envelope_scope = value
        .get("account_id")
        .map(|v| v.as_str().filter(|s| valid_id(s)).ok_or(Error::Protocol))
        .transpose()?;
    let row_scope = row
        .get("account_id")
        .map(|v| v.as_str().filter(|s| valid_id(s)).ok_or(Error::Protocol))
        .transpose()?;
    if envelope_scope
        .zip(row_scope)
        .is_some_and(|(left, right)| left != right)
        || a.dot_account_id.as_deref().is_some_and(|expected| {
            [envelope_scope, row_scope]
                .into_iter()
                .flatten()
                .any(|s| s != expected)
        })
    {
        return Err(Error::Conflict);
    }
    let url = download_url(
        row.get("download_url")
            .and_then(Value::as_str)
            .ok_or(Error::Protocol)?,
    )?;
    if url.send_bearer {
        return Err(Error::Protocol);
    }
    Ok(ResolvedLibraryNodeUrl {
        download: url,
        workspace_pin: a
            .dot_account_id
            .as_deref()
            .or(envelope_scope)
            .or(row_scope)
            .map(str::to_owned),
    })
}
fn parse_library(a: &Account, limit: usize, v: &Value) -> Result<LibraryRoster> {
    base(a)?;
    if !(1..=25).contains(&limit) {
        return Err(Error::Invalid("library limit"));
    }
    let rows = v
        .get("items")
        .or_else(|| v.get("nodes"))
        .and_then(Value::as_array)
        .ok_or(Error::Protocol)?;
    if rows.len() > limit {
        return Err(Error::Limit);
    }
    if let Some(scope) = v.get("account_id")
        && a.dot_account_id
            .as_ref()
            .is_some_and(|id| scope.as_str() != Some(id.as_str()))
    {
        return Err(Error::Conflict);
    }
    let mut items = Vec::new();
    let mut url_only_observed = Vec::new();
    let mut seen = BTreeSet::new();
    for row in rows {
        let id = string(row, &["/id", "/page_id", "/node_id"])
            .filter(|id| valid_id(id))
            .ok_or(Error::Protocol)?;
        if !seen.insert(id.to_owned()) {
            return Err(Error::Conflict);
        }
        let title = string(row, &["/title", "/name"])
            .filter(|s| !s.trim().is_empty() && clean(s, 512))
            .unwrap_or("Untitled node")
            .to_owned();
        let kind = string(row, &["/node_type", "/type", "/layout"])
            .filter(|s| clean(s, 64))
            .map(str::to_owned);
        let file_id = string(row, &["/file_id"])
            .filter(|id| valid_id(id) && (id.starts_with("file_") || id.starts_with("file-")))
            .or_else(|| (id.starts_with("file_") || id.starts_with("file-")).then_some(id))
            .map(str::to_owned);
        let updated_at_ms = string(row, &["/updated_at"])
            .and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok())
            .and_then(|t| u64::try_from(t.unix_timestamp_nanos() / 1_000_000).ok());
        let resolved = resolve_library_node_url(a, v, id).ok();
        let item = LibraryNode {
            id: id.into(),
            title,
            kind,
            file_id,
            updated_at_ms,
            url_only_downloadable: resolved.is_some(),
        };
        if let Some(resolved) = resolved {
            url_only_observed.push(LibraryUrlObservation {
                node: item.clone(),
                workspace_pin: resolved.workspace_pin,
            });
        }
        items.push(item);
    }
    let has_more = match v.get("has_more") {
        Some(v) => v.as_bool().ok_or(Error::Protocol)?,
        None => false,
    };
    Ok(LibraryRoster {
        account: a.clone(),
        observation_id: Id::new_v4(),
        credential_pin: None,
        url_only_observed,
        items,
        has_more,
    })
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PageLayout {
    Document,
    Spatial,
}
impl PageLayout {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Document => "document",
            Self::Spatial => "spatial",
        }
    }
}
#[derive(Debug, Clone)]
pub struct PageDraft {
    account: Account,
    title: String,
    layout: PageLayout,
}
impl PageDraft {
    /// Local account identity for invalidating cached observations after a
    /// credential change, even when the remote route has since changed.
    pub fn account_id(&self) -> Id {
        self.account.id
    }
    pub fn new(a: &Account, title: &str, layout: PageLayout) -> Result<Self> {
        base(a)?;
        let title = title.trim();
        if title.is_empty() || !clean(title, 256) {
            return Err(Error::Invalid("new page title"));
        }
        Ok(Self {
            account: a.clone(),
            title: title.into(),
            layout,
        })
    }
    pub fn matches(&self, a: &Account) -> bool {
        &self.account == a
    }
    pub fn title(&self) -> &str {
        &self.title
    }
    pub fn layout(&self) -> PageLayout {
        self.layout
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PageReceipt {
    pub id: String,
    pub requested_title: String,
    pub requested_layout: PageLayout,
}
fn page_receipt(draft: &PageDraft, v: &Value) -> Result<PageReceipt> {
    let id = string(v, &["/id", "/page_id"])
        .filter(|id| valid_id(id))
        .ok_or(Error::Protocol)?;
    if v.get("title")
        .is_some_and(|s| s.as_str() != Some(&draft.title))
        || v.get("layout")
            .is_some_and(|s| s.as_str() != Some(draft.layout.as_str()))
    {
        return Err(Error::Protocol);
    }
    Ok(PageReceipt {
        id: id.into(),
        requested_title: draft.title.clone(),
        requested_layout: draft.layout,
    })
}
/// Exact upstream deleteDot and deleteDotPage routes. The reviewed target is
/// one observed inactive, non-primary profile (with another profile remaining),
/// or one explicit page, never a file. A draft may be consumed only once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeleteKind {
    Profile,
    Page,
}
#[derive(PartialEq, Eq)]
enum DeleteObservation {
    Profile(Profile, Vec<Profile>),
    Page(LibraryNode),
}
pub struct DeleteDraft {
    account: Account,
    target: DeleteObservation,
    credential_digest: ring::digest::Digest,
}
impl DeleteDraft {
    /// Local account identity for invalidating cached observations after a
    /// credential change, even when the remote route has since changed.
    pub fn account_id(&self) -> Id {
        self.account.id
    }
    pub fn matches(&self, a: &Account) -> bool {
        &self.account == a
    }
    pub fn kind(&self) -> DeleteKind {
        match self.target {
            DeleteObservation::Profile(..) => DeleteKind::Profile,
            DeleteObservation::Page(..) => DeleteKind::Page,
        }
    }
    pub fn id(&self) -> &str {
        match &self.target {
            DeleteObservation::Profile(p, _) => &p.id,
            DeleteObservation::Page(p) => &p.id,
        }
    }
    pub fn title(&self) -> &str {
        match &self.target {
            DeleteObservation::Profile(p, _) => &p.name,
            DeleteObservation::Page(p) => &p.title,
        }
    }
    /// Exact typed target and preflight roster, no bearer or wire URL.
    pub fn target_digest(&self) -> Result<[u8; 32]> {
        let bytes = match &self.target {
            DeleteObservation::Profile(profile, roster) => {
                serde_json::to_vec(&("profile", profile, roster))
            }
            DeleteObservation::Page(page) => serde_json::to_vec(&("page", page)),
        }
        .map_err(|_| Error::Local)?;
        ring::digest::digest(&ring::digest::SHA256, &bytes)
            .as_ref()
            .try_into()
            .map_err(|_| Error::Local)
    }
    pub fn matches_observed_profile(&self, profile: &Profile) -> bool {
        matches!(&self.target, DeleteObservation::Profile(row, _) if row == profile)
    }
    pub fn matches_observed_page(&self, page: &LibraryNode) -> bool {
        matches!(&self.target, DeleteObservation::Page(row) if row == page)
    }
    pub fn matches_credential(&self, secret: &str) -> bool {
        self.credential_digest.as_ref()
            == ring::digest::digest(&ring::digest::SHA256, secret.as_bytes()).as_ref()
    }
}
/// HTTP acceptance is not proof that asynchronous remote deletion completed.
#[derive(Debug, Serialize)]
pub struct DeleteReceipt {
    pub kind: DeleteKind,
    pub id: String,
    pub http_status: u16,
    pub deletion_proven: bool,
}
fn deletion_profile(a: &Account, id: &str, v: &Value) -> Result<(Profile, Vec<Profile>)> {
    let roster = creation_roster(v)?;
    let items = v
        .get("items")
        .and_then(Value::as_array)
        .ok_or(Error::Protocol)?;
    let raw = items
        .iter()
        .find(|item| item.get("id").and_then(Value::as_str) == Some(id))
        .ok_or(Error::NotFound)?;
    let row = roster.iter().find(|p| p.id == id).ok_or(Error::NotFound)?;
    if roster.len() < 2
        || raw.get("is_primary").and_then(Value::as_bool) != Some(false)
        || row.primary
        || a.remote_profile.as_deref() == Some(id)
        || a.remote_room.as_deref() == Some(row.room.as_str())
    {
        return Err(Error::Conflict);
    }
    Ok((row.clone(), roster))
}
fn deletion_page(a: &Account, id: &str, v: &Value) -> Result<LibraryNode> {
    let roster = parse_library(a, 25, v)?;
    let row = roster
        .items
        .into_iter()
        .find(|n| n.id == id)
        .ok_or(Error::NotFound)?;
    let items = v
        .get("items")
        .or_else(|| v.get("nodes"))
        .and_then(Value::as_array)
        .ok_or(Error::Protocol)?;
    let raw = items
        .iter()
        .find(|r| string(r, &["/id", "/page_id", "/node_id"]) == Some(id))
        .ok_or(Error::NotFound)?;
    // BotArk library exposes explicit page_id or node_type/type/layout. Never
    // accept its fallback 'page' kind for unknown rows, or use a separate node
    // ID as a page ID if there is contradictory identity information.
    let identified = raw.get("page_id").and_then(Value::as_str) == Some(id)
        || row
            .kind
            .as_deref()
            .is_some_and(|k| matches!(k, "page" | "document" | "spatial"));
    let contradicts = ["page_id", "id", "node_id"]
        .iter()
        .any(|key| raw.get(key).is_some_and(|v| v.as_str() != Some(id)));
    let not_page = ["node_type", "type", "layout"].iter().any(|key| {
        raw.get(key).is_some_and(|v| {
            !v.as_str()
                .is_some_and(|k| matches!(k, "page" | "document" | "spatial"))
        })
    });
    if !identified
        || contradicts
        || not_page
        || raw.get("file_id").is_some_and(|v| !v.is_null())
        || row.file_id.is_some()
        || id.starts_with("file_")
        || id.starts_with("file-")
        || id.starts_with("libfile_")
        || string(raw, &["/title", "/name"]).is_none_or(|s| s.trim().is_empty() || !clean(s, 512))
    {
        return Err(Error::Conflict);
    }
    Ok(row)
}
/// Local synthetic parser witness for desktop tests. No HTTP call or provider
/// receipt; production preview still requires the fresh authenticated reads.
#[cfg(feature = "desktop-smoke")]
#[doc(hidden)]
pub fn delete_draft_for_desktop_fixture(
    a: &Account,
    secret: &str,
    kind: DeleteKind,
    id: &str,
    value: &Value,
) -> Result<DeleteDraft> {
    base(a)?;
    let target = match kind {
        DeleteKind::Profile => {
            let (profile, roster) = deletion_profile(a, id, value)?;
            DeleteObservation::Profile(profile, roster)
        }
        DeleteKind::Page => DeleteObservation::Page(deletion_page(a, id, value)?),
    };
    Ok(DeleteDraft {
        account: a.clone(),
        target,
        credential_digest: ring::digest::digest(&ring::digest::SHA256, secret.as_bytes()),
    })
}
#[cfg(feature = "desktop-smoke")]
#[doc(hidden)]
pub fn delete_library_roster_for_desktop_fixture(
    a: &Account,
    secret: &str,
    value: &Value,
) -> Result<LibraryRoster> {
    let mut roster = parse_library(a, 25, value)?;
    roster.credential_pin = Some(LibraryCredentialPin(ring::digest::digest(
        &ring::digest::SHA256,
        secret.as_bytes(),
    )));
    Ok(roster)
}
impl Snapshot {
    /// UI/CLI must not delete a profile still pinned by any local account or
    /// local schedule, even under another alias. This cannot fence another app.
    pub fn check_dot_delete_unpinned(&self, draft: &DeleteDraft) -> Result<()> {
        self.active_account_for(&draft.account, crate::active_route::RouteUse::Management)?;
        if let DeleteObservation::Profile(p, _) = &draft.target
            && self
                .accounts
                .iter()
                .chain(self.schedules.iter().map(|s| &s.target))
                .any(|a| {
                    a.provider == Provider::Dot
                        && (a.remote_profile.as_deref() == Some(p.id.as_str())
                            || a.remote_room.as_deref() == Some(p.room.as_str()))
                })
        {
            return Err(Error::Conflict);
        }
        Ok(())
    }
}
/// Account-wide ChatGPT global memories returned by BotArk's GET /memories
/// (dotClient.ts exportDotMemorySnapshot, dotNormalizers.ts formatDotMemorySnapshot).
/// Not the selected profile's private memory, goals, or room transcripts. This
/// intentionally does not claim that every server-side memory was returned.
pub const MAX_MEMORY_ROWS: usize = 256;
pub const MAX_MEMORY_TEXT: usize = 16 * 1024;
pub struct AccountMemoryObservation {
    account_id: Id,
    workspace_id: Option<String>,
    // Never Debug, Serialize, store in Snapshot, import or inject as instructions.
    contents: Vec<zeroize::Zeroizing<String>>,
}
impl AccountMemoryObservation {
    pub fn account_id(&self) -> Id {
        self.account_id
    }
    pub fn workspace_id(&self) -> Option<&str> {
        self.workspace_id.as_deref()
    }
    pub fn contents(&self) -> impl ExactSizeIterator<Item = &str> {
        self.contents.iter().map(|s| s.as_str())
    }
}
fn parse_account_memories(a: &Account, v: &Value) -> Result<AccountMemoryObservation> {
    if a.provider != Provider::Dot {
        return Err(Error::Unsupported);
    }
    let rows = v
        .get("memories")
        .and_then(Value::as_array)
        .ok_or(Error::Protocol)?;
    if rows.len() > MAX_MEMORY_ROWS {
        return Err(Error::Limit);
    }
    let mut total = 0usize;
    let mut contents = Vec::with_capacity(rows.len());
    for row in rows {
        let content = row
            .get("content")
            .and_then(Value::as_str)
            .ok_or(Error::Protocol)?;
        if content.len() > MAX_MEMORY_TEXT {
            return Err(Error::Limit);
        }
        let content = content.trim();
        if content.is_empty()
            || content
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        {
            return Err(Error::Protocol);
        }
        total += content.len();
        if total > MAX_TEXT {
            return Err(Error::Limit);
        }
        contents.push(zeroize::Zeroizing::new(content.to_owned()));
    }
    Ok(AccountMemoryObservation {
        account_id: a.id,
        workspace_id: a.dot_account_id.clone(),
        contents,
    })
}
/// Private transport capability. Production construction is fixed to the
/// validated Dot origin; unit tests can exercise the same methods with a local
/// fixture. No environment variable or public endpoint override exists.
struct DotHttp<'a> {
    adapter: &'a Adapter,
    account: &'a Account,
    secret: Option<&'a str>,
    root: url::Url,
}
impl<'a> DotHttp<'a> {
    fn new(adapter: &'a Adapter, account: &'a Account, secret: Option<&'a str>) -> Result<Self> {
        Ok(Self {
            adapter,
            account,
            secret,
            root: base(account)?,
        })
    }
    /// Dot's native room-scoped image registration: POST multipart to the
    /// selected room, then one message POST using the returned file ID.
    /// No external upload URL, retry, or silent text-only fallback.
    fn send_image(
        &self,
        latest: &Message,
        image: crate::attachment::ApprovedImage<'_>,
        cancel: &AtomicBool,
    ) -> Result<crate::SendOutcome> {
        if latest.role != Role::User
            || latest.delivery != Delivery::Sending
            || latest.dot_file_upload.is_some()
            || latest.dot_reply_send.is_some()
            || latest.member.is_some()
            || latest.remote_id.is_some()
            || !latest.dot_attachments.is_empty()
            || latest.image.as_ref() != Some(image.receipt())
            || latest.dot_image_approval.as_ref().is_none_or(|approval| {
                !approval
                    .matches(self.account, &latest.text, image.receipt())
                    .unwrap_or(false)
            })
        {
            return Err(Error::Conflict);
        }
        let proof = self.verify_room(cancel)?;
        let room = proof.room();
        let root = &self.root;
        let upload = path(root, &["messaging", "rooms", room, "files"])?;
        let send = path(root, &["messaging", "rooms", room, "messages"])?;
        self.adapter.check_route(self.account)?;
        let key = Adapter::cred(self.account, self.secret)?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let form = image_form(&image)?;
        let mut request = self
            .adapter
            .client
            .post(upload)
            .bearer_auth(key)
            .header("Accept", "application/json")
            .header("Origin", "https://chatgpt.com")
            .header("Referer", "https://chatgpt.com/dots")
            .multipart(form);
        request = Adapter::dot_workspace_headers(request, self.account);
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let v = Adapter::json(Adapter::checked_dot(request.send())?)?;
        let att = room_attachment(&v, room)?;
        // Cancellation after upload does not send a message and cannot undo a
        // possibly registered orphan; never auto-delete or retry.
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let body = send_body(&latest.text, latest.id, vec![att])?;
        let v = Adapter::json(self.adapter.request(
            self.account,
            self.secret,
            send,
            reqwest::Method::POST,
            Some(body),
        )?)?;
        let remote_id = accepted_verified_message(&v, &proof, latest.id)?;
        Ok(crate::SendOutcome::Accepted {
            remote_id: Some(remote_id),
        })
    }
    fn send_text(
        &self,
        latest: &Message,
        request: Id,
        cancel: &AtomicBool,
    ) -> Result<crate::SendOutcome> {
        if latest.id != request
            || latest.role != Role::User
            || latest.delivery != Delivery::Sending
            || latest.image.is_some()
            || latest.dot_image_approval.is_some()
            || latest.dot_file_upload.is_some()
            || latest.dot_reply_send.is_some()
        {
            return Err(Error::Conflict);
        }
        let body = send_body(&latest.text, request, vec![])?;
        let proof = self.verify_room(cancel)?;
        let room = proof.room();
        let url = path(&self.root, &["messaging", "rooms", room, "messages"])?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let v = Adapter::json(self.adapter.request(
            self.account,
            self.secret,
            url,
            reqwest::Method::POST,
            Some(body),
        )?)?;
        // A successful HTTP response without an exact remote ID is ambiguous,
        // not a delivered message. No retry, even if the response is malformed.
        let remote_id = accepted_verified_message(&v, &proof, request)?;
        Ok(crate::SendOutcome::Accepted {
            remote_id: Some(remote_id),
        })
    }
    /// Combined reply+files verifies the exact source before the first
    /// upload and again before the final POST. Same independently observed
    /// around route as text reply; no lookup by filename or guessed ID.
    fn verify_reply_file_target(
        &self,
        proof: &crate::dot_room_proof::DotRoomProof,
        target: &Message,
        cancel: &AtomicBool,
    ) -> Result<Option<String>> {
        let secret = Adapter::cred(self.account, self.secret)?;
        if !proof.matches(self.account, secret) || !crate::dot_reply_send::text_target(target) {
            return Err(Error::Conflict);
        }
        let remote = target.remote_id.as_deref().ok_or(Error::Conflict)?;
        let (_, fresh, reported_scope) =
            self.verified_around(proof, remote, MAX_PAGE, cancel, |_, _| Ok(()))?;
        if fresh.remote_id != target.remote_id
            || fresh.role != target.role
            || fresh.text != target.text
            || fresh.dot_attachments != target.dot_attachments
            || !crate::dot_reply_send::text_target(&fresh)
            || crate::dot_observation::older_revision(
                crate::dot_observation::message_revision(&fresh),
                crate::dot_observation::message_revision(target),
            )
        {
            return Err(Error::Conflict);
        }
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        Ok(reported_scope)
    }

    /// Exact fresh message witness: shared by existing reviewed reply files
    /// and explicit read-only task inspection. The matched raw row stays
    /// transient; existing callers discard it without cloning.
    fn verified_around<T>(
        &self,
        proof: &crate::dot_room_proof::DotRoomProof,
        remote: &str,
        max_items: usize,
        cancel: &AtomicBool,
        inspect: impl FnOnce(&Value, &Message) -> Result<T>,
    ) -> Result<(T, Message, Option<String>)> {
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let mut around = path(
            &self.root,
            &["messaging", "rooms", proof.room(), "messages"],
        )?;
        around
            .query_pairs_mut()
            .append_pair("limit", "32")
            .append_pair("around", remote);
        let observed = Adapter::json(self.adapter.request(
            self.account,
            self.secret,
            around,
            reqwest::Method::GET,
            None,
        )?)?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        self.inspect_around_response(proof, remote, max_items, &observed, inspect)
    }

    fn inspect_around_response<T>(
        &self,
        proof: &crate::dot_room_proof::DotRoomProof,
        remote: &str,
        max_items: usize,
        observed: &Value,
        inspect: impl FnOnce(&Value, &Message) -> Result<T>,
    ) -> Result<(T, Message, Option<String>)> {
        if observed
            .get("room_id")
            .is_some_and(|v| v.as_str() != Some(proof.room()))
            || observed.get("data").is_some()
        {
            return Err(Error::Conflict);
        }
        let items = observed
            .get("items")
            .and_then(Value::as_array)
            .ok_or(Error::Protocol)?;
        if items.len() > max_items {
            return Err(Error::Limit);
        }
        // A contradictory secondary alias or tombstone in any matching row
        // must not disappear behind legacy normalization.
        let mut raw = None;
        for row in items {
            let aliases = [row.get("id"), row.get("message_id")];
            let normalized = aliases.map(|value| {
                value.and_then(|v| {
                    v.as_str()
                        .map(str::to_owned)
                        .or_else(|| v.as_u64().map(|n| n.to_string()))
                })
            });
            if !normalized.iter().any(|id| id.as_deref() == Some(remote)) {
                continue;
            }
            if aliases
                .iter()
                .zip(normalized.iter())
                .any(|(raw, id)| raw.is_some() && id.as_deref() != Some(remote))
                || raw.replace(row).is_some()
            {
                return Err(Error::Conflict);
            }
        }
        let raw = raw.ok_or(Error::NotFound)?;
        if has_deletion_marker(raw) {
            return Err(Error::Conflict);
        }
        // A reported scope is a transient equality witness, never a
        // routing selector or authority to infer a workspace header.
        let mut reported_scope = self.account.dot_account_id.as_deref();
        for doc in [observed, raw] {
            if let Some(scope) = doc.get("account_id") {
                let scope = scope
                    .as_str()
                    .filter(|v| valid_id(v))
                    .ok_or(Error::Protocol)?;
                if reported_scope.is_some_and(|expected| expected != scope) {
                    return Err(Error::Conflict);
                }
                reported_scope = Some(scope);
            }
        }
        let fresh = verified_live_message(proof, raw)?;
        let extra = inspect(raw, &fresh)?;
        Ok((extra, fresh, reported_scope.map(str::to_owned)))
    }
    /// All actual option-selection reads have an isolated strict decoder
    /// and the exact durable/cancellation guard at both request boundaries.
    fn option_selection_get(
        &self,
        request: &crate::dot_option_send::OptionTransportRequest<'_>,
        url: url::Url,
    ) -> Result<Value> {
        request.guard()?;
        let result = self
            .adapter
            .request(self.account, self.secret, url, reqwest::Method::GET, None)
            .and_then(crate::dot_option_transport::strict_json);
        request.guard()?;
        result
    }

    fn send_option_selection(
        &self,
        request: &crate::dot_option_send::OptionTransportRequest<'_>,
    ) -> Result<()> {
        use crate::dot_option_inspect::{QuestionObservation, ReplyScan, fresh_question};
        use crate::dot_option_transport::{
            body, check_page_scope, check_reply_evidence, check_reported_actor, check_scope,
            receipt, strict_json,
        };
        if self.account != request.account() || self.secret != Some(request.secret()) {
            return Err(Error::Conflict);
        }
        let row = request.row();
        let (profile_id, room_id) = target(self.account)?;
        let workspace = self
            .account
            .dot_account_id
            .as_deref()
            .ok_or(Error::Conflict)?;
        let remote = row.remote_id.as_deref().ok_or(Error::Conflict)?;
        let profile_url = path(&self.root, &["tbo", profile_id])?;
        let profile_doc = self.option_selection_get(request, profile_url)?;
        check_scope(&profile_doc, room_id, workspace)?;
        if profile_doc.get("id").and_then(Value::as_str) != Some(profile_id)
            || profile_doc.get("messaging_room_id").and_then(Value::as_str) != Some(room_id)
            || profile_doc.get("messagingRoomId").is_some()
            || profile_doc.get("activeRootThreadId").is_some()
        {
            return Err(Error::Conflict);
        }
        let profile = parse_profile(&profile_doc)?;
        crate::dot_room_proof::check_profile(self.account, &profile)?;
        let room_url = path(&self.root, &["messaging", "rooms", room_id])?;
        let room_doc = self.option_selection_get(request, room_url)?;
        check_scope(&room_doc, room_id, workspace)?;
        if room_doc.get("aeonId").is_some()
            || room_doc.get("appSource").is_some()
            || room_doc
                .get("members")
                .and_then(Value::as_array)
                .is_none_or(|members| {
                    members.iter().any(|member| {
                        member.get("aeonId").is_some() || member.get("accountUserId").is_some()
                    })
                })
        {
            return Err(Error::Conflict);
        }
        let proof = crate::dot_room_proof::DotRoomProof::from_observed(
            self.account,
            request.secret(),
            profile,
            &room_doc,
        )?;
        if !proof.matches(self.account, request.secret()) {
            return Err(Error::Conflict);
        }
        let read_card = || {
            let mut url = path(
                &self.root,
                &["messaging", "rooms", proof.room(), "messages"],
            )?;
            url.query_pairs_mut()
                .append_pair("limit", "32")
                .append_pair("around", remote);
            let doc = self.option_selection_get(request, url)?;
            check_page_scope(&doc, proof.room(), workspace)?;
            let (question, _, scope) =
                self.inspect_around_response(&proof, remote, MAX_PAGE, &doc, |raw, fresh| {
                    check_reported_actor(raw, Role::Assistant)?;
                    // Passive nil/missing metadata is not an authority to send.
                    // Explicit null plus a complete reply scan is still only
                    // best-effort observation; the server has no known CAS.
                    if raw
                        .pointer("/message_metadata/option_picker/selected")
                        .is_none_or(|v| !v.is_null())
                        || raw
                            .get("role")
                            .is_some_and(|v| v.as_str() != Some("assistant"))
                        || ["attachments", "images", "videos", "media", "files"]
                            .iter()
                            .any(|k| {
                                raw.get(*k).is_some_and(|x| {
                                    !x.is_null() && !x.as_array().is_some_and(Vec::is_empty)
                                })
                            })
                        || fresh.dot_observation.as_ref().is_none_or(|o| {
                            o.unsupported_widget_entries.is_some_and(|count| count != 0)
                        })
                    {
                        return Err(Error::Conflict);
                    }
                    let question = fresh_question(raw, fresh, row, &proof, workspace)?;
                    if !question.matches_send_choice(row, request.index(), request.literal()) {
                        return Err(Error::Conflict);
                    }
                    Ok(question)
                })?;
            if scope.as_deref() != Some(workspace) {
                return Err(Error::Conflict);
            }
            Ok(question)
        };
        let question = read_card()?;
        let mut scan = ReplyScan::default();
        let mut before: Option<String> = None;
        loop {
            let mut url = path(
                &self.root,
                &["messaging", "rooms", proof.room(), "messages"],
            )?;
            url.query_pairs_mut()
                .append_pair("limit", "32")
                .append_pair("reply_root_message_id", question.root());
            if let Some(cursor) = before.as_deref() {
                url.query_pairs_mut().append_pair("before", cursor);
            }
            let doc = self.option_selection_get(request, url)?;
            check_page_scope(&doc, proof.room(), workspace)?;
            check_reply_evidence(&doc, &proof, remote)?;
            before = scan.page(&doc, &proof, workspace, remote, &question)?;
            if before.is_none() {
                break;
            }
        }
        if scan.finish()? != QuestionObservation::NoSelectionObservedInCheckedReplies
            || read_card()? != question
        {
            return Err(Error::Conflict);
        }
        // One exact literal choice, immutable index and same request UUID.
        // No generic send, resume, retry, interpretation of current
        // answerability or substitute POST. The final read is not a CAS.
        let body = body(
            request.literal(),
            request.index(),
            request.request_id(),
            remote,
        )?;
        let url = path(
            &self.root,
            &["messaging", "rooms", proof.room(), "messages"],
        )?;
        request.guard()?;
        let result = self
            .adapter
            .request(
                self.account,
                self.secret,
                url,
                reqwest::Method::POST,
                Some(body),
            )
            .and_then(strict_json);
        request.guard()?;
        receipt(
            &result?,
            &proof,
            crate::dot_option_transport::ExpectedReceipt {
                workspace,
                question: remote,
                root: question.root(),
                request: request.request_id(),
                index: request.index(),
                literal: request.literal(),
            },
        )
    }

    fn inspect_option_question(
        &self,
        row: &Message,
        cancel: &AtomicBool,
        guard: &impl Fn() -> Result<()>,
    ) -> Result<crate::dot_option_inspect::QuestionObservation> {
        use crate::dot_option_inspect::{ReplyScan, fresh_question};
        guard()?;
        let (profile_id, _) = target(self.account)?;
        let secret = Adapter::cred(self.account, self.secret)?;
        crate::dot_room_proof::check_account_hint(self.account, secret)?;
        let workspace = self
            .account
            .dot_account_id
            .as_deref()
            .ok_or(Error::Conflict)?;
        let profile = self.profile(profile_id)?;
        guard()?;
        let proof = self.prove_observed_profile(self.account, profile, secret, cancel)?;
        if !proof.matches(self.account, secret) {
            return Err(Error::Conflict);
        }
        let remote = row.remote_id.as_deref().ok_or(Error::Conflict)?;
        let read_card = || {
            guard()?;
            let (question, _, scope) =
                self.verified_around(&proof, remote, MAX_PAGE, cancel, |raw, fresh| {
                    fresh_question(raw, fresh, row, &proof, workspace)
                })?;
            guard()?;
            if scope.as_deref() != Some(workspace) {
                return Err(Error::Conflict);
            }
            Ok(question)
        };
        let question = read_card()?;
        if let Some(terminal) = question.terminal() {
            return Ok(terminal);
        }
        let mut scan = ReplyScan::default();
        let mut before: Option<String> = None;
        loop {
            guard()?;
            let mut url = path(
                &self.root,
                &["messaging", "rooms", proof.room(), "messages"],
            )?;
            url.query_pairs_mut()
                .append_pair("limit", "32")
                .append_pair("reply_root_message_id", question.root());
            if let Some(cursor) = before.as_deref() {
                url.query_pairs_mut().append_pair("before", cursor);
            }
            let doc = Adapter::json(self.adapter.request(
                self.account,
                self.secret,
                url,
                reqwest::Method::GET,
                None,
            )?)?;
            guard()?;
            before = scan.page(&doc, &proof, workspace, remote, &question)?;
            if before.is_none() {
                break;
            }
        }
        let status = scan.finish()?;
        // Do not return a result against a question that changed during
        // inspection. This is observation, not a server atomic snapshot.
        if read_card()? != question {
            return Err(Error::Conflict);
        }
        guard()?;
        Ok(status)
    }
    fn inspect_attached_task(
        &self,
        target_row: &Message,
        task_origin: &crate::dot_attached_task::TaskOrigin,
        cancel: &AtomicBool,
        guard: &impl Fn() -> Result<()>,
    ) -> Result<crate::dot_attached_task::TaskDetails> {
        // Same exact profile/member proof as verify_room, with the review
        // guard between each GET as well as before/after the task reads.
        guard()?;
        let (profile_id, _) = target(self.account)?;
        let secret = Adapter::cred(self.account, self.secret)?;
        crate::dot_room_proof::check_account_hint(self.account, secret)?;
        let profile = self.profile(profile_id)?;
        guard()?;
        let proof = self.prove_observed_profile(self.account, profile, secret, cancel)?;
        if !proof.matches(self.account, secret) {
            return Err(Error::Conflict);
        }
        guard()?;
        let remote = target_row.remote_id.as_deref().ok_or(Error::Conflict)?;
        let (task_id, fresh, reported_scope) = self.verified_around(
            &proof,
            remote,
            32,
            cancel,
            crate::dot_attached_task::exact_thread_attachment,
        )?;
        guard()?;
        let configured = self
            .account
            .dot_account_id
            .as_deref()
            .ok_or(Error::Conflict)?;
        if reported_scope.as_deref() != Some(configured)
            || fresh.remote_id != target_row.remote_id
            || fresh.role != target_row.role
            || fresh.text != target_row.text
            || fresh.dot_attachments != target_row.dot_attachments
            || crate::dot_observation::verified_created_at_ns(&fresh, proof.room())
                != crate::dot_observation::verified_created_at_ns(target_row, proof.room())
            || crate::dot_observation::message_revision(&fresh)
                != crate::dot_observation::message_revision(target_row)
        {
            return Err(Error::Conflict);
        }
        // The task ID comes only from the fresh exact member/room message,
        // never from local count metadata, a guessed ID or a provider URL.
        task_origin.read_status(
            self.adapter,
            crate::dot_attached_task::TaskStatusSource {
                account: self.account,
                secret,
                proof: &proof,
                row: target_row,
                thread_id: &task_id,
            },
            guard,
        )
    }
    fn send_reply(
        &self,
        claim: &crate::dot_reply_send::ReplyClaim,
        cancel: &AtomicBool,
    ) -> Result<crate::SendOutcome> {
        let secret = Adapter::cred(self.account, self.secret)?;
        if !claim.exact(self.account, secret) || !crate::dot_reply_send::text_target(claim.target())
        {
            return Err(Error::Conflict);
        }
        let proof = self.verify_room(cancel)?;
        let room = proof.room();
        let target = claim.target();
        let remote = target.remote_id.as_deref().ok_or(Error::Conflict)?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let mut around = path(&self.root, &["messaging", "rooms", room, "messages"])?;
        around
            .query_pairs_mut()
            .append_pair("limit", "32")
            .append_pair("around", remote);
        let observed = Adapter::json(self.adapter.request(
            self.account,
            self.secret,
            around,
            reqwest::Method::GET,
            None,
        )?)?;
        if observed
            .get("room_id")
            .is_some_and(|v| v.as_str() != Some(room))
        {
            return Err(Error::Conflict);
        }
        let items = observed
            .get("items")
            .and_then(Value::as_array)
            .ok_or(Error::Protocol)?;
        if items.len() > 32 {
            return Err(Error::Limit);
        }
        let mut matching = items
            .iter()
            .filter(|v| message_id(v).as_deref() == Some(remote));
        let raw = matching.next().ok_or(Error::NotFound)?;
        if matching.next().is_some() || has_deletion_marker(raw) {
            return Err(Error::Conflict);
        }
        let fresh = verified_live_message(&proof, raw)?;
        if fresh.role != target.role
            || fresh.text != target.text
            || fresh.dot_attachments != target.dot_attachments
            || !crate::dot_reply_send::text_target(&fresh)
            || crate::dot_observation::older_revision(
                crate::dot_observation::message_revision(&fresh),
                crate::dot_observation::message_revision(target),
            )
        {
            return Err(Error::Conflict);
        }
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let mut body = send_body(&claim.message().text, claim.message().id, vec![])?;
        body["reply_to"] = json!({"message_id":remote});
        let url = path(&self.root, &["messaging", "rooms", room, "messages"])?;
        let response = Adapter::json(self.adapter.request(
            self.account,
            self.secret,
            url,
            reqwest::Method::POST,
            Some(body),
        )?)?;
        let ack = accepted_verified_message(&response, &proof, claim.message().id)?;
        // A missing/contradictory relationship echo is ambiguous, even
        // when the generic send receipt is valid. Never retry an ordinary send.
        if response
            .pointer("/reply_to/message_id")
            .and_then(Value::as_str)
            != Some(remote)
            || response
                .pointer("/reply_to/room_id")
                .is_some_and(|r| r.as_str() != Some(room))
        {
            return Err(Error::Protocol);
        }
        Ok(crate::SendOutcome::Accepted {
            remote_id: Some(ack),
        })
    }
    fn live(
        &self,
        cancel: &AtomicBool,
        observe: impl FnMut(LiveObservation) -> Result<()>,
    ) -> Result<usize> {
        let proof = self.verify_room(cancel)?;
        let room = proof.room();
        let url = path(&self.root, &["messaging", "rooms", room, "live"])?;
        self.adapter.check_route(self.account)?;
        let key = Adapter::cred(self.account, self.secret)?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let mut request = self
            .adapter
            .client
            .post(url)
            .bearer_auth(key)
            .header("Accept", "text/event-stream")
            .header("Origin", "https://chatgpt.com")
            .header("Referer", "https://chatgpt.com/dots")
            .timeout(std::time::Duration::from_secs(20));
        request = Adapter::dot_workspace_headers(request, self.account);
        let response = request.send().map_err(|_| Error::Transport)?;
        Adapter::dot_status(&response)?;
        if !response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|s| s.split(';').next() == Some("text/event-stream"))
        {
            return Err(Error::Protocol);
        }
        read_live(self.account, &proof, response, cancel, observe)
    }
    fn download(&self, target: &DownloadTarget, cancel: &AtomicBool) -> Result<Downloaded> {
        let resolved = self.resolve_download(target, cancel)?;
        fetch_file(self, target, resolved, cancel)
    }
    /// Direct-room attachment metadata is distinct from account Library
    /// metadata. Never retry a failed room lookup through the Library route.
    fn resolve_download(
        &self,
        target: &DownloadTarget,
        cancel: &AtomicBool,
    ) -> Result<DownloadUrl> {
        if self.account != &target.account || !valid_id(&target.file_id) {
            return Err(Error::Conflict);
        }
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let (url, room) = match (&target.library_node_id, &target.message_id) {
            (Some(node), None) => {
                // Existing explicit library lookup stays separately scoped.
                let fresh = self.library(25)?;
                fresh.download_target(self.account, node, &target.file_id)?;
                (
                    path(&self.root, &["files", "download", &target.file_id])?,
                    None,
                )
            }
            (None, Some(message)) if valid_id(message) => {
                // Revalidate the exact current profile/room and credential,
                // including remote DM member identity, before requesting files.
                let proof = self.verify_room(cancel)?;
                if !proof.matches(self.account, Adapter::cred(self.account, self.secret)?) {
                    return Err(Error::Conflict);
                }
                let room = proof.room().to_owned();
                (
                    path(
                        &self.root,
                        &["messaging", "rooms", &room, "files", &target.file_id],
                    )?,
                    Some(room),
                )
            }
            _ => return Err(Error::Conflict),
        };
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let v = Adapter::json(self.adapter.request(
            self.account,
            self.secret,
            url,
            reqwest::Method::GET,
            None,
        )?)?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        resolve_download_metadata(&v, &target.file_id, room.as_deref())
    }
    fn resolve_account_file(
        &self,
        plan: &AccountFileDownloadPlan,
        cancel: &AtomicBool,
    ) -> AccountFileDownloadResult<DownloadUrl> {
        let secret = Adapter::cred(self.account, self.secret)?;
        if !plan.matches_transport(self.account, secret) {
            return Err(Error::Conflict.into());
        }
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled.into());
        }
        // Explicit BotArk account-file route. A single fresh verified latest
        // DM page must prove exact current source; no fallback or auto retry.
        let (verified, wire) = self.verified_history_page_with_wire(None, MAX_PAGE, cancel)?;
        let observation =
            verify_account_file_history(plan, verified.proof(), verified.page(), &wire)?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled.into());
        }
        let scope = match observation {
            AccountFileHistoryObservation::ExactScope(scope) => scope,
            AccountFileHistoryObservation::LatestPageMiss => {
                return Err(AccountFileDownloadError::LatestPageMiss);
            }
        };
        let url = path(&self.root, &["files", "download", plan.file_id()])?;
        let metadata = Adapter::json(self.adapter.request(
            self.account,
            self.secret,
            url,
            reqwest::Method::GET,
            None,
        )?)?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled.into());
        }
        Ok(resolve_account_file_metadata(
            plan,
            scope.as_deref(),
            &metadata,
        )?)
    }
    fn download_account_file(
        &self,
        plan: &AccountFileDownloadPlan,
        cancel: &AtomicBool,
    ) -> AccountFileDownloadResult<Downloaded> {
        let resolved = self.resolve_account_file(plan, cancel)?;
        Ok(fetch_file(self, &plan.target, resolved, cancel)?)
    }
    fn account_memories(&self, cancel: &AtomicBool) -> Result<AccountMemoryObservation> {
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let url = path(&self.root, &["memories"])?;
        let v = Adapter::json(self.adapter.request(
            self.account,
            self.secret,
            url,
            reqwest::Method::GET,
            None,
        )?)?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        parse_account_memories(self.account, &v)
    }
    fn observe_deletion(&self, kind: DeleteKind, id: &str) -> Result<DeleteObservation> {
        if !valid_id(id) {
            return Err(Error::Invalid("deletion target id"));
        }
        match kind {
            DeleteKind::Profile => {
                let mut u = path(&self.root, &["tbo"])?;
                u.query_pairs_mut().append_pair("limit", "25");
                let v = Adapter::json(self.adapter.request(
                    self.account,
                    self.secret,
                    u,
                    reqwest::Method::GET,
                    None,
                )?)?;
                let (p, roster) = deletion_profile(self.account, id, &v)?;
                let u = path(&self.root, &["tbo", id])?;
                let detail = Adapter::json(self.adapter.request(
                    self.account,
                    self.secret,
                    u,
                    reqwest::Method::GET,
                    None,
                )?)?;
                if detail.get("is_primary").and_then(Value::as_bool) != Some(false)
                    || parse_profile(&detail)? != p
                {
                    return Err(Error::Conflict);
                }
                Ok(DeleteObservation::Profile(p, roster))
            }
            DeleteKind::Page => {
                let mut u = path(&self.root, &["files", "library", "nodes"])?;
                u.query_pairs_mut()
                    .append_pair("limit", "25")
                    .append_pair("include_pages", "true");
                let v = Adapter::json(self.adapter.request(
                    self.account,
                    self.secret,
                    u,
                    reqwest::Method::GET,
                    None,
                )?)?;
                Ok(DeleteObservation::Page(deletion_page(
                    self.account,
                    id,
                    &v,
                )?))
            }
        }
    }
    fn preview_delete(
        &self,
        kind: DeleteKind,
        id: &str,
        cancel: &AtomicBool,
    ) -> Result<DeleteDraft> {
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let credential = Adapter::cred(self.account, self.secret)?;
        let target = self.observe_deletion(kind, id)?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        Ok(DeleteDraft {
            account: self.account.clone(),
            target,
            credential_digest: ring::digest::digest(&ring::digest::SHA256, credential.as_bytes()),
        })
    }
    fn delete_reviewed(&self, draft: DeleteDraft, cancel: &AtomicBool) -> Result<DeleteReceipt> {
        if !draft.matches(self.account) {
            return Err(Error::Conflict);
        }
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let credential = Adapter::cred(self.account, self.secret)?;
        if draft.credential_digest.as_ref()
            != ring::digest::digest(&ring::digest::SHA256, credential.as_bytes()).as_ref()
        {
            return Err(Error::Conflict);
        }
        let observed = self.observe_deletion(draft.kind(), draft.id())?;
        if observed != draft.target {
            return Err(Error::Conflict);
        }
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let route = match draft.kind() {
            DeleteKind::Profile => "tbo",
            DeleteKind::Page => "pages",
        };
        let url = path(&self.root, &[route, draft.id()])?;
        let response = self.adapter.request(
            self.account,
            self.secret,
            url,
            reqwest::Method::DELETE,
            None,
        )?;
        Ok(DeleteReceipt {
            kind: draft.kind(),
            id: draft.id().into(),
            http_status: response.status().as_u16(),
            deletion_proven: false,
        })
    }
    fn profiles(&self) -> Result<Vec<Profile>> {
        Ok(self.profile_roster()?.profiles)
    }
    fn profile_roster(&self) -> Result<ProfileRoster> {
        let mut u = path(&self.root, &["tbo"])?;
        u.query_pairs_mut().append_pair("limit", "25");
        parse_profile_roster(&Adapter::json(self.adapter.request(
            self.account,
            self.secret,
            u,
            reqwest::Method::GET,
            None,
        )?)?)
    }
    fn primary_observation(
        &self,
        cancel: &AtomicBool,
    ) -> Result<crate::dot_primary::PrimaryObservation> {
        use crate::dot_primary::{PrimaryObservation, PrimarySelection};
        let secret = Adapter::cred(self.account, self.secret)?;
        crate::dot_room_proof::check_account_hint(self.account, secret)?;
        let get = |parts: &[&str]| -> Result<Value> {
            if cancel.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            let url = path(&self.root, parts)?;
            let value = Adapter::json(self.adapter.request(
                self.account,
                self.secret,
                url,
                reqwest::Method::GET,
                None,
            )?)?;
            if cancel.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            Ok(value)
        };
        let Some(selection) = PrimarySelection::parse(&get(&["tbo", "primary"])?)? else {
            return Ok(PrimaryObservation::unavailable(self.account, secret));
        };
        let profile = selection.verify_profile(&get(&["tbo", "by-thread", selection.thread()])?)?;
        let room = get(&["messaging", "rooms", selection.room()])?;
        selection.observed(self.account, secret, profile, &room)
    }
    fn profile_creation_roster(&self) -> Result<Vec<Profile>> {
        let mut u = path(&self.root, &["tbo"])?;
        u.query_pairs_mut().append_pair("limit", "25");
        creation_roster(&Adapter::json(self.adapter.request(
            self.account,
            self.secret,
            u,
            reqwest::Method::GET,
            None,
        )?)?)
    }
    #[cfg(test)]
    fn preview_create_profile(
        &self,
        name: &str,
        cancel: &AtomicBool,
    ) -> Result<ProfileCreateDraft> {
        self.preview_create_profile_color(name, None, cancel)
    }
    fn preview_create_profile_color(
        &self,
        name: &str,
        color: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<ProfileCreateDraft> {
        let (name, color) = profile_creation_inputs(name, color)?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let credential = Adapter::cred(self.account, self.secret)?;
        let roster = self.profile_creation_roster()?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        Ok(ProfileCreateDraft {
            account: self.account.clone(),
            name: name.into(),
            color: color.map(str::to_owned),
            roster,
            credential_digest: ring::digest::digest(&ring::digest::SHA256, credential.as_bytes()),
        })
    }
    fn create_profile(
        &self,
        draft: ProfileCreateDraft,
        cancel: &AtomicBool,
    ) -> Result<ProfileCreateReceipt> {
        if !draft.matches(self.account) {
            return Err(Error::Conflict);
        }
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let credential = Adapter::cred(self.account, self.secret)?;
        let credential_digest = ring::digest::digest(&ring::digest::SHA256, credential.as_bytes());
        if draft.credential_digest.as_ref() != credential_digest.as_ref() {
            return Err(Error::Conflict);
        }
        if self.profile_creation_roster()? != draft.roster {
            return Err(Error::Conflict);
        }
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        // Exact BotArk createDot request (dotClient.ts). There is no retry
        // or fallback after POST and no implicit profile/room selection.
        let u = path(&self.root, &["tbo"])?;
        let mut body = json!({
            "display_name": draft.name,
            "create_thread": true,
            "create_additional": draft.additional(),
            "should_initialize": true
        });
        if let Some(color) = draft.color.as_deref() {
            body["color"] = json!(color);
        }
        let response = Adapter::json(self.adapter.request(
            self.account,
            self.secret,
            u,
            reqwest::Method::POST,
            Some(body),
        )?)?;
        create_profile_receipt(&draft, &response)
    }
    fn profile(&self, id: &str) -> Result<Profile> {
        if !valid_id(id) {
            return Err(Error::Invalid("Dot profile id"));
        }
        let u = path(&self.root, &["tbo", id])?;
        let p = parse_profile(&Adapter::json(self.adapter.request(
            self.account,
            self.secret,
            u,
            reqwest::Method::GET,
            None,
        )?)?)?;
        if p.id != id {
            return Err(Error::Conflict);
        }
        Ok(p)
    }
    fn runtime_status(&self) -> Result<RuntimeObservation> {
        let (profile, _) = target(self.account)?;
        runtime_observation(self.account, &self.profile(profile)?)
    }
    fn change_runtime(
        &self,
        change: RuntimeChange,
        cancel: &AtomicBool,
    ) -> Result<RuntimeObservation> {
        if !change.matches(self.account) {
            return Err(Error::Conflict);
        }
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let current = self.runtime_status()?;
        if current != change.before {
            return Err(Error::Conflict);
        }
        let route = if change.desired_paused {
            "pause"
        } else {
            "resume"
        };
        let url = path(
            &self.root,
            &["tbo", &change.before.profile, "runtime", route],
        )?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        // One explicit write; do not infer success from arbitrary status/JSON
        // or automatically resume after pause. Verify the freshly fetched state.
        let _ = self.adapter.request(
            self.account,
            self.secret,
            url,
            reqwest::Method::POST,
            Some(json!({})),
        )?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let observed = self.runtime_status()?;
        if observed.paused != change.desired_paused {
            return Err(Error::Conflict);
        }
        Ok(observed)
    }
    fn change_other_profile_runtime(
        &self,
        draft: OtherProfileRuntimeDraft,
        cancel: &AtomicBool,
    ) -> Result<Profile> {
        if !draft.matches(self.account, self.secret)
            || self.account.remote_profile.as_deref() == Some(draft.before.id.as_str())
            || self.account.remote_room.as_deref() == Some(draft.before.room.as_str())
        {
            return Err(Error::Conflict);
        }
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        // Re-observe the exact reviewed row, not a first/default profile.
        let current = self.profiles()?;
        if current.iter().find(|p| p.id == draft.before.id) != Some(&draft.before) {
            return Err(Error::Conflict);
        }
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        if self.profile(&draft.before.id)? != draft.before {
            return Err(Error::Conflict);
        }
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let route = if draft.desired_paused {
            "pause"
        } else {
            "resume"
        };
        let url = path(&self.root, &["tbo", &draft.before.id, "runtime", route])?;
        // One exact request. Never pause/resume a different profile, auto
        // select, retry or run a cancellation pulse.
        let _ = self.adapter.request(
            self.account,
            self.secret,
            url,
            reqwest::Method::POST,
            Some(json!({})),
        )?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let observed = self.profile(&draft.before.id)?;
        if observed.room != draft.before.room
            || observed.thread != draft.before.thread
            || observed.primary != draft.before.primary
            || observed.paused != Some(draft.desired_paused)
        {
            return Err(Error::Conflict);
        }
        Ok(observed)
    }
    fn library_value(&self, limit: usize) -> Result<Value> {
        if !(1..=25).contains(&limit) {
            return Err(Error::Invalid("library limit"));
        }
        let mut u = path(&self.root, &["files", "library", "nodes"])?;
        u.query_pairs_mut()
            .append_pair("limit", &limit.to_string())
            .append_pair("include_pages", "true");
        Adapter::json(self.adapter.request(
            self.account,
            self.secret,
            u,
            reqwest::Method::GET,
            None,
        )?)
    }
    fn library_credential_pin(&self) -> Result<LibraryCredentialPin> {
        Ok(LibraryCredentialPin(ring::digest::digest(
            &ring::digest::SHA256,
            Adapter::cred(self.account, self.secret)?.as_bytes(),
        )))
    }
    fn library_observation(&self, limit: usize, value: &Value) -> Result<LibraryRoster> {
        let mut roster = parse_library(self.account, limit, value)?;
        roster.credential_pin = Some(self.library_credential_pin()?);
        Ok(roster)
    }
    fn library(&self, limit: usize) -> Result<LibraryRoster> {
        self.library_observation(limit, &self.library_value(limit)?)
    }
    fn resolve_library_url_only(
        &self,
        target: &LibraryUrlOnlyTarget,
        cancel: &AtomicBool,
    ) -> Result<DownloadUrl> {
        if &target.account != self.account
            || target.credential_pin.0.as_ref() != self.library_credential_pin()?.0.as_ref()
        {
            return Err(Error::Conflict);
        }
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        // One fresh authenticated roster on the currently exact account,
        // workspace, proxy and credential. No history/name/file-id fallback.
        let value = self.library_value(25)?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let fresh = self
            .library_observation(25, &value)?
            .url_only_target(self.account, target.node_id())?;
        if fresh.node != target.node || fresh.workspace_pin != target.workspace_pin {
            return Err(Error::Conflict);
        }
        Ok(resolve_library_node_url(self.account, &value, target.node_id())?.download)
    }
    fn download_library_url_only(
        &self,
        target: &LibraryUrlOnlyTarget,
        cancel: &AtomicBool,
    ) -> Result<LibraryUrlOnlyDownloaded> {
        let resolved = self.resolve_library_url_only(target, cancel)?;
        finish_library_url_only(self, target, resolved, cancel)
    }
    fn preview_library_url_only(
        &self,
        plan: &LibraryUrlOnlyPreviewPlan,
        cancel: &AtomicBool,
    ) -> Result<LibraryUrlOnlyPreview> {
        let resolved = self.resolve_library_url_only(&plan.target, cancel)?;
        let download =
            finish_library_url_only_fetch(self, &plan.target, resolved, cancel, Some(plan.nonce))?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let preview = plan.sanitize(download)?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        Ok(preview)
    }
    fn create_page(&self, draft: PageDraft, cancel: &AtomicBool) -> Result<PageReceipt> {
        if !draft.matches(self.account) {
            return Err(Error::Conflict);
        }
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let url = path(&self.root, &["pages"])?;
        let body = json!({"title":draft.title,"layout":draft.layout.as_str()});
        let value = Adapter::json(self.adapter.request(
            self.account,
            self.secret,
            url,
            reqwest::Method::POST,
            Some(body),
        )?)?;
        // No automatic retry: even a malformed receipt may follow a real creation.
        page_receipt(&draft, &value)
    }
    fn threads(&self) -> Result<ThreadRoster> {
        let (profile, room) = target(self.account)?;
        let p = self.profile(profile)?;
        if p.room != room {
            return Err(Error::Conflict);
        }
        let u = path(&self.root, &["tbo", profile, "threads"])?;
        parse_threads(
            &p,
            &Adapter::json(self.adapter.request(
                self.account,
                self.secret,
                u,
                reqwest::Method::GET,
                None,
            )?)?,
        )
    }
    fn verify_room(&self, cancel: &AtomicBool) -> Result<crate::dot_room_proof::DotRoomProof> {
        let (profile_id, _) = target(self.account)?;
        let secret = Adapter::cred(self.account, self.secret)?;
        crate::dot_room_proof::check_account_hint(self.account, secret)?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let profile = self.profile(profile_id)?;
        self.prove_observed_profile(self.account, profile, secret, cancel)
    }
    /// Shared exact candidate DM proof, using the same account/workspace
    /// credential and endpoint as the observed profile detail.
    fn prove_observed_profile(
        &self,
        account: &Account,
        profile: Profile,
        secret: &str,
        cancel: &AtomicBool,
    ) -> Result<crate::dot_room_proof::DotRoomProof> {
        let (_, room_id) = target(account)?;
        crate::dot_room_proof::check_profile(account, &profile)?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let room_url = path(&self.root, &["messaging", "rooms", room_id])?;
        let room = Adapter::json(self.adapter.request(
            account,
            Some(secret),
            room_url,
            reqwest::Method::GET,
            None,
        )?)?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        crate::dot_room_proof::DotRoomProof::from_observed(account, secret, profile, &room)
    }
    fn verify_profile_switch(
        &self,
        plan: crate::dot_profile_switch::ProfileSwitchPlan,
        cancel: &AtomicBool,
    ) -> Result<crate::dot_profile_switch::VerifiedProfileSwitch> {
        if self.account != plan.account() {
            return Err(Error::Conflict);
        }
        let secret = Adapter::cred(self.account, self.secret)?;
        crate::dot_room_proof::check_account_hint(self.account, secret)?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let profile = self.profile(plan.profile())?;
        let candidate = plan.candidate(&profile)?;
        let proof = self.prove_observed_profile(&candidate, profile.clone(), secret, cancel)?;
        crate::dot_profile_switch::VerifiedProfileSwitch::observed(
            plan, profile, candidate, proof, secret,
        )
    }
    fn verified_history_page(
        &self,
        after: Option<&str>,
        limit: usize,
        cancel: &AtomicBool,
    ) -> Result<VerifiedHistoryPage> {
        Ok(self
            .verified_history_page_with_wire(after, limit, cancel)?
            .0)
    }
    fn verified_history_page_with_wire(
        &self,
        after: Option<&str>,
        limit: usize,
        cancel: &AtomicBool,
    ) -> Result<(VerifiedHistoryPage, Value)> {
        if !(1..=MAX_PAGE).contains(&limit) || after.is_some_and(|id| !valid_id(id)) {
            return Err(Error::Invalid("history page"));
        }
        let proof = self.verify_room(cancel)?;
        let secret = Adapter::cred(self.account, self.secret)?;
        if !proof.matches(self.account, secret) {
            return Err(Error::Conflict);
        }
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let mut url = path(
            &self.root,
            &["messaging", "rooms", proof.room(), "messages"],
        )?;
        url.query_pairs_mut()
            .append_pair("limit", &limit.to_string());
        if let Some(after) = after {
            url.query_pairs_mut().append_pair("after", after);
        }
        let response = Adapter::json(self.adapter.request(
            self.account,
            self.secret,
            url,
            reqwest::Method::GET,
            None,
        )?)?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let page = parse_page_with_proof(self.account, after, limit, &response, Some(&proof))?;
        Ok((VerifiedHistoryPage { proof, page }, response))
    }
    fn older_history_page(
        &self,
        scope: crate::dot_history_older::OlderHistoryScope,
        generation: Id,
        cancel: &AtomicBool,
    ) -> Result<crate::dot_history_older::OlderHistoryPage> {
        let before = scope.before(self.account, generation)?;
        let proof = self.verify_room(cancel)?;
        let secret = Adapter::cred(self.account, self.secret)?;
        if !proof.matches(self.account, secret) {
            return Err(Error::Conflict);
        }
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let mut url = path(
            &self.root,
            &["messaging", "rooms", proof.room(), "messages"],
        )?;
        url.query_pairs_mut()
            .append_pair("limit", &MAX_PAGE.to_string())
            .append_pair("before", before);
        let response = Adapter::json(self.adapter.request(
            self.account,
            self.secret,
            url,
            reqwest::Method::GET,
            None,
        )?)?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        // Older history is an explicit chronological import. Require exact
        // declared room and unambiguous aliases for every returned row.
        let rows = response
            .get("items")
            .or_else(|| response.get("data"))
            .and_then(Value::as_array)
            .ok_or(Error::Protocol)?;
        if rows.len() > MAX_PAGE {
            return Err(Error::Limit);
        }
        if rows.iter().any(|row|row.get("room_id").and_then(Value::as_str)!=Some(proof.room())
            || matches!((row.get("id"),row.get("message_id")),(Some(id),Some(alias)) if id!=alias)) {
            return Err(Error::Conflict);
        }
        let page = parse_page_with_proof(self.account, None, MAX_PAGE, &response, Some(&proof))?;
        crate::dot_history_older::OlderHistoryPage::from_verified(scope, page)
    }
    fn history_page(&self, after: Option<&str>, limit: usize) -> Result<HistoryPage> {
        Ok(self
            .verified_history_page(after, limit, &AtomicBool::new(false))?
            .into_parts()
            .1)
    }
    fn history_forward_page(
        &self,
        token: &crate::dot_history_cursor::ForwardToken,
        generation: Id,
        proof: &crate::dot_room_proof::DotRoomProof,
        cancel: &AtomicBool,
    ) -> Result<HistoryPage> {
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let secret = Adapter::cred(self.account, self.secret)?;
        if !proof.matches(self.account, secret) {
            return Err(Error::Conflict);
        }
        let room = proof.room();
        let cursor = token.value(self.account, generation)?;
        let mut u = path(&self.root, &["messaging", "rooms", room, "messages"])?;
        u.query_pairs_mut()
            .append_pair("limit", &MAX_PAGE.to_string())
            .append_pair("after", cursor);
        // Stop/navigation may have cancelled the prior page during validation.
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        // Do not hand an opaque continuation to the legacy message-anchor
        // parser or group projection. It is only valid within this GET chain.
        let mut page = parse_page_with_proof(
            self.account,
            None,
            MAX_PAGE,
            &Adapter::json(self.adapter.request(
                self.account,
                self.secret,
                u,
                reqwest::Method::GET,
                None,
            )?)?,
            Some(proof),
        )?;
        page.cursors.attach_request(token);
        Ok(page)
    }
    fn history_catch_up(
        &self,
        after: Option<&str>,
        generation: Id,
        cancel: &AtomicBool,
    ) -> Result<crate::dot_history_cursor::HistoryCatchUp> {
        let mut scan =
            crate::dot_history_cursor::ForwardScan::new(self.account, generation, after)?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let (proof, mut page) = self
            .verified_history_page(after, MAX_PAGE, cancel)?
            .into_parts();
        loop {
            if cancel.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            match scan.accept(page)? {
                Some(token) => {
                    page = self.history_forward_page(&token, generation, &proof, cancel)?;
                }
                None => return scan.finish(),
            }
        }
    }
}
/// Only the opaque borrowed token from a consumed admitted option lease
/// can select this one-shot transport. Uses a no-protocol-retry client.
pub(crate) fn send_option_selection(
    request: &crate::dot_option_send::OptionTransportRequest<'_>,
) -> Result<()> {
    request.guard()?;
    let adapter = Adapter::for_option_selection(request.account())?;
    DotHttp::new(&adapter, request.account(), Some(request.secret()))?
        .send_option_selection(request)
}
#[cfg(any(test, feature = "desktop-smoke"))]
pub(crate) fn send_option_selection_fixture(
    request: &crate::dot_option_send::OptionTransportRequest<'_>,
    root: url::Url,
) -> Result<()> {
    if root.scheme() != "http"
        || root.host_str() != Some("127.0.0.1")
        || root.port().is_none()
        || root.path() != "/backend-api"
        || !root.username().is_empty()
        || root.password().is_some()
        || root.query().is_some()
        || root.fragment().is_some()
        || request.secret() != "synthetic-option-send-token"
        || request.account().proxy.is_some()
        || request.account().remote_profile.as_deref() != Some("fixture-option-send-profile")
        || request.account().remote_room.as_deref() != Some("fixture-option-send-room")
        || request.account().dot_account_id.as_deref() != Some("fixture-option-send-workspace")
    {
        return Err(Error::Invalid("local option selection fixture endpoint"));
    }
    request.guard()?;
    let adapter = Adapter::for_option_selection(request.account())?;
    DotHttp {
        adapter: &adapter,
        account: request.account(),
        secret: Some(request.secret()),
        root,
    }
    .send_option_selection(request)
}

/// Called only by a consumed confirmed question inspection worker.
pub(crate) fn read_option_question(
    adapter: &Adapter,
    account: &Account,
    secret: &str,
    row: &Message,
    cancel: &AtomicBool,
    guard: &impl Fn() -> Result<()>,
) -> Result<crate::dot_option_inspect::QuestionObservation> {
    DotHttp::new(adapter, account, Some(secret))?.inspect_option_question(row, cancel, guard)
}
#[cfg(any(test, feature = "desktop-smoke"))]
pub(crate) fn read_option_question_fixture(
    adapter: &Adapter,
    account: &Account,
    secret: &str,
    row: &Message,
    cancel: &AtomicBool,
    guard: &impl Fn() -> Result<()>,
    root: url::Url,
) -> Result<crate::dot_option_inspect::QuestionObservation> {
    if root.scheme() != "http"
        || root.host_str() != Some("127.0.0.1")
        || root.port().is_none()
        || root.path() != "/backend-api"
        || !root.username().is_empty()
        || root.password().is_some()
        || root.query().is_some()
        || root.fragment().is_some()
        || secret != "synthetic-option-inspect-token"
        || account.proxy.is_some()
        || account.remote_profile.as_deref() != Some("fixture-profile")
        || account.remote_room.as_deref() != Some("fixture-room")
        || account.dot_account_id.as_deref() != Some("fixture-option-workspace")
    {
        return Err(Error::Invalid("local option inspection fixture endpoint"));
    }
    DotHttp {
        adapter,
        account,
        secret: Some(secret),
        root,
    }
    .inspect_option_question(row, cancel, guard)
}
/// Called only by a consumed, still-current attached-task review worker.
pub(crate) fn read_attached_task(
    adapter: &Adapter,
    account: &Account,
    secret: &str,
    target_row: &Message,
    cancel: &AtomicBool,
    guard: &impl Fn() -> Result<()>,
) -> Result<crate::dot_attached_task::TaskDetails> {
    DotHttp::new(adapter, account, Some(secret))?.inspect_attached_task(
        target_row,
        &crate::dot_attached_task::TaskOrigin::production()?,
        cancel,
        guard,
    )
}

#[cfg(any(test, feature = "desktop-smoke"))]
pub(crate) fn read_attached_task_loopback_fixture(
    adapter: &Adapter,
    account: &Account,
    secret: &str,
    row: &Message,
    cancel: &AtomicBool,
    guard: &impl Fn() -> Result<()>,
    roots: (url::Url, url::Url),
) -> Result<crate::dot_attached_task::TaskDetails> {
    let (room_root, task_root) = roots;
    if room_root.scheme() != "http"
        || room_root.host_str() != Some("127.0.0.1")
        || room_root.port().is_none()
        || room_root.path() != "/backend-api"
        || !room_root.username().is_empty()
        || room_root.password().is_some()
        || room_root.query().is_some()
        || room_root.fragment().is_some()
        || secret != "synthetic-attached-task-token"
    {
        return Err(Error::Invalid("local room task fixture endpoint"));
    }
    DotHttp {
        adapter,
        account,
        secret: Some(secret),
        root: room_root,
    }
    .inspect_attached_task(
        row,
        &crate::dot_attached_task::TaskOrigin::loopback_fixture(task_root)?,
        cancel,
        guard,
    )
}

impl Adapter {
    pub(crate) fn dot_send_image(
        &self,
        a: &Account,
        secret: Option<&str>,
        latest: &Message,
        image: crate::attachment::ApprovedImage<'_>,
        cancel: &AtomicBool,
    ) -> Result<crate::SendOutcome> {
        DotHttp::new(self, a, secret)?.send_image(latest, image, cancel)
    }
    pub(crate) fn dot_send_reply(
        &self,
        claim: &crate::dot_reply_send::ReplyClaim,
        cancel: &AtomicBool,
    ) -> Result<crate::SendOutcome> {
        DotHttp::new(self, claim.account(), Some(claim.secret()))?.send_reply(claim, cancel)
    }
    pub(crate) fn dot_send_text(
        &self,
        a: &Account,
        secret: Option<&str>,
        latest: &Message,
        request: Id,
        cancel: &AtomicBool,
    ) -> Result<crate::SendOutcome> {
        DotHttp::new(self, a, secret)?.send_text(latest, request, cancel)
    }
    /// Explicit single bounded live subscription. The POST opens a stream,
    /// not a message send. Never auto-reconnect or infer turn completion.
    pub fn dot_live(
        &self,
        a: &Account,
        secret: Option<&str>,
        cancel: &AtomicBool,
        observe: impl FnMut(LiveObservation) -> Result<()>,
    ) -> Result<usize> {
        DotHttp::new(self, a, secret)?.live(cancel, observe)
    }
    pub fn dot_download(
        &self,
        a: &Account,
        secret: Option<&str>,
        target: &DownloadTarget,
        cancel: &AtomicBool,
    ) -> Result<Downloaded> {
        DotHttp::new(self, a, secret)?.download(target, cancel)
    }
    /// Explicit verified Preview for existing room-file or canonical Library
    /// file-ID targets only. No alternative route, path, write or fallback.
    pub fn dot_preview(
        &self,
        a: &Account,
        secret: Option<&str>,
        target: &DownloadTarget,
        scope: crate::download_preview::SavedMediaScope,
        cancel: &AtomicBool,
    ) -> Result<Option<crate::download_preview::SavedPreview>> {
        let key = Self::cred(a, secret)?;
        let sha = ring::digest::digest(&ring::digest::SHA256, key.as_bytes());
        if &target.account != a
            || !scope.matches_request(
                a,
                &sha,
                target.message_id.as_deref(),
                target.library_node_id.as_deref(),
                &target.file_id,
            )
        {
            return Err(Error::Conflict);
        }
        let download = self.dot_download(a, secret, target, cancel)?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        download.into_transient_preview(scope)
    }
    /// Explicit account-file alternative, never automatically selected by
    /// the ordinary room-file downloader. Caller must recheck plan.current
    /// and own its exact route/credential lease at confirmation and save.
    pub fn dot_download_account_file(
        &self,
        a: &Account,
        secret: Option<&str>,
        plan: &AccountFileDownloadPlan,
        cancel: &AtomicBool,
    ) -> AccountFileDownloadResult<Downloaded> {
        DotHttp::new(self, a, secret)?.download_account_file(plan, cancel)
    }
    /// Explicit read only; no profile or room request, no automatic persistence.
    /// The credential default workspace is used only when the caller selected it.
    pub fn dot_account_memories(
        &self,
        a: &Account,
        secret: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<AccountMemoryObservation> {
        DotHttp::new(self, a, secret)?.account_memories(cancel)
    }
    /// Explicit, read-only preview. No deletion without a separately approved draft.
    pub fn dot_preview_delete(
        &self,
        a: &Account,
        secret: Option<&str>,
        kind: DeleteKind,
        id: &str,
        cancel: &AtomicBool,
    ) -> Result<DeleteDraft> {
        DotHttp::new(self, a, secret)?.preview_delete(kind, id, cancel)
    }
    /// Single DELETE after exact recheck. No automatic retry, local data removal,
    /// or auto-selection; a failed request may nevertheless have changed remote state.
    pub fn dot_delete_reviewed(
        &self,
        a: &Account,
        secret: Option<&str>,
        draft: DeleteDraft,
        cancel: &AtomicBool,
    ) -> Result<DeleteReceipt> {
        DotHttp::new(self, a, secret)?.delete_reviewed(draft, cancel)
    }
    pub fn dot_profiles(&self, a: &Account, secret: Option<&str>) -> Result<Vec<Profile>> {
        DotHttp::new(self, a, secret)?.profiles()
    }
    /// Explicit read-only roster including non-routable observed identities.
    pub fn dot_profile_roster(&self, a: &Account, secret: Option<&str>) -> Result<ProfileRoster> {
        DotHttp::new(self, a, secret)?.profile_roster()
    }
    /// Explicit account/workspace diagnostic. Read-only, independent of the
    /// existing roster and selected profile; no automatic fallback/selection.
    pub fn dot_primary_observation(
        &self,
        a: &Account,
        secret: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<crate::dot_primary::PrimaryObservation> {
        DotHttp::new(self, a, secret)?.primary_observation(cancel)
    }
    pub fn dot_profile(&self, a: &Account, secret: Option<&str>, id: &str) -> Result<Profile> {
        DotHttp::new(self, a, secret)?.profile(id)
    }
    /// Read-only preview; caller must obtain fresh explicit approval before POST.
    pub fn dot_preview_create_profile(
        &self,
        a: &Account,
        secret: Option<&str>,
        name: &str,
        cancel: &AtomicBool,
    ) -> Result<ProfileCreateDraft> {
        self.dot_preview_create_profile_color(a, secret, name, None, cancel)
    }
    pub fn dot_preview_create_profile_color(
        &self,
        a: &Account,
        secret: Option<&str>,
        name: &str,
        color: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<ProfileCreateDraft> {
        DotHttp::new(self, a, secret)?.preview_create_profile_color(name, color, cancel)
    }
    /// Consume a reviewed preview. Never retry, auto-select or create on refresh.
    pub fn dot_create_profile(
        &self,
        a: &Account,
        secret: Option<&str>,
        draft: ProfileCreateDraft,
        cancel: &AtomicBool,
    ) -> Result<ProfileCreateReceipt> {
        DotHttp::new(self, a, secret)?.create_profile(draft, cancel)
    }
    pub fn dot_runtime_status(
        &self,
        a: &Account,
        secret: Option<&str>,
    ) -> Result<RuntimeObservation> {
        DotHttp::new(self, a, secret)?.runtime_status()
    }
    pub fn dot_change_runtime(
        &self,
        a: &Account,
        secret: Option<&str>,
        change: RuntimeChange,
        cancel: &AtomicBool,
    ) -> Result<RuntimeObservation> {
        DotHttp::new(self, a, secret)?.change_runtime(change, cancel)
    }
    /// Consume a locally reviewed, non-selected and unpinned roster profile
    /// under the exact account/credential scope. Re-read roster and profile
    /// detail before one POST; confirm only through actual readback.
    pub fn dot_change_other_profile_runtime(
        &self,
        state: &Snapshot,
        secret: &str,
        draft: OtherProfileRuntimeDraft,
        cancel: &AtomicBool,
    ) -> Result<Profile> {
        if !draft.current(state, secret) {
            return Err(Error::Conflict);
        }
        let account = state.account(draft.account_id())?;
        DotHttp::new(self, account, Some(secret))?.change_other_profile_runtime(draft, cancel)
    }
    /// Explicit URL-only library node save capability. Fresh authenticated
    /// roster resolution, then one bounded storage GET without bearer.
    pub fn dot_download_library_url_only(
        &self,
        a: &Account,
        secret: Option<&str>,
        target: &LibraryUrlOnlyTarget,
        cancel: &AtomicBool,
    ) -> Result<LibraryUrlOnlyDownloaded> {
        DotHttp::new(self, a, secret)?.download_library_url_only(target, cancel)
    }
    /// Explicit reviewed URL-only Library Preview. No file ID or new
    /// endpoint; the existing fresh node proof resolves the one storage GET.
    pub fn dot_preview_library_url_only(
        &self,
        a: &Account,
        secret: Option<&str>,
        plan: &LibraryUrlOnlyPreviewPlan,
        cancel: &AtomicBool,
    ) -> Result<LibraryUrlOnlyPreview> {
        DotHttp::new(self, a, secret)?.preview_library_url_only(plan, cancel)
    }
    pub fn dot_library(
        &self,
        a: &Account,
        secret: Option<&str>,
        limit: usize,
    ) -> Result<LibraryRoster> {
        DotHttp::new(self, a, secret)?.library(limit)
    }
    pub fn dot_create_page(
        &self,
        a: &Account,
        secret: Option<&str>,
        draft: PageDraft,
        cancel: &AtomicBool,
    ) -> Result<PageReceipt> {
        DotHttp::new(self, a, secret)?.create_page(draft, cancel)
    }
    pub fn dot_threads(&self, a: &Account, secret: Option<&str>) -> Result<ThreadRoster> {
        DotHttp::new(self, a, secret)?.threads()
    }
    /// Explicit candidate profile+DM verification before activation. The
    /// current selected account is unchanged until the typed result is saved.
    pub fn dot_verify_profile_switch(
        &self,
        plan: crate::dot_profile_switch::ProfileSwitchPlan,
        secret: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<crate::dot_profile_switch::VerifiedProfileSwitch> {
        let account = plan.account().clone();
        DotHttp::new(self, &account, secret)?.verify_profile_switch(plan, cancel)
    }
    #[cfg(test)]
    pub(crate) fn dot_verify_profile_switch_fixture(
        &self,
        plan: crate::dot_profile_switch::ProfileSwitchPlan,
        secret: Option<&str>,
        cancel: &AtomicBool,
        root: url::Url,
    ) -> Result<crate::dot_profile_switch::VerifiedProfileSwitch> {
        if root.scheme() != "http" || root.host_str() != Some("127.0.0.1") {
            return Err(Error::Conflict);
        }
        let account = plan.account().clone();
        DotHttp {
            adapter: self,
            account: &account,
            secret,
            root,
        }
        .verify_profile_switch(plan, cancel)
    }
    /// Explicit fresh room/profile proof, without history, write or selection.
    pub fn dot_verify_room(
        &self,
        a: &Account,
        secret: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<crate::dot_room_proof::DotRoomProof> {
        DotHttp::new(self, a, secret)?.verify_room(cancel)
    }
    /// Only local synthetic fixtures may supply a different root for the
    /// exact same room proof implementation used by production.
    #[cfg(test)]
    pub(crate) fn dot_verify_room_fixture(
        &self,
        a: &Account,
        secret: Option<&str>,
        cancel: &AtomicBool,
        root: url::Url,
    ) -> Result<crate::dot_room_proof::DotRoomProof> {
        if root.scheme() != "http" || root.host_str() != Some("127.0.0.1") {
            return Err(Error::Conflict);
        }
        DotHttp {
            adapter: self,
            account: a,
            secret,
            root,
        }
        .verify_room(cancel)
    }
    #[cfg(not(test))]
    pub(crate) fn dot_verify_reply_file_target(
        &self,
        a: &Account,
        secret: Option<&str>,
        proof: &crate::dot_room_proof::DotRoomProof,
        target: &Message,
        cancel: &AtomicBool,
    ) -> Result<Option<String>> {
        DotHttp::new(self, a, secret)?.verify_reply_file_target(proof, target, cancel)
    }
    #[cfg(test)]
    pub(crate) fn dot_verify_reply_file_target_fixture(
        &self,
        a: &Account,
        secret: Option<&str>,
        proof: &crate::dot_room_proof::DotRoomProof,
        target: &Message,
        cancel: &AtomicBool,
        root: url::Url,
    ) -> Result<Option<String>> {
        if root.scheme() != "http" || root.host_str() != Some("127.0.0.1") {
            return Err(Error::Conflict);
        }
        DotHttp {
            adapter: self,
            account: a,
            secret,
            root,
        }
        .verify_reply_file_target(proof, target, cancel)
    }
    /// Fresh profile + DM room verification, then one strict read of that
    /// room. No fallback to legacy heuristic attribution.
    pub fn dot_verified_history_page(
        &self,
        a: &Account,
        secret: Option<&str>,
        after: Option<&str>,
        limit: usize,
        cancel: &AtomicBool,
    ) -> Result<VerifiedHistoryPage> {
        DotHttp::new(self, a, secret)?.verified_history_page(after, limit, cancel)
    }
    pub fn dot_history_page(
        &self,
        a: &Account,
        secret: Option<&str>,
        after: Option<&str>,
        limit: usize,
    ) -> Result<HistoryPage> {
        DotHttp::new(self, a, secret)?.history_page(after, limit)
    }
    /// One explicit older page, using a typed preselected direct anchor.
    /// No continuation, fallback, retry or group read.
    pub fn dot_older_history_page(
        &self,
        scope: crate::dot_history_older::OlderHistoryScope,
        credential: &crate::dot_history_cursor::HistoryCredential,
        cancel: &AtomicBool,
    ) -> Result<crate::dot_history_older::OlderHistoryPage> {
        let a = scope.account().clone();
        let (secret, generation) = credential.for_account(&a)?;
        if credential.lifecycle_revision() != scope.lifecycle_revision() {
            return Err(Error::Conflict);
        }
        DotHttp::new(self, &a, Some(secret))?.older_history_page(scope, generation, cancel)
    }
    /// One bounded read chain with exact credential-generation pin. No
    /// guessed cursor, retries, write requests, or automatic resume token.
    pub fn dot_history_catch_up(
        &self,
        a: &Account,
        credential: &crate::dot_history_cursor::HistoryCredential,
        after: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<crate::dot_history_cursor::HistoryCatchUp> {
        let (secret, generation) = credential.for_account(a)?;
        Ok(DotHttp::new(self, a, Some(secret))?
            .history_catch_up(after, generation, cancel)?
            .with_lifecycle_revision(credential.lifecycle_revision()))
    }
}
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Merge {
    pub added: usize,
    pub updated: usize,
}
impl Snapshot {
    pub fn choose_dot(&mut self, id: Id, p: &Profile) -> Result<()> {
        let a = self
            .active_account(id, crate::active_route::RouteUse::Direct)?
            .account();
        p.validate()?;
        if a.provider != Provider::Dot {
            return Err(Error::Unsupported);
        }
        if self
            .messages(id)
            .iter()
            .any(|m| matches!(m.delivery, Delivery::Pending | Delivery::Sending))
            || self
                .schedules
                .iter()
                .any(|s| s.target.id == id && s.pending())
        {
            return Err(Error::Conflict);
        }
        if a.remote_room.as_deref() == Some(p.room.as_str())
            && a.remote_profile.as_ref().is_some_and(|old| old != &p.id)
        {
            return Err(Error::Conflict);
        }
        let old = a.remote_room.clone();
        let mut candidate = a.clone();
        candidate.remote_profile = Some(p.id.clone());
        candidate.remote_room = Some(p.room.clone());
        self.require_no_archived_alias(&candidate)?;
        let mut next = self.clone();
        next.switch_remote(id, old.as_deref(), &p.room)?;
        let a = next.account_mut(id)?;
        a.remote_profile = Some(p.id.clone());
        a.remote_room = Some(p.room.clone());
        next.active_account(id, crate::active_route::RouteUse::Direct)?;
        next.reconcile_unsent_routes();
        next.validate()?;
        *self = next;
        Ok(())
    }
    pub fn merge_celsius_observation(
        &mut self,
        id: Id,
        event: crate::dot_celsius::CelsiusObservation,
    ) -> Result<Merge> {
        // A group-owned account may still merge its canonical observation.
        // Historical lookup alone cannot authorize an archived account.
        let a = self
            .active_account(id, crate::active_route::RouteUse::Management)?
            .account();
        let (profile, room) = target(a)?;
        if event.account != id || event.profile != profile || event.room != room {
            return Err(Error::Conflict);
        }
        match event.event {
            crate::dot_celsius::CelsiusEvent::Message { message, .. } => {
                if message.role != Role::Assistant || message.remote_id.is_none() {
                    return Err(Error::Protocol);
                }
                let page = HistoryPage {
                    account: id,
                    profile: profile.into(),
                    room: room.into(),
                    after: None,
                    messages: vec![*message],
                    tombstones: vec![],
                    reply_history: Default::default(),
                    cursors: Default::default(),
                    has_more: false,
                    skipped: 0,
                };
                self.merge_dot_page(id, page)
            }
            crate::dot_celsius::CelsiusEvent::Tombstone { tombstone } => {
                let page = HistoryPage {
                    account: id,
                    profile: profile.into(),
                    room: room.into(),
                    after: None,
                    messages: vec![],
                    tombstones: vec![*tombstone],
                    reply_history: Default::default(),
                    cursors: Default::default(),
                    has_more: false,
                    skipped: 0,
                };
                self.merge_dot_page(id, page)
            }
            crate::dot_celsius::CelsiusEvent::Activity { .. }
            | crate::dot_celsius::CelsiusEvent::RefreshHint => Ok(Merge::default()),
        }
    }
    /// Merge by remote ID, not by text/time. Existing local delivery and image
    /// receipts survive; updates never change a known role. All-or-nothing.
    pub fn merge_dot_page(&mut self, id: Id, page: HistoryPage) -> Result<Merge> {
        // Legacy, sparse live and group paths never reconcile local delivery.
        self.merge_dot_page_inner(id, page, None)
    }
    pub(crate) fn merge_dot_page_with_reply_history(
        &mut self,
        id: Id,
        page: HistoryPage,
        counts: &BTreeMap<Id, usize>,
    ) -> Result<Merge> {
        self.active_account(id, crate::active_route::RouteUse::Direct)?;
        self.merge_dot_page_inner(id, page, Some(counts))
    }
    fn merge_dot_page_inner(
        &mut self,
        id: Id,
        page: HistoryPage,
        reply_counts: Option<&BTreeMap<Id, usize>>,
    ) -> Result<Merge> {
        // Valid direct and group canonical history use this same merge.
        // The caller's specific route proof remains separate; never let
        // already-fetched rows or tombstones mutate an archived account.
        let a = self
            .active_account(id, crate::active_route::RouteUse::Management)?
            .account();
        let (profile, room) = target(a)?;
        if id != page.account || profile != page.profile || room != page.room {
            return Err(Error::Conflict);
        }
        let mut next = self.clone();
        let mut known = BTreeMap::new();
        for (i, m) in next.messages(id).iter().enumerate() {
            if let Some(remote) = &m.remote_id
                && known.insert(remote.clone(), i).is_some()
            {
                return Err(Error::Conflict);
            }
        }
        if let Some(after) = &page.after
            && !known.contains_key(after)
        {
            return Err(Error::Conflict);
        }
        let mut count = Merge::default();
        for tombstone in page.tombstones {
            // A durable marker is a local observation update even when the
            // remote row was never cached. No text or attachments are imported.
            if next.dot_tombstones.insert(a, tombstone)? {
                count.updated += 1;
            }
        }
        for mut row in page.messages {
            // Consume the transient wire marker before any canonical
            // history row is persisted or projected.
            let attachment_caption_omitted =
                row.dot_observation.as_mut().is_some_and(|observation| {
                    std::mem::take(&mut observation.attachment_caption_omitted)
                });
            let option_picker_only = row
                .dot_observation
                .as_mut()
                .is_some_and(|observation| std::mem::take(&mut observation.option_picker_only));
            let remote = row.remote_id.as_ref().ok_or(Error::Protocol)?;
            if next.dot_message_deleted_at(id, remote).is_some() {
                continue;
            }
            if let Some(counts) = reply_counts
                && let Some(evidence) = page
                    .reply_history
                    .evidence
                    .iter()
                    .find(|e| e.remote == *remote && counts.get(&e.request) == Some(&1))
            {
                if known.contains_key(remote) {
                    // Existing canonical record has no known import origin.
                    // Observe match separately; still merge ordinary metadata.
                    if evidence.observe_existing(&mut next, a, &row) {
                        count.updated += 1;
                    }
                } else if evidence.reconcile(&mut next, a, &row) {
                    count.updated += 1;
                    continue;
                }
            }
            if let Some(&i) = known.get(remote) {
                let prev = &mut next
                    .conversations
                    .get_mut(&id)
                    .ok_or(Error::Conflict)?
                    .messages[i];
                if prev.role != row.role {
                    return Err(Error::Conflict);
                }
                let previous_creation = crate::dot_observation::verified_created_at_ns(prev, room);
                let incoming_creation = crate::dot_observation::verified_created_at_ns(&row, room);
                if crate::dot_observation::has_verified_created_at(prev)
                    && previous_creation.is_none()
                    || crate::dot_observation::has_verified_created_at(&row)
                        && incoming_creation.is_none()
                    || matches!((previous_creation,incoming_creation),(Some(old),Some(new)) if old!=new)
                {
                    // Provider creation date is distinct from edit time.
                    // Contradictory verified dates cannot establish chronology.
                    return Err(Error::Conflict);
                }
                // A metadata-only picker can update an already verified
                // exact source row, never establish missing historical
                // chronology, body, or a new reply from its placeholder.
                if option_picker_only
                    && (previous_creation.is_none() || incoming_creation != previous_creation)
                {
                    continue;
                }
                // Explicit native edit revision is independent of arrival
                // order. Ignore the entire strictly older row, including
                // attachment, reply, card and caption changes. Tombstones
                // were processed independently above and remain monotonic.
                if crate::dot_observation::older_revision(
                    crate::dot_observation::message_revision(&row),
                    crate::dot_observation::message_revision(prev),
                ) {
                    continue;
                }
                let mut changed = false;
                if !row.dot_attachments.is_empty() {
                    let attachments =
                        retain_attachment_details(&row.dot_attachments, &prev.dot_attachments);
                    if prev.dot_attachments != attachments {
                        prev.dot_attachments = attachments;
                        changed = true;
                    }
                }
                if let Some(observed) = &row.dot_observation
                    && prev.delivery == Delivery::Accepted
                {
                    let merged = prev
                        .dot_observation
                        .as_ref()
                        .map_or_else(|| observed.clone(), |prior| prior.merged_with(observed));
                    if prev.dot_observation.as_ref() != Some(&merged) {
                        prev.dot_observation = Some(merged);
                        changed = true;
                    }
                }

                let reply_only = row.text == "[Reply relation observed]"
                    && row.dot_attachments.is_empty()
                    && row
                        .dot_observation
                        .as_ref()
                        .is_some_and(|o| o.reply.is_some());
                let card_placeholder = row
                    .dot_observation
                    .as_ref()
                    .is_some_and(|m| m.elicitation.is_some())
                    && matches!(
                        row.text.as_str(),
                        "[Interactive request]" | "[Interactive request no longer observed]"
                    );
                if prev.text != row.text
                    && prev.member.is_none()
                    && prev.role == Role::Assistant
                    && !reply_only
                    && !attachment_caption_omitted
                    && !option_picker_only
                    && (!card_placeholder
                        || matches!(
                            prev.text.as_str(),
                            "[Interactive request]" | "[Interactive request no longer observed]"
                        ))
                {
                    prev.text = row.text;
                    changed = true;
                }
                // A legacy or sparse observation cannot overwrite a proven
                // native date. A first verified date corrects a local ACK
                // fallback even when the display value already matched.
                if row.created_at_ms != 0
                    && row.created_at_ms != prev.created_at_ms
                    && (previous_creation.is_none() || incoming_creation.is_some())
                {
                    prev.created_at_ms = row.created_at_ms;
                    changed = true;
                }
                if changed {
                    count.updated += 1;
                }
            } else {
                if row.text == "[Reply relation observed]"
                    && row.dot_attachments.is_empty()
                    && row
                        .dot_observation
                        .as_ref()
                        .is_some_and(|o| o.reply.is_some())
                {
                    continue;
                }
                if row.text == "[Interactive request no longer observed]"
                    && row.dot_attachments.is_empty()
                    && row.dot_observation.as_ref().is_some_and(|o| {
                        matches!(
                            o.elicitation,
                            Some(crate::dot_elicitation::PassiveElicitation::Cleared)
                        )
                    })
                {
                    continue;
                }
                // No synthetic picker-only carrier is a transcript row or
                // a candidate for any direct/group reply evidence.
                if option_picker_only {
                    continue;
                }
                next.append(id, row)?;
                count.added += 1;
            }
        }
        if let Some(c) = next.conversations.get_mut(&id) {
            // Valid timestamps allow placement of fetched older messages. Unknown
            // times retain relative order after dated rows, not fabricated times.
            c.messages.sort_by_key(|m| {
                if m.created_at_ms == 0 {
                    u64::MAX
                } else {
                    m.created_at_ms
                }
            });
        }
        // Retire pending group-observation metadata for deleted remote IDs,
        // even when a caller performs an isolated history merge.
        next.reconcile_group_observations()?;
        next.validate()?;
        *self = next;
        Ok(count)
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn archived_account_rejects_fetched_updates_and_tombstones_without_mutation() {
        use crate::{
            Credentials, RoomMode, Store,
            account_facts::AccountFactScope,
            account_lifecycle::{LifecycleReview, LifecycleState},
            account_notes::AccountNoteScope,
            dot_celsius::{CelsiusEvent, CelsiusObservation},
            dot_memory_snapshot::FastMemoryPlan,
        };
        use std::collections::BTreeSet;
        let (mut state, id) = fixture();
        let a = state.account(id).unwrap().clone();
        let mut keys = Credentials::default();
        keys.set(id, "synthetic-token".into()).unwrap();
        let page = |text: &str| {
            parse_page(&a,None,32,&json!({"items":[{
            "id":"known", "role":"assistant", "content":{"text":text,"attachments":[{"file_id":"file-known"}]}
        }]})).unwrap()
        };
        state.merge_dot_page(id, page("Before archive")).unwrap();
        let update = page("Fetched before archive");
        let deleted = parse_page(
            &a,
            None,
            32,
            &json!({"items":[{
                "id":"known","room_id":a.remote_room,"deleted_at":"2026-01-01T00:00:05Z"
            }]}),
        )
        .unwrap();
        assert_eq!(deleted.tombstones().len(), 1);
        let event = || CelsiusObservation {
            account: id,
            profile: a.remote_profile.clone().unwrap(),
            room: a.remote_room.clone().unwrap(),
            event: CelsiusEvent::Message {
                message: Box::new(update.messages()[0].clone()),
                update: true,
            },
        };
        let credential = crate::dot_history_cursor::HistoryCredential::capture(
            &state,
            &keys,
            id,
            crate::active_route::RouteUse::Direct,
        )
        .unwrap();
        // Build the same passive read-chain result using the pure fixture
        // seam; the actual adapter binds this captured lifecycle revision.
        let mut scan = crate::dot_history_cursor::ForwardScan::new(
            &a,
            credential.for_account(&a).unwrap().1,
            None,
        )
        .unwrap();
        assert!(scan.accept(update.clone()).unwrap().is_none());
        let scan = scan
            .finish()
            .unwrap()
            .with_lifecycle_revision(credential.lifecycle_revision());
        let memory = FastMemoryPlan::new(&state, id).unwrap();
        let note = AccountNoteScope::capture(&state, id).unwrap();
        let facts = AccountFactScope::capture(&state, id).unwrap();
        let switch = crate::dot_profile_switch::ProfileSwitchPlan::new(
            &state,
            id,
            "prospective",
            Some("prospective-room"),
            &BTreeSet::new(),
        )
        .unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::new(tmp.path().join("state.json")).lock().unwrap();
        let commit = |s: &mut Snapshot, desired| {
            let r = LifecycleReview::prepare(s, &keys, id, desired, &BTreeSet::new()).unwrap();
            let review_id = r.id();
            store
                .confirm_account_lifecycle(s, &keys, r, review_id, &BTreeSet::new())
                .unwrap();
        };
        commit(&mut state, LifecycleState::Archived);
        let before = serde_json::to_vec(&state).unwrap();
        assert!(
            crate::dot_history_cursor::HistoryCredential::capture(
                &state,
                &keys,
                id,
                crate::active_route::RouteUse::Direct,
            )
            .is_err()
        );
        assert!(state.merge_dot_page(id, update.clone()).is_err());
        assert!(state.merge_dot_page(id, deleted).is_err());
        assert!(state.merge_celsius_observation(id, event()).is_err());
        assert!(
            state
                .dot_download_target(id, "known", "file-known")
                .is_err()
        );
        assert!(
            state
                .choose_dot(id, &profile("other", "other-room"))
                .is_err()
        );
        assert!(!memory.matches(&state, id));
        assert!(!note.matches(&state));
        assert!(!facts.matches(&state));
        assert!(!switch.matches_current(&state, &BTreeSet::new()));
        assert_eq!(serde_json::to_vec(&state).unwrap(), before);
        assert!(state.dot_message_deleted_at(id, "known").is_none());
        assert_eq!(state.messages(id)[0].text, "Before archive");

        commit(&mut state, LifecycleState::Active);
        let restored = serde_json::to_vec(&state).unwrap();
        assert!(scan.merge_direct(&mut state, &keys).is_err());
        assert_eq!(serde_json::to_vec(&state).unwrap(), restored);
        assert!(!memory.matches(&state, id));
        assert!(!note.matches(&state));
        assert!(!facts.matches(&state));
        assert!(!switch.matches_current(&state, &BTreeSet::new()));
        assert!(state.dot_download_target(id, "known", "file-known").is_ok());
        state
            .create_owned_room("Current group", vec![id], RoomMode::Manual)
            .unwrap();
        assert!(state.merge_dot_page(id, update).is_ok());
        assert_eq!(state.messages(id)[0].text, "Fetched before archive");
    }

    #[test]
    fn exact_saved_wav_candidate_no_path_reread_or_generic_mime() {
        // One silent mono PCM16 frame at 8kHz; no audio is played/generated.
        let bytes = [
            b'R', b'I', b'F', b'F', 38, 0, 0, 0, b'W', b'A', b'V', b'E', b'f', b'm', b't', b' ',
            16, 0, 0, 0, 1, 0, 1, 0, 64, 31, 0, 0, 128, 62, 0, 0, 2, 0, 16, 0, b'd', b'a', b't',
            b'a', 2, 0, 0, 0, 0, 0,
        ]
        .to_vec();
        let mut item = Downloaded {
            source: None,
            receipt: DownloadReceipt {
                message_id: Some("fixture-message".into()),
                library_node_id: None,
                file_id: "fixture-audio".into(),
                bytes: bytes.len(),
                sha256: ring::digest::digest(&ring::digest::SHA256, &bytes)
                    .as_ref()
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect(),
                mime_type: Some("audio/wav".into()),
                transport_mime_type: Some("audio/wav".into()),
                room_declared_mime_type: None,
            },
            bytes,
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("saved.wav");
        let output = crate::export::PinnedOutput::prepare(&path).unwrap();
        let audio = item
            .save_pinned_with_audio_candidate(&output)
            .unwrap()
            .unwrap();
        assert_eq!(audio.path(), path);
        assert_eq!(audio.sha256(), item.receipt.sha256);
        assert_eq!(audio.source_bytes(), 46);
        assert_eq!(audio.mime_type(), "audio/wav");
        assert_eq!(
            (
                audio.rate(),
                audio.channels(),
                audio.frames(),
                audio.duration_ms()
            ),
            (8000, 1, 1, 1)
        );
        assert_eq!(audio.pcm_le(), &[0, 0]);
        assert_eq!(
            audio.pcm_sha256(),
            "96a296d224f285c67bee93c30f8a309157f0daa35dc5b87e410b78630a09cfc7"
        );
        std::fs::write(&path, b"replacement").unwrap();
        assert_eq!(audio.pcm_le(), &[0, 0]);
        assert!(item.save_pinned_with_audio_candidate(&output).is_err());
        for (i, (effective, transport)) in [
            ("audio/wav", "application/octet-stream"),
            ("text/plain", "audio/wav"),
            ("audio/mpeg", "audio/mpeg"),
        ]
        .into_iter()
        .enumerate()
        {
            item.receipt.mime_type = Some(effective.into());
            item.receipt.transport_mime_type = Some(transport.into());
            let path = dir.path().join(format!("mismatch-{i}"));
            let output = crate::export::PinnedOutput::prepare(&path).unwrap();
            assert!(
                item.save_pinned_with_audio_candidate(&output)
                    .unwrap()
                    .is_none()
            );
            assert_eq!(std::fs::read(path).unwrap(), item.bytes);
        }
        item.receipt.mime_type = Some("audio/wav".into());
        item.receipt.transport_mime_type = Some("audio/wav".into());
        item.receipt.sha256 = "0".repeat(64);
        let path = dir.path().join("digest-mismatch");
        let output = crate::export::PinnedOutput::prepare(&path).unwrap();
        assert!(
            item.save_pinned_with_audio_candidate(&output)
                .unwrap()
                .is_none()
        );
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn scoped_saved_wav_source_rechecks_exact_receipt_owner_generation_and_pane() {
        use crate::download_preview::SavedMediaPane;
        let (mut state, id) = fixture();
        let account = state.account(id).unwrap().clone();
        let mut credentials = crate::Credentials::default();
        credentials.set(id, "fixture-audio-token".into()).unwrap();
        let page = parse_page(&account,None,32,&json!({"items":[{"id":"audio-message","role":"assistant","content":{"attachments":[{"file_id":"audio-file"}]}}]})).unwrap();
        state.merge_dot_page(id, page).unwrap();
        let target = state
            .dot_download_target(id, "audio-message", "audio-file")
            .unwrap();
        let scope = || target.capture_media_scope(&state, &credentials).unwrap();
        let bytes = [
            b'R', b'I', b'F', b'F', 38, 0, 0, 0, b'W', b'A', b'V', b'E', b'f', b'm', b't', b' ',
            16, 0, 0, 0, 1, 0, 1, 0, 64, 31, 0, 0, 128, 62, 0, 0, 2, 0, 16, 0, b'd', b'a', b't',
            b'a', 2, 0, 0, 0, 0, 0,
        ]
        .to_vec();
        let make = |file: &str, secret: &str, mime: &str| Downloaded {
            source: Some((
                account.clone(),
                ring::digest::digest(&ring::digest::SHA256, secret.as_bytes()),
            )),
            receipt: DownloadReceipt {
                message_id: Some("audio-message".into()),
                library_node_id: None,
                file_id: file.into(),
                bytes: bytes.len(),
                sha256: ring::digest::digest(&ring::digest::SHA256, &bytes)
                    .as_ref()
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect(),
                mime_type: Some("audio/wav".into()),
                transport_mime_type: Some(mime.into()),
                room_declared_mime_type: None,
            },
            bytes: bytes.clone(),
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("exact.wav");
        let output = crate::export::PinnedOutput::prepare(&path).unwrap();
        for wrong in [
            make("different", "fixture-audio-token", "audio/wav"),
            make("audio-file", "wrong-token", "audio/wav"),
        ] {
            assert!(
                wrong
                    .save_pinned_with_scoped_audio_candidate(&output, scope())
                    .is_err()
            );
            assert!(!path.exists());
        }
        let item = make("audio-file", "fixture-audio-token", "audio/wav");
        let audio = item
            .save_pinned_with_scoped_audio_candidate(&output, scope())
            .unwrap()
            .unwrap();
        assert!(
            item.save_pinned_with_scoped_audio_candidate(&output, scope())
                .is_err()
        );
        assert_eq!(audio.candidate().sha256(), item.receipt().sha256);
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        std::fs::write(&path, b"replaced path").unwrap();
        let candidate = audio
            .review_candidate(&state, &credentials, SavedMediaPane::Media)
            .unwrap();
        assert_eq!(candidate.pcm_le(), &[0, 0]);
        assert_eq!(candidate.frames(), 1);
        assert!(
            audio
                .review_candidate(&state, &credentials, SavedMediaPane::Library)
                .is_err()
        );
        let generic_path = dir.path().join("generic.wav");
        let generic_output = crate::export::PinnedOutput::prepare(&generic_path).unwrap();
        assert!(
            make(
                "audio-file",
                "fixture-audio-token",
                "application/octet-stream"
            )
            .save_pinned_with_scoped_audio_candidate(&generic_output, scope())
            .unwrap()
            .is_none()
        );
        assert_eq!(std::fs::read(generic_path).unwrap(), bytes);
        // Library candidates bind the exact observed node/file and same
        // account/workspace/gen, but never require an unrelated room row.
        let library = parse_library(&account,25,&json!({"nodes":[{"node_id":"lib-audio","file_id":"file-audio","title":"Fixture WAV","node_type":"file"}],"has_more":false})).unwrap();
        let library_target = library
            .download_target(&account, "lib-audio", "file-audio")
            .unwrap();
        let library_scope = || {
            library_target
                .capture_media_scope(&state, &credentials)
                .unwrap()
        };
        let library_path = dir.path().join("library.wav");
        let library_output = crate::export::PinnedOutput::prepare(&library_path).unwrap();
        let mut library_item = make("file-audio", "fixture-audio-token", "audio/wav");
        library_item.receipt.message_id = None;
        library_item.receipt.library_node_id = Some("other-node".into());
        assert!(
            library_item
                .save_pinned_with_scoped_audio_candidate(&library_output, library_scope())
                .is_err()
        );
        assert!(!library_path.exists());
        library_item.receipt.library_node_id = Some("lib-audio".into());
        let library_audio = library_item
            .save_pinned_with_scoped_audio_candidate(&library_output, library_scope())
            .unwrap()
            .unwrap();
        assert!(library_audio.matches_current(&state, &credentials, SavedMediaPane::Library));
        assert!(!library_audio.matches_current(&state, &credentials, SavedMediaPane::Media));
        let mut grouped = state.clone();
        grouped
            .create_owned_room("fixture group", vec![id], crate::RoomMode::Manual)
            .unwrap();
        assert!(!audio.matches_current(&grouped, &credentials, SavedMediaPane::Media));
        let mut deleted = state.clone();
        let tombstone = parse_page(
            &account,
            None,
            32,
            &json!({"items":[{"id":"audio-message","deleted_at":"2026-01-01T00:00:05Z"}]}),
        )
        .unwrap();
        deleted.merge_dot_page(id, tombstone).unwrap();
        assert!(!audio.matches_current(&deleted, &credentials, SavedMediaPane::Media));
        credentials.set(id, "changed-token".into()).unwrap();
        assert!(!audio.matches_current(&state, &credentials, SavedMediaPane::Media));
        assert!(!library_audio.matches_current(&state, &credentials, SavedMediaPane::Library));
    }
    use super::*;
    use serde_json::json;
    fn profile(id: &str, room: &str) -> Profile {
        parse_profile(
            &json!({"id":id,"messaging_room_id":room,"display_name":"Dot","is_paused":false}),
        )
        .unwrap()
    }
    fn fixture() -> (Snapshot, Id) {
        let mut s = Snapshot::default();
        let a = Account::new("dot", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        let id = a.id;
        s.add_account(a).unwrap();
        s.choose_dot(id, &profile("dot-a", "room-a")).unwrap();
        (s, id)
    }
    #[test]
    fn selecting_grouped_remote_alias_is_atomic_refusal() {
        let (mut s, owned) = fixture();
        s.create_owned_room("group", vec![owned], crate::RoomMode::Manual)
            .unwrap();
        let other = Account::new("second", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        let id = other.id;
        s.add_account(other).unwrap();
        let before = serde_json::to_vec(&s).unwrap();
        for p in [
            profile("dot-a", "room-other"),
            profile("dot-other", "room-a"),
        ] {
            assert!(matches!(s.choose_dot(id, &p), Err(Error::Conflict)));
            assert_eq!(serde_json::to_vec(&s).unwrap(), before);
        }
    }
    #[test]
    fn account_memory_bounds_and_schema() {
        let a = Account::new("fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        for value in [
            json!({}),
            json!({"memories":null}),
            json!({"memories":[{}]}),
            json!({"memories":[{"content":" " }]}),
            json!({"memories":[{"content":"bad\u{001b}"}]}),
        ] {
            assert!(parse_account_memories(&a, &value).is_err());
        }
        let item = json!({"content":"x".repeat(MAX_MEMORY_TEXT)});
        assert!(matches!(
            parse_account_memories(&a, &json!({"memories":vec![item;17]})),
            Err(Error::Limit)
        ));
        assert!(matches!(
            parse_account_memories(
                &a,
                &json!({"memories":vec![json!({"content":"x"});MAX_MEMORY_ROWS+1]})
            ),
            Err(Error::Limit)
        ));
        assert!(matches!(
            parse_account_memories(
                &a,
                &json!({"memories":[{"content":"x".repeat(MAX_MEMORY_TEXT+1)}]})
            ),
            Err(Error::Limit)
        ));
        assert_eq!(
            parse_account_memories(&a, &json!({"memories":[]}))
                .unwrap()
                .contents()
                .len(),
            0
        );
    }
    #[test]
    fn account_memory_explicit_get_only() {
        use std::{
            io::{BufRead, BufReader, Write},
            net::TcpListener,
            thread,
            time::Duration,
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let root = url::Url::parse(&format!(
            "http://{}/backend-api",
            listener.local_addr().unwrap()
        ))
        .unwrap();
        let worker = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut reader = BufReader::new(&mut socket);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert_eq!(line, "GET /backend-api/memories HTTP/1.1\r\n");
            let mut auth = false;
            let mut workspace = false;
            loop {
                line.clear();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" {
                    break;
                }
                assert!(!line.is_empty());
                auth |= line.eq_ignore_ascii_case("Authorization: Bearer memory-fixture\r\n");
                workspace |= line.eq_ignore_ascii_case("chatgpt-account-id: team-fixture\r\n");
            }
            assert!(auth && workspace);
            let body=json!({"memories":[{"content":"  synthetic preference  ","download_url":"https://invalid.invalid/private"},{"content":"another\nline"}]}).to_string();
            write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
            listener.set_nonblocking(true).unwrap();
            thread::sleep(Duration::from_millis(100));
            assert!(listener.accept().is_err());
        });
        let mut a =
            Account::new("fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.set_dot_account_id("team-fixture").unwrap();
        let adapter = Adapter::for_account(&a).unwrap();
        let http = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some("memory-fixture"),
            root,
        };
        assert!(matches!(
            http.account_memories(&AtomicBool::new(true)),
            Err(Error::Cancelled)
        ));
        let observed = http.account_memories(&AtomicBool::new(false)).unwrap();
        assert_eq!(observed.account_id(), a.id);
        assert_eq!(observed.workspace_id(), Some("team-fixture"));
        assert_eq!(
            observed.contents().collect::<Vec<_>>(),
            vec!["synthetic preference", "another\nline"]
        );
        worker.join().unwrap();
    }
    #[test]
    fn reviewed_delete_loopback_exact_paths_and_stale_fence() {
        use std::{
            io::{BufRead, BufReader, Write},
            net::TcpListener,
            thread,
            time::{Duration, Instant},
        };
        for (kind, stale, credential_changed, ambiguous) in [
            (DeleteKind::Profile, false, false, false),
            (DeleteKind::Profile, true, false, false),
            (DeleteKind::Page, false, false, false),
            (DeleteKind::Page, true, false, false),
            (DeleteKind::Page, false, true, false),
            (DeleteKind::Page, false, false, true),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let root = url::Url::parse(&format!(
                "http://{}/backend-api",
                listener.local_addr().unwrap()
            ))
            .unwrap();
            let worker = thread::spawn(move || {
                let n = if kind == DeleteKind::Profile { 2 } else { 1 };
                let requests = if credential_changed {
                    n
                } else if stale {
                    n * 2
                } else {
                    n * 2 + 1
                };
                for step in 0..requests {
                    let start = Instant::now();
                    let mut socket = loop {
                        match listener.accept() {
                            Ok((s, _)) => break s,
                            Err(e)
                                if e.kind() == std::io::ErrorKind::WouldBlock
                                    && start.elapsed() < Duration::from_secs(3) =>
                            {
                                thread::sleep(Duration::from_millis(10))
                            }
                            Err(e) => panic!("unexpected fixture request: {e}"),
                        }
                    };
                    socket
                        .set_read_timeout(Some(Duration::from_secs(3)))
                        .unwrap();
                    let mut reader = BufReader::new(&mut socket);
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    let path = line.trim().to_owned();
                    let mut auth = false;
                    let mut scope = false;
                    loop {
                        line.clear();
                        reader.read_line(&mut line).unwrap();
                        if line == "\r\n" {
                            break;
                        }
                        assert!(!line.is_empty());
                        auth |=
                            line.eq_ignore_ascii_case("Authorization: Bearer delete-fixture\r\n");
                        scope |= line.eq_ignore_ascii_case("chatgpt-account-id: team-fixture\r\n");
                        assert!(
                            !line.to_ascii_lowercase().starts_with("content-length:")
                                || line.trim().ends_with(": 0")
                        );
                    }
                    assert!(auth && scope);
                    let changed = stale && step >= n;
                    let name = if changed { "Changed" } else { "Target" };
                    let profile = json!({"id":"target","display_name":name,"messaging_room_id":"target-room","is_primary":false});
                    let (status, body) = if step == n * 2 {
                        assert_eq!(
                            path,
                            if kind == DeleteKind::Profile {
                                "DELETE /backend-api/tbo/target HTTP/1.1"
                            } else {
                                "DELETE /backend-api/pages/target HTTP/1.1"
                            }
                        );
                        (
                            if ambiguous {
                                "503 Service Unavailable"
                            } else {
                                "202 Accepted"
                            },
                            String::new(),
                        )
                    } else if kind == DeleteKind::Profile && step % 2 == 0 {
                        assert_eq!(path, "GET /backend-api/tbo?limit=25 HTTP/1.1");
                        ("200 OK",json!({"items":[profile,json!({"id":"primary","display_name":"Primary","messaging_room_id":"primary-room","is_primary":true})],"has_more":false}).to_string())
                    } else if kind == DeleteKind::Profile {
                        assert_eq!(path, "GET /backend-api/tbo/target HTTP/1.1");
                        ("200 OK", profile.to_string())
                    } else {
                        assert_eq!(
                            path,
                            "GET /backend-api/files/library/nodes?limit=25&include_pages=true HTTP/1.1"
                        );
                        ("200 OK",json!({"items":[{"page_id":"target","title":name,"layout":"document"}]}).to_string())
                    };
                    write!(socket,"HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
                }
                thread::sleep(Duration::from_millis(100));
                assert!(listener.accept().is_err());
            });
            let mut a =
                Account::new("fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.set_dot_account_id("team-fixture").unwrap();
            let adapter = Adapter::for_account(&a).unwrap();
            let http = DotHttp {
                adapter: &adapter,
                account: &a,
                secret: Some("delete-fixture"),
                root: root.clone(),
            };
            let cancel = AtomicBool::new(false);
            let draft = http.preview_delete(kind, "target", &cancel).unwrap();
            assert_eq!(draft.title(), "Target");
            let changed_http = DotHttp {
                adapter: &adapter,
                account: &a,
                secret: Some("other"),
                root,
            };
            let result = if credential_changed {
                changed_http.delete_reviewed(draft, &cancel)
            } else {
                http.delete_reviewed(draft, &cancel)
            };
            if stale || credential_changed {
                assert!(matches!(result, Err(Error::Conflict)));
            } else if ambiguous {
                assert!(matches!(result, Err(Error::Http(503))));
            } else {
                let receipt = result.unwrap();
                assert_eq!(receipt.http_status, 202);
                assert!(!receipt.deletion_proven);
                assert_eq!(receipt.id, "target");
            }
            worker.join().unwrap();
        }
    }
    #[test]
    fn reviewed_delete_rejects_primary_selected_last_and_file_targets() {
        let mut a =
            Account::new("fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        let p = json!({"id":"target","display_name":"Target","messaging_room_id":"target-room","is_primary":false});
        let primary = json!({"id":"primary","display_name":"Primary","messaging_room_id":"primary-room","is_primary":true});
        assert!(deletion_profile(&a, "target", &json!({"items":[p.clone()]})).is_err());
        let roster = json!({"items":[p,primary]});
        assert!(deletion_profile(&a, "primary", &roster).is_err());
        assert!(deletion_profile(&a, "target", &roster).is_ok());
        a.remote_profile = Some("target".into());
        assert!(deletion_profile(&a, "target", &roster).is_err());
        for row in [
            json!({"id":"target","title":"x"}),
            json!({"id":"target","title":"x","type":"file"}),
            json!({"id":"target","page_id":"different","title":"x","type":"page"}),
            json!({"page_id":"target","title":"x","file_id":"file_fixture"}),
            json!({"page_id":"target","title":"x","type":"file"}),
        ] {
            assert!(deletion_page(&a, "target", &json!({"items":[row]})).is_err());
        }
    }
    #[test]
    fn profile_creation_fresh_review_and_exact_post() {
        use std::{
            io::{BufRead, BufReader, Read, Write},
            net::TcpListener,
            thread,
            time::{Duration, Instant},
        };
        let scenarios = [
            ("first", false, false, false, false),
            ("additional", true, false, false, false),
            ("stale", false, true, false, false),
            ("credential", false, false, true, false),
            ("ambiguous", true, false, false, true),
            ("additional-colored", true, false, false, false),
        ];
        for (label, existing, stale, changed_credential, ambiguous) in scenarios {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let root = url::Url::parse(&format!(
                "http://{}/backend-api",
                listener.local_addr().unwrap()
            ))
            .unwrap();
            let worker = thread::spawn(move || {
                let expected = if changed_credential {
                    1
                } else if stale {
                    2
                } else {
                    3
                };
                for step in 0..expected {
                    let start = Instant::now();
                    let mut socket = loop {
                        match listener.accept() {
                            Ok((s, _)) => break s,
                            Err(e)
                                if e.kind() == std::io::ErrorKind::WouldBlock
                                    && start.elapsed() < Duration::from_secs(3) =>
                            {
                                thread::sleep(Duration::from_millis(10))
                            }
                            Err(e) => panic!("fixture {label} step {step}: {e}"),
                        }
                    };
                    socket
                        .set_read_timeout(Some(Duration::from_secs(3)))
                        .unwrap();
                    let mut reader = BufReader::new(&mut socket);
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    let request = line.trim().to_owned();
                    let mut authorization = false;
                    let mut workspace = false;
                    let mut length = 0;
                    loop {
                        line.clear();
                        reader.read_line(&mut line).unwrap();
                        if line == "\r\n" {
                            break;
                        }
                        assert!(!line.is_empty());
                        authorization |=
                            line.eq_ignore_ascii_case("Authorization: Bearer fixture-token\r\n");
                        workspace |=
                            line.eq_ignore_ascii_case("chatgpt-account-id: team-fixture\r\n");
                        if let Some(raw) = line.to_ascii_lowercase().strip_prefix("content-length:")
                        {
                            length = raw.trim().parse().unwrap();
                        }
                    }
                    assert!(authorization && workspace, "{label} step {step}");
                    let mut bytes = vec![0; length];
                    reader.read_exact(&mut bytes).unwrap();
                    let (status, body) = if step < 2 {
                        assert_eq!(request, "GET /backend-api/tbo?limit=25 HTTP/1.1");
                        assert!(bytes.is_empty());
                        let items = if existing || stale && step == 1 {
                            vec![
                                json!({"id":"existing","messaging_room_id":"existing-room","display_name":"Existing"}),
                            ]
                        } else {
                            vec![]
                        };
                        ("200 OK", json!({"items":items, "has_more":false}))
                    } else {
                        assert_eq!(request, "POST /backend-api/tbo HTTP/1.1");
                        let mut expected = json!({
                            "display_name":"New Dot", "create_thread":true,
                            "create_additional":existing, "should_initialize":true
                        });
                        if label == "additional-colored" {
                            expected["color"] = json!("violet");
                        }
                        assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), expected);
                        if ambiguous {
                            ("503 Service Unavailable", json!({}))
                        } else {
                            (
                                "200 OK",
                                json!({"id":"new-profile","display_name":"New Dot","messaging_room_id":"new-room","active_root_thread_id":"new-thread","color":if label=="additional-colored"{Some("violet")}else{None}}),
                            )
                        }
                    };
                    let body = body.to_string();
                    write!(socket, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
                }
                thread::sleep(Duration::from_millis(100));
                assert!(
                    listener.accept().is_err(),
                    "unexpected retry or mutation: {label}"
                );
            });
            let mut a =
                Account::new("fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.set_dot_account_id("team-fixture").unwrap();
            let adapter = Adapter::for_account(&a).unwrap();
            let http = DotHttp {
                adapter: &adapter,
                account: &a,
                secret: Some("fixture-token"),
                root: root.clone(),
            };
            let draft = if label == "additional-colored" {
                http.preview_create_profile_color(
                    " New Dot ",
                    Some("violet"),
                    &AtomicBool::new(false),
                )
                .unwrap()
            } else {
                http.preview_create_profile("  New Dot  ", &AtomicBool::new(false))
                    .unwrap()
            };
            assert_eq!(draft.name(), "New Dot");
            assert_eq!(draft.existing_count(), usize::from(existing));
            let other = DotHttp {
                adapter: &adapter,
                account: &a,
                secret: Some("other-token"),
                root,
            };
            let result = if changed_credential {
                other.create_profile(draft, &AtomicBool::new(false))
            } else {
                http.create_profile(draft, &AtomicBool::new(false))
            };
            if stale || changed_credential {
                assert!(matches!(result, Err(Error::Conflict)));
            } else if ambiguous {
                assert!(matches!(result, Err(Error::Http(503))));
            } else {
                let receipt = result.unwrap();
                assert_eq!(receipt.id, "new-profile");
                assert_eq!(receipt.room.as_deref(), Some("new-room"));
                assert_eq!(receipt.requested_additional, existing);
                if label == "additional-colored" {
                    assert_eq!(receipt.requested_color.as_deref(), Some("violet"));
                    assert_eq!(receipt.observed_color.as_deref(), Some("violet"));
                }
                assert!(a.remote_profile.is_none() && a.remote_room.is_none());
            }
            worker.join().unwrap();
        }
    }
    #[test]
    fn profile_creation_requires_complete_roster() {
        for body in [
            json!({}),
            json!({"items":[],"has_more":true}),
            json!({"items":[{"id":"deleting","status":"deleting"}]}),
            json!({"items":[{"id":"provisioning","display_name":"Pending"}]}),
            json!({"items":[{"id":"duplicate","messaging_room_id":"room"},{"id":"duplicate","messaging_room_id":"room"}]}),
        ] {
            assert!(creation_roster(&body).is_err());
        }
        assert!(creation_roster(&json!({"items":[]})).unwrap().is_empty());
    }

    #[test]
    fn real_dot_http_profile_text_image_restart_and_dedup() {
        use std::{
            io::{BufRead, BufReader, Read, Write},
            net::TcpListener,
            thread,
            time::{Duration, Instant},
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let root = url::Url::parse(&format!(
            "http://{}/backend-api",
            listener.local_addr().unwrap()
        ))
        .unwrap();
        let mut raw = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(2, 2, image::Rgb([23, 45, 67]))
            .write_to(&mut raw, image::ImageFormat::Png)
            .unwrap();
        let image = crate::attachment::PreparedImage::decode(&raw.into_inner()).unwrap();
        let png = image.png().to_vec();
        let mut text = Message::new(
            Role::User,
            "one explicit text".into(),
            None,
            Delivery::Sending,
        )
        .unwrap();
        let mut unselected =
            Account::new("fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        unselected.set_dot_account_id("team-fixture").unwrap();
        let mut image_target = unselected.clone();
        image_target.remote_profile = Some("dot-a".into());
        image_target.remote_room = Some("room-a".into());
        let picture =
            Message::new_dot_image(&image_target, String::new(), image.receipt().clone()).unwrap();
        let bad_text =
            Message::new(Role::User, "ambiguous text".into(), None, Delivery::Sending).unwrap();
        let bad_image =
            Message::new_dot_image(&image_target, " \t\n".into(), image.receipt().clone()).unwrap();
        let bad_text_id = bad_text.id;
        let bad_image_id = bad_image.id;
        let text_id = text.id;
        let image_id = picture.id;
        let worker = thread::spawn(move || {
            let profile = json!({"id":"dot-a","display_name":"Fixture","messaging_room_id":"room-a","active_root_thread_id":"thread-a","status":"active"});
            let room_proof = json!({"type":"DM","app_source":"chatgpt:messaging","id":"room-a","aeon_id":"dot-a","members":[{"account_user_id":"fixture-dot","aeon_id":"dot-a"},{"account_user_id":"fixture-human"}]});
            let sent_text = json!({"id":"sent-text","room_id":"room-a","role":"user","account_user_id":"fixture-human","request_id":text_id.to_string(),"text":"one explicit text","created_at":"2026-01-01T00:00:01Z"});
            let sent_image = json!({"id":"sent-image","room_id":"room-a","role":"user","account_user_id":"fixture-human","request_id":image_id.to_string(),"content":{"text":"","attachments":[{"type":"file","file_id":"file-1"}]},"created_at":"2026-01-01T00:00:03Z"});
            let reply = json!({"id":"reply-text","room_id":"room-a","role":"assistant","account_user_id":"fixture-dot","text":"fixture reply","created_at":"2026-01-01T00:00:02Z"});
            let image_reply = json!({"id":"reply-image","room_id":"room-a","role":"assistant","account_user_id":"fixture-dot","text":"fixture image reply","created_at":"2026-01-01T00:00:04Z"});
            let all = json!({"items":[image_reply,sent_image,reply,sent_text],"has_more":false});
            // Exactly one profile+room proof before each send/read, except
            // initial roster/detail and final message after each image upload.
            let plan = [
                (0, 0),
                (1, 0),
                (2, 1),
                (2, 2),
                (2, 0),
                (3, 1),
                (3, 2),
                (3, 0),
                (4, 1),
                (4, 2),
                (4, 0),
                (5, 1),
                (5, 2),
                (5, 0),
                (6, 0),
                (7, 1),
                (7, 2),
                (7, 0),
                (8, 1),
                (8, 2),
                (8, 0),
                (9, 1),
                (9, 2),
                (9, 0),
                (10, 1),
                (10, 2),
                (10, 0),
                (11, 0),
            ];
            for (step, verify) in plan {
                let start = Instant::now();
                let mut socket = loop {
                    match listener.accept() {
                        Ok((s, _)) => break s,
                        Err(e)
                            if e.kind() == std::io::ErrorKind::WouldBlock
                                && start.elapsed() < Duration::from_secs(8) =>
                        {
                            thread::sleep(Duration::from_millis(10))
                        }
                        Err(e) => panic!("fixture step {step}: {e}"),
                    }
                };
                socket
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut reader = BufReader::new(&mut socket);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let request = line.trim().to_owned();
                let mut length = 0;
                let mut authorization = false;
                let mut workspace = false;
                let mut multipart = false;
                loop {
                    line.clear();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" {
                        break;
                    }
                    assert!(!line.is_empty());
                    if let Some(raw) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = raw.trim().parse().unwrap();
                    }
                    if line.eq_ignore_ascii_case("Authorization: Bearer fixture-token\r\n") {
                        authorization = true;
                    }
                    if line.eq_ignore_ascii_case("chatgpt-account-id: team-fixture\r\n") {
                        workspace = true;
                    }
                    if line
                        .to_ascii_lowercase()
                        .starts_with("content-type: multipart/form-data; boundary=")
                    {
                        multipart = true;
                    }
                }
                assert!(authorization && workspace);
                let mut bytes = vec![0; length];
                reader.read_exact(&mut bytes).unwrap();
                let res = if verify == 1 {
                    assert_eq!(request, "GET /backend-api/tbo/dot-a HTTP/1.1");
                    profile.clone()
                } else if verify == 2 {
                    assert_eq!(request, "GET /backend-api/messaging/rooms/room-a HTTP/1.1");
                    room_proof.clone()
                } else {
                    match step {
                        0 => {
                            assert_eq!(request, "GET /backend-api/tbo?limit=25 HTTP/1.1");
                            json!({"items":[profile]})
                        }
                        1 => {
                            assert_eq!(request, "GET /backend-api/tbo/dot-a HTTP/1.1");
                            profile.clone()
                        }
                        2 => {
                            assert_eq!(
                                request,
                                "GET /backend-api/messaging/rooms/room-a/messages?limit=32 HTTP/1.1"
                            );
                            json!({"items":[]})
                        }
                        3 | 6 => {
                            assert_eq!(
                                request,
                                "POST /backend-api/messaging/rooms/room-a/messages HTTP/1.1"
                            );
                            let b: Value = serde_json::from_slice(&bytes).unwrap();
                            let id = if step == 3 { text_id } else { image_id };
                            assert_eq!(b["request_id"], id.to_string());
                            assert_eq!(b["idempotency_token"], id.to_string());
                            if step == 3 {
                                assert_eq!(
                                    b["content"],
                                    json!({"text":"one explicit text","attachments":[]})
                                );
                                sent_text.clone()
                            } else {
                                assert_eq!(
                                    b["content"],
                                    json!({"text":"","attachments":[{"type":"file","file_id":"file-1"}]})
                                );
                                sent_image.clone()
                            }
                        }
                        4 => {
                            assert_eq!(
                                request,
                                "GET /backend-api/messaging/rooms/room-a/messages?limit=32&after=sent-text HTTP/1.1"
                            );
                            json!({"items":[reply]})
                        }
                        5 | 10 => {
                            assert_eq!(
                                request,
                                "POST /backend-api/messaging/rooms/room-a/files HTTP/1.1"
                            );
                            assert!(multipart);
                            assert!(bytes.windows(png.len()).any(|w| w == png));
                            assert!(
                                bytes
                                    .windows(br#"filename="image.png""#.len())
                                    .any(|w| w == br#"filename="image.png""#)
                            );
                            json!({"id":"file-1","room_id":"room-a"})
                        }
                        7 | 8 => {
                            assert_eq!(
                                request,
                                "GET /backend-api/messaging/rooms/room-a/messages?limit=32 HTTP/1.1"
                            );
                            all.clone()
                        }
                        9 | 11 => {
                            assert_eq!(
                                request,
                                "POST /backend-api/messaging/rooms/room-a/messages HTTP/1.1"
                            );
                            let b: Value = serde_json::from_slice(&bytes).unwrap();
                            let (id, content) = if step == 9 {
                                (
                                    bad_text_id,
                                    json!({"text":"ambiguous text","attachments":[]}),
                                )
                            } else {
                                (
                                    bad_image_id,
                                    json!({"text":" \t\n","attachments":[{"type":"file","file_id":"file-1"}]}),
                                )
                            };
                            assert_eq!(b["request_id"], id.to_string());
                            assert_eq!(b["idempotency_token"], id.to_string());
                            assert_eq!(b["content"], content);
                            let mut ack = json!({"id":"ambiguous-receipt","room_id":"room-a","role":"user","idempotency_token":id.to_string()});
                            if step == 11 {
                                ack["request_id"] = json!("unrelated-request");
                            }
                            ack
                        }
                        _ => unreachable!(),
                    }
                };
                let out = res.to_string();
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    out.len(),
                    out
                )
                .unwrap();
            }
            let deadline = Instant::now() + Duration::from_millis(300);
            while Instant::now() < deadline {
                assert!(listener.accept().is_err(), "ambiguous POST must not retry");
                thread::sleep(Duration::from_millis(10));
            }
        });
        let mut s = Snapshot::default();
        let a = unselected;
        let aid = a.id;
        s.add_account(a.clone()).unwrap();
        let ad = Adapter::for_account(&a).unwrap();
        fn mock<'a>(adapter: &'a Adapter, account: &'a Account, root: &url::Url) -> DotHttp<'a> {
            DotHttp {
                adapter,
                account,
                secret: Some("fixture-token"),
                root: root.clone(),
            }
        }
        let initial = mock(&ad, &a, &root);
        let rows = initial.profiles().unwrap();
        assert_eq!(rows.len(), 1);
        let p = initial.profile(&rows[0].id).unwrap();
        s.choose_dot(aid, &p).unwrap();
        let a = s.account(aid).unwrap().clone();
        let http = mock(&ad, &a, &root);
        assert_eq!(a, image_target);
        // Legacy or edited caption/receipt cannot reach a proof GET or any
        // image upload; the fixture expects history next.
        let mut changed = picture.clone();
        changed.text = "tampered caption".into();
        assert!(matches!(
            http.send_image(
                &changed,
                image.approve(&image.receipt().sha256).unwrap(),
                &AtomicBool::new(false)
            ),
            Err(Error::Conflict)
        ));
        let mut legacy = picture.clone();
        legacy.dot_image_approval = None;
        assert!(matches!(
            http.send_image(
                &legacy,
                image.approve(&image.receipt().sha256).unwrap(),
                &AtomicBool::new(false)
            ),
            Err(Error::Conflict)
        ));
        let mut wrong = picture.clone();
        wrong.image.as_mut().unwrap().width = 3;
        assert!(matches!(
            http.send_image(
                &wrong,
                image.approve(&image.receipt().sha256).unwrap(),
                &AtomicBool::new(false)
            ),
            Err(Error::Conflict)
        ));

        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("workspace.json");
        let store = crate::Store::new(db.clone()).lock().unwrap();
        s.merge_dot_page(aid, http.history_page(None, 32).unwrap())
            .unwrap();
        s.append(aid, text.clone()).unwrap();
        store.save(&s).unwrap();
        let crate::SendOutcome::Accepted {
            remote_id: Some(remote),
        } = http
            .send_text(&text, text_id, &AtomicBool::new(false))
            .unwrap()
        else {
            panic!()
        };
        text.remote_id = Some(remote);
        text.delivery = Delivery::Accepted;
        s.conversations.get_mut(&aid).unwrap().messages[0] = text;
        store.save(&s).unwrap();
        assert_eq!(
            s.merge_dot_page(aid, http.history_page(Some("sent-text"), 32).unwrap())
                .unwrap()
                .added,
            1
        );
        store
            .claim_dot_image_message(&mut s, aid, picture.clone())
            .unwrap();
        let approved = image.approve(&image.receipt().sha256).unwrap();
        let result = http.send_image(&picture, approved, &AtomicBool::new(false));
        assert!(
            matches!(store.finish_dot_image_message(&mut s,aid,&picture,result).unwrap(),crate::SendOutcome::Accepted{remote_id:Some(id)} if id=="sent-image")
        );
        assert_eq!(
            s.merge_dot_page(aid, http.history_page(None, 32).unwrap())
                .unwrap()
                .added,
            1
        );
        store.save(&s).unwrap();
        drop(store);
        let store = crate::Store::new(db.clone()).lock().unwrap();
        let mut restored = store.load().unwrap();
        assert_eq!(
            restored
                .merge_dot_page(aid, http.history_page(None, 32).unwrap())
                .unwrap()
                .added,
            0
        );
        assert_eq!(restored.messages(aid).len(), 4);
        assert_eq!(restored.messages(aid)[0].id, text_id);
        assert_eq!(restored.messages(aid)[2].id, image_id);
        assert!(restored.messages(aid)[2].image.is_some());
        assert!(restored.messages(aid)[2].dot_image_approval.is_some());
        assert!(restored.messages(aid)[2].text.is_empty());
        assert!(
            !std::fs::read_to_string(db)
                .unwrap()
                .contains("fixture-token")
        );
        assert!(matches!(
            http.send_text(&bad_text, bad_text_id, &AtomicBool::new(false)),
            Err(Error::Protocol)
        ));
        store
            .claim_dot_image_message(&mut restored, aid, bad_image.clone())
            .unwrap();
        let approved = image.approve(&image.receipt().sha256).unwrap();
        let result = http.send_image(&bad_image, approved, &AtomicBool::new(false));
        assert!(matches!(result, Err(Error::Protocol)));
        assert!(
            store
                .finish_dot_image_message(&mut restored, aid, &bad_image, result)
                .is_err()
        );
        let row = restored.messages(aid).last().unwrap();
        assert_eq!(row.text, " \t\n");
        assert_eq!(row.delivery, Delivery::Unknown);
        assert!(row.remote_id.is_none());
        worker.join().unwrap();
    }
    #[test]
    fn actual_live_http_subscription_no_message_post_and_reconciliation() {
        use std::{
            io::{BufRead, BufReader, Write},
            net::TcpListener,
            thread,
            time::{Duration, Instant},
        };
        let (mut s, id) = fixture();
        let a = s.account(id).unwrap().clone();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let root = url::Url::parse(&format!(
            "http://{}/backend-api",
            listener.local_addr().unwrap()
        ))
        .unwrap();
        let worker = thread::spawn(move || {
            for (path, doc) in [
                (
                    "/backend-api/tbo/dot-a",
                    json!({"id":"dot-a","display_name":"Dot","status":"active","messaging_room_id":"room-a"}),
                ),
                (
                    "/backend-api/messaging/rooms/room-a",
                    json!({"type":"DM","app_source":"chatgpt:messaging","id":"room-a","aeon_id":"dot-a","members":[{"account_user_id":"fixture-dot-member","aeon_id":"dot-a"},{"account_user_id":"fixture-human"}]}),
                ),
            ] {
                let start = Instant::now();
                let mut tcp = loop {
                    match listener.accept() {
                        Ok((s, _)) => break s,
                        Err(e)
                            if e.kind() == std::io::ErrorKind::WouldBlock
                                && start.elapsed() < Duration::from_secs(8) =>
                        {
                            thread::sleep(Duration::from_millis(10))
                        }
                        Err(e) => panic!("{e}"),
                    }
                };
                tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut reader = BufReader::new(&mut tcp);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                assert_eq!(line.trim(), format!("GET {path} HTTP/1.1"));
                let mut auth = false;
                loop {
                    line.clear();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" {
                        break;
                    }
                    assert!(!line.is_empty());
                    auth |= line.eq_ignore_ascii_case("authorization: Bearer fixture-token\r\n");
                }
                assert!(auth);
                let body = doc.to_string();
                write!(tcp,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
            }
            let start = Instant::now();
            let mut tcp = loop {
                match listener.accept() {
                    Ok((s, _)) => break s,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && start.elapsed() < Duration::from_secs(8) =>
                    {
                        thread::sleep(Duration::from_millis(10))
                    }
                    Err(e) => panic!("{e}"),
                }
            };
            tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut reader = BufReader::new(&mut tcp);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert_eq!(
                line.trim(),
                "POST /backend-api/messaging/rooms/room-a/live HTTP/1.1"
            );
            let (mut accept, mut auth, mut len) = (false, false, 0usize);
            loop {
                line.clear();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" {
                    break;
                }
                assert!(!line.is_empty());
                accept |= line.eq_ignore_ascii_case("accept: text/event-stream\r\n");
                auth |= line.eq_ignore_ascii_case("authorization: Bearer fixture-token\r\n");
                if let Some(raw) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    len = raw.trim().parse().unwrap();
                }
            }
            assert!(accept && auth);
            assert_eq!(len, 0);
            let rows = [
                json!({"type":"calpico-is-responding-heartbeat","payload":{"room_id":"room-a","typing":true,"source":{"role":"user","account_user_id":"fixture-dot-member"}}}),
                json!({"type":"calpico-is-responding-heartbeat","payload":{"room_id":"room-a","typing":false,"source":{"role":"user","account_user_id":"fixture-human"}}}),
                json!({"type":"calpico-is-responding-heartbeat","payload":{"room_id":"room-a","typing":false,"source":{"role":"assistant","account_user_id":"fixture-dot-member"}}}),
                json!({"type":"calpico-is-responding-heartbeat","payload":{"room_id":"room-a","typing":false,"source":null}}),
                json!({"type":"calpico-message-add","payload":{"room_id":"other","message":{"id":"bad","role":"user","account_user_id":"fixture-dot-member","text":"foreign"}}}),
                json!({"type":"calpico-message-add","payload":{"room_id":"room-a","message":{"id":"m","role":"user","account_user_id":"fixture-dot-member","text":"first"}}}),
                json!({"type":"calpico-message-update","payload":{"room_id":"room-a","message_id":"PRIVATE-HINT-UPDATE"}}),
                json!({"type":"calpico-message-task-associated","payload":{"room_id":"room-a","message_id":"PRIVATE-HINT-TASK","message":null}}),
                json!({"type":"calpico-message-update","payload":{"room_id":"other","message_id":"foreign-hint"}}),
                json!({"type":"calpico-message-update","payload":{"message_id":"unscoped-hint"}}),
                json!({"type":"calpico-room-live-state","payload":{"room_id":"room-a","threads":[{"turn_status":"unknown","summary":"DO NOT EMIT"}]}}),
                json!({"type":"calpico-room-live","payload":{"room_id":"room-a","threads":[{"turn_status":"","activity_status":{"status_type":""}}]}}),
                json!({"type":"calpico-message-update","payload":{"room_id":"room-a","message_id":"m","message":{"id":"m","role":"user","account_user_id":"fixture-dot-member","text":"done","created_at":"2026-01-01T00:00:01Z"}}}),
            ];
            let bytes = rows
                .iter()
                .map(|v| format!("data: {v}\r\n\r\n"))
                .collect::<String>();
            write!(tcp,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",bytes.len()).unwrap();
            for part in bytes.as_bytes().chunks(7) {
                tcp.write_all(part).unwrap();
            }
            assert!(listener.accept().is_err());
        });
        let adapter = Adapter::for_account(&a).unwrap();
        let http = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some("fixture-token"),
            root,
        };
        let mut observed = 0;
        let mut hints = 0;
        let n = http
            .live(&AtomicBool::new(false), |event| {
                match event {
                    LiveObservation::Message(page) => {
                        s.merge_dot_page(id, *page)?;
                    }
                    LiveObservation::Activity { busy, .. } => {
                        assert!(busy);
                        observed += 1;
                    }
                    LiveObservation::RefreshHint => {
                        hints += 1;
                    }
                }
                Ok(())
            })
            .unwrap();
        assert_eq!(n, 5);
        assert_eq!(observed, 1);
        assert_eq!(hints, 2);
        assert_eq!(s.messages(id).len(), 1);
        assert_eq!(s.messages(id)[0].text, "done");
        assert!(
            crate::dot_observation::verified_created_at_ns(&s.messages(id)[0], "room-a").is_some()
        );
        assert!(!serde_json::to_string(&s).unwrap().contains("PRIVATE-HINT"));
        worker.join().unwrap();
        let proof = crate::dot_room_proof::live_fixture(&a);
        let page = parse_page_with_proof(
            &a,
            None,
            32,
            &json!({"items":[{"id":"m","role":"user","account_user_id":"fixture-dot-member","text":"done"}]}),
            Some(&proof),
        )
        .unwrap();
        assert_eq!(s.merge_dot_page(id, page).unwrap().added, 0);
    }
    #[test]
    fn exact_id_only_change_hints_are_not_rows_and_conflicting_envelope_ids_refuse() {
        let (state, id) = fixture();
        let a = state.account(id).unwrap();
        let proof = crate::dot_room_proof::live_fixture(a);
        let wrap = |kind: &str, payload: Value| json!({"type":kind,"payload":payload});
        for kind in ["calpico-message-update", "calpico-message-task-associated"] {
            for room in [Some("room-a"), Some("other"), None] {
                let mut payload = json!({"message_id":"RAW-PRIVATE-ID"});
                if let Some(room) = room {
                    payload["room_id"] = json!(room);
                }
                let observation = live_event(a, &proof, &wrap(kind, payload)).unwrap();
                if room == Some("room-a") {
                    assert!(matches!(&observation, Some(LiveObservation::RefreshHint)));
                    assert!(!format!("{observation:?}").contains("RAW-PRIVATE-ID"));
                } else {
                    assert!(observation.is_none());
                }
            }
            for bad in [
                Value::Null,
                json!(7),
                json!(""),
                json!("invalid/id"),
                json!(["id"]),
            ] {
                assert!(
                    live_event(
                        a,
                        &proof,
                        &wrap(kind, json!({"room_id":"room-a","message_id":bad}))
                    )
                    .is_err()
                );
            }
            assert!(live_event(a, &proof, &wrap(kind, json!({"room_id":"room-a"}))).is_err());
        }
        assert!(
            live_event(
                a,
                &proof,
                &wrap(
                    "calpico-message-task-associated",
                    json!({"room_id":"room-a","message_id":"m","message":{"id":"m"}})
                )
            )
            .is_err()
        );
        for raw in [
            json!({"id":"m","account_user_id":"fixture-dot-member","text":"full"}),
            json!({"id":"m","deleted_at":"2026-01-01T00:00:02Z"}),
        ] {
            let valid = wrap(
                "calpico-message-update",
                json!({"room_id":"room-a","message_id":"m","message":raw.clone()}),
            );
            assert!(matches!(
                live_event(a, &proof, &valid).unwrap(),
                Some(LiveObservation::Message(_))
            ));
            for bad in [json!("other-id"), Value::Null, json!(9)] {
                let signal = wrap(
                    "calpico-message-update",
                    json!({"room_id":"room-a","message_id":bad,"message":raw.clone()}),
                );
                assert!(live_event(a, &proof, &signal).is_err());
            }
        }
        let unknown = wrap(
            "calpico-message-update",
            json!({"room_id":"room-a","message_id":"m","message":{"id":"m","account_user_id":"unknown","text":"must not merge"}}),
        );
        assert!(live_event(a, &proof, &unknown).is_err());
        let contradictory = wrap(
            "calpico-message-update",
            json!({"room_id":"room-a","room":{"id":"other"},"message_id":"m"}),
        );
        assert!(live_event(a, &proof, &contradictory).unwrap().is_none());
        assert!(state.messages(id).is_empty());
    }

    #[test]
    fn sse_heartbeat_explicit_source_must_match_verified_dot() {
        let (s, id) = fixture();
        let a = s.account(id).unwrap();
        let proof = crate::dot_room_proof::live_fixture(a);
        let cases = [
            (None, true),
            (
                Some(json!({"role":"user","account_user_id":"fixture-dot-member"})),
                true,
            ),
            (
                Some(json!({"role":"user","account_user_id":"fixture-human"})),
                false,
            ),
            (
                Some(json!({"role":"user","account_user_id":"foreign"})),
                false,
            ),
            (
                Some(json!({"role":"assistant","account_user_id":"fixture-dot-member"})),
                false,
            ),
            (Some(json!({"account_user_id":"fixture-dot-member"})), false),
            (Some(json!({"role":"user"})), false),
            (Some(json!({"role":"user","account_user_id":7})), false),
            (Some(json!(null)), false),
            (Some(json!([])), false),
        ];
        for (source, accepted) in cases {
            for typing in [true, false] {
                let mut payload = json!({"room_id":"room-a","typing":typing});
                if let Some(source) = &source {
                    payload["source"] = source.clone();
                }
                let raw = json!({"type":"calpico-is-responding-heartbeat","payload":payload});
                let observation = live_event(a, &proof, &raw).unwrap();
                if accepted {
                    assert!(
                        matches!(observation, Some(LiveObservation::Activity { busy, label: None }) if busy == typing)
                    );
                } else {
                    assert!(observation.is_none());
                }
            }
        }
    }

    #[test]
    fn sse_room_activity_requires_explicit_busy_or_status_evidence() {
        let (s, id) = fixture();
        let a = s.account(id).unwrap();
        let proof = crate::dot_room_proof::live_fixture(a);
        let cases = [
            (
                json!({"turn_status":"unknown","summary":"not evidence"}),
                None,
            ),
            (json!({"turn_status":""}), None),
            (json!({"activity_status":{"status_type":""}}), None),
            (
                json!({"turn_status":false,"activity_status":{"status_type":null}}),
                None,
            ),
            (json!({"turn_status":"in_progress"}), Some(true)),
            (
                json!({"turn_status":"in_progress","activity_status":{"status_type":"Ready"}}),
                Some(true),
            ),
            (
                json!({"turn_status":"unknown","activity_status":{"status_type":"READY"}}),
                Some(false),
            ),
            (
                json!({"activity_status":{"status_type":"ready"}}),
                Some(false),
            ),
            (
                json!({"activity_status":{"status_type":"thinking"}}),
                Some(true),
            ),
        ];
        for kind in ["calpico-room-live", "calpico-room-live-state"] {
            for (thread, expected) in &cases {
                let event = json!({"type":kind,"payload":{"room_id":"room-a","threads":[thread]}});
                let observation = live_event(a, &proof, &event).unwrap();
                match (observation, expected) {
                    (None, None) => (),
                    (Some(LiveObservation::Activity { busy, .. }), Some(want)) => {
                        assert_eq!(busy, *want);
                    }
                    _ => panic!("unexpected activity result"),
                }
            }
        }
    }

    #[test]
    fn calpico_live_events_exact_room_and_incremental_merge() {
        let (mut s, id) = fixture();
        let a = s.account(id).unwrap().clone();
        let proof = crate::dot_room_proof::live_fixture(&a);
        let rows = [
            json!({"type":"calpico-is-responding-heartbeat","payload":{"room_id":"room-a","typing":true}}),
            json!({"type":"calpico-message-add","payload":{"room_id":"other","message":{"id":"bad","role":"user","account_user_id":"fixture-dot-member","text":"foreign"}}}),
            json!({"type":"calpico-message-add","payload":{"room_id":"room-a","message":{"id":"m","role":"user","account_user_id":"fixture-dot-member","text":"first"}}}),
            json!({"type":"calpico-message-update","payload":{"room_id":"room-a","message":{"id":"m","role":"user","account_user_id":"fixture-dot-member","text":"updated"}}}),
            json!({"type":"calpico-is-responding-heartbeat","payload":{"room_id":"room-a","typing":false}}),
        ];
        let lines = rows
            .iter()
            .map(|v| format!("data: {v}\r\n\r\n"))
            .collect::<String>();
        struct Fragment<'a>(&'a [u8]);
        impl std::io::Read for Fragment<'_> {
            fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
                let n = out.len().min(self.0.len()).min(3);
                out[..n].copy_from_slice(&self.0[..n]);
                self.0 = &self.0[n..];
                Ok(n)
            }
        }
        let mut observed = Vec::new();
        assert_eq!(
            read_live(
                &a,
                &proof,
                Fragment(lines.as_bytes()),
                &AtomicBool::new(false),
                |event| {
                    match event {
                        LiveObservation::Message(p) => {
                            s.merge_dot_page(id, *p)?;
                        }
                        LiveObservation::Activity { busy, .. } => observed.push(busy),
                        LiveObservation::RefreshHint => panic!("fixture has no ID-only signal"),
                    }
                    Ok(())
                }
            )
            .unwrap(),
            4
        );
        assert_eq!(observed, vec![true, false]);
        assert_eq!(s.messages(id).len(), 1);
        assert_eq!(s.messages(id)[0].text, "updated");
        assert!(
            read_live(
                &a,
                &proof,
                "data: {".as_bytes(),
                &AtomicBool::new(false),
                |_| Ok(())
            )
            .is_err()
        );
    }
    #[test]
    fn actual_storage_download_no_bearer_exact_bytes_new_file() {
        use std::{
            io::{BufRead, BufReader, Write},
            net::TcpListener,
            thread,
            time::{Duration, Instant},
        };
        let (mut s, id) = fixture();
        let a = s.account(id).unwrap().clone();
        let page=parse_page(&a,None,32,&json!({"items":[{"id":"msg","role":"assistant","content":{"attachments":[{"file_id":"file-1"}]}}]})).unwrap();
        s.merge_dot_page(id, page).unwrap();
        let target = s.dot_download_target(id, "msg", "file-1").unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = url::Url::parse(&format!(
            "http://{}/file?signature=fixture",
            listener.local_addr().unwrap()
        ))
        .unwrap();
        let worker = thread::spawn(move || {
            let start = Instant::now();
            let mut socket = loop {
                match listener.accept() {
                    Ok((s, _)) => break s,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && start.elapsed() < Duration::from_secs(8) =>
                    {
                        thread::sleep(Duration::from_millis(10))
                    }
                    Err(e) => panic!("{e}"),
                }
            };
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut r = BufReader::new(&mut socket);
            let mut line = String::new();
            r.read_line(&mut line).unwrap();
            assert_eq!(line.trim(), "GET /file?signature=fixture HTTP/1.1");
            loop {
                line.clear();
                r.read_line(&mut line).unwrap();
                if line == "\r\n" {
                    break;
                }
                assert!(!line.is_empty());
                let lower = line.to_ascii_lowercase();
                assert!(
                    !lower.starts_with("authorization:")
                        && !lower.starts_with("chatgpt-account-id:")
                        && !lower.starts_with("x-openai-expected-account-id:")
                        && !lower.starts_with("cookie:")
                        && !lower.starts_with("origin:")
                        && !lower.starts_with("referer:")
                );
            }
            write!(socket,"HTTP/1.1 200 OK\r\nContent-Length: 7\r\nContent-Type: text/plain\r\nConnection: close\r\n\r\nfixture").unwrap();
        });
        let adapter = Adapter::for_account(&a).unwrap();
        let http = DotHttp::new(&adapter, &a, Some("must-not-forward")).unwrap();
        // Private test-only URL capability; production cannot construct this
        // HTTP destination because download_url demands approved HTTPS.
        let item = fetch_file(
            &http,
            &target,
            DownloadUrl {
                url,
                send_bearer: false,
                room_declared_mime: None,
            },
            &AtomicBool::new(false),
        )
        .unwrap();
        worker.join().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("explicit-output");
        let preview = item.save_new_with_text_preview(&path).unwrap().unwrap();
        assert_eq!(preview.path(), Some(path.as_path()));
        assert_eq!(preview.text(), "fixture");
        assert_eq!(preview.sha256(), item.receipt().sha256);
        assert!(item.save_new_with_text_preview(&path).is_err());
        assert!(item.save_new(&path).is_err());
        assert_eq!(std::fs::read(path).unwrap(), b"fixture");
        assert_eq!(item.receipt().bytes, 7);
        assert_eq!(item.receipt().mime_type.as_deref(), Some("text/plain"));
        assert!(
            !serde_json::to_string(item.receipt())
                .unwrap()
                .contains("signature")
        );
    }
    #[test]
    fn whole_download_requires_http_200_without_unsolicited_range() {
        use std::{
            io::{BufRead, BufReader, Write},
            net::TcpListener,
            thread,
            time::{Duration, Instant},
        };
        let (mut s, id) = fixture();
        let a = s.account(id).unwrap().clone();
        let page = parse_page(&a, None, 32, &json!({"items":[{"id":"msg","role":"assistant","content":{"attachments":[{"file_id":"file-1"}]}}]})).unwrap();
        s.merge_dot_page(id, page).unwrap();
        let target = s.dot_download_target(id, "msg", "file-1").unwrap();
        let adapter = Adapter::for_account(&a).unwrap();
        let http = DotHttp::new(&adapter, &a, Some("synthetic-download-token")).unwrap();
        let cases = [
            ("200 OK", "Content-Length: 8\r\n", "complete", None),
            ("200 OK", "Content-Length: 0\r\n", "", None),
            (
                "206 Partial Content",
                "Content-Range: bytes 0-3/8\r\nContent-Length: 4\r\n",
                "part",
                Some("protocol"),
            ),
            (
                "204 No Content",
                "Content-Length: 0\r\n",
                "",
                Some("protocol"),
            ),
            (
                "200 OK",
                "Content-Range: bytes 0-3/8\r\nContent-Length: 4\r\n",
                "part",
                Some("protocol"),
            ),
            (
                "200 OK",
                "Content-Range: \r\nContent-Length: 4\r\n",
                "part",
                Some("protocol"),
            ),
            (
                "403 Forbidden",
                "cf-mitigated: challenge\r\nContent-Length: 0\r\n",
                "",
                Some("forbidden"),
            ),
            (
                "404 Not Found",
                "Content-Length: 0\r\n",
                "",
                Some("not-found"),
            ),
            // Whole-response HTTP framing must also complete successfully.
            ("200 OK", "Content-Length: 8\r\n", "part", Some("transport")),
            (
                "200 OK",
                "Transfer-Encoding: chunked\r\n",
                "4\r\npart\r\n",
                Some("transport"),
            ),
            (
                "200 OK",
                "Transfer-Encoding: chunked\r\n",
                "8\r\npart",
                Some("transport"),
            ),
            (
                "200 OK",
                "Transfer-Encoding: chunked\r\n",
                "4\r\npart\r\nz\r\n",
                Some("transport"),
            ),
            (
                "200 OK",
                "Transfer-Encoding: chunked\r\n",
                "8\r\ncomplete\r\n0\r\n\r\n",
                Some("chunked"),
            ),
        ];
        for send_bearer in [false, true] {
            for (status, headers, body, wanted) in cases {
                let listener = TcpListener::bind("127.0.0.1:0").unwrap();
                listener.set_nonblocking(true).unwrap();
                let mut resolved = resolve_download_metadata(
                    &json!({"id":"file-1","download_url":if send_bearer {
                        "https://chatgpt.com/backend-api/estuary/content?id=fixture"
                    } else {"https://files.oaiusercontent.com/file?sig=fixture"}}),
                    "file-1",
                    Some("room-a"),
                )
                .unwrap();
                assert_eq!(resolved.send_bearer, send_bearer);
                // Test-only origin replacement: production only allows the
                // real verified HTTPS route and known signed storage hosts.
                resolved.url =
                    url::Url::parse(&format!("http://{}/object", listener.local_addr().unwrap()))
                        .unwrap();
                let worker = thread::spawn(move || {
                    let deadline = Instant::now() + Duration::from_secs(5);
                    let mut socket = loop {
                        match listener.accept() {
                            Ok((socket, _)) => break socket,
                            Err(e)
                                if e.kind() == std::io::ErrorKind::WouldBlock
                                    && Instant::now() < deadline =>
                            {
                                thread::sleep(Duration::from_millis(5));
                            }
                            Err(e) => panic!("{e}"),
                        }
                    };
                    socket
                        .set_read_timeout(Some(Duration::from_secs(5)))
                        .unwrap();
                    let mut reader = BufReader::new(&mut socket);
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    assert_eq!(line.trim(), "GET /object HTTP/1.1");
                    let mut saw_bearer = false;
                    loop {
                        line.clear();
                        reader.read_line(&mut line).unwrap();
                        if line == "\r\n" {
                            break;
                        }
                        assert!(!line.is_empty());
                        let lower = line.to_ascii_lowercase();
                        assert!(!lower.starts_with("range:"));
                        if lower.starts_with("authorization:") {
                            assert_eq!(
                                lower.trim(),
                                "authorization: bearer synthetic-download-token"
                            );
                            saw_bearer = true;
                        }
                    }
                    assert_eq!(saw_bearer, send_bearer);
                    write!(socket, "HTTP/1.1 {status}\r\n{headers}Content-Type: text/plain\r\nConnection: close\r\n\r\n{body}").unwrap();
                });
                let observed = fetch_file(&http, &target, resolved, &AtomicBool::new(false));
                worker.join().unwrap();
                match wanted {
                    None => {
                        let downloaded = observed.unwrap();
                        assert_eq!(downloaded.receipt().bytes, body.len());
                        assert_eq!(downloaded.bytes, body.as_bytes());
                    }
                    Some("transport") => assert!(
                        matches!(observed, Err(Error::Transport)),
                        "{status} {headers} {body:?}"
                    ),
                    Some("chunked") => {
                        let downloaded = observed.unwrap();
                        assert_eq!(downloaded.receipt().bytes, 8);
                        assert_eq!(downloaded.bytes, b"complete");
                    }
                    Some("protocol") => assert!(
                        matches!(observed, Err(Error::Protocol)),
                        "{status} {headers}"
                    ),
                    Some("forbidden") if send_bearer => {
                        assert!(matches!(observed, Err(Error::DotChallenge)))
                    }
                    Some("forbidden") => assert!(matches!(observed, Err(Error::Http(403)))),
                    Some("not-found") => assert!(matches!(observed, Err(Error::Http(404)))),
                    _ => unreachable!(),
                }
            }
        }
    }
    #[test]
    fn whole_download_content_coding_cannot_mint_wrong_original_file() {
        use std::{
            io::{BufRead, BufReader, Write},
            net::TcpListener,
            thread,
            time::{Duration, Instant},
        };
        let (mut state, id) = fixture();
        let a = state.account(id).unwrap().clone();
        let page = parse_page(&a, None, 32, &json!({"items":[{"id":"msg","role":"assistant","content":{"attachments":[{"file_id":"file-1"}]}}]})).unwrap();
        state.merge_dot_page(id, page).unwrap();
        let target = state.dot_download_target(id, "msg", "file-1").unwrap();
        let adapter = Adapter::for_account(&a).unwrap();
        let http = DotHttp::new(&adapter, &a, Some("synthetic-download-token")).unwrap();
        // Literal valid gzip representation of b"fixture decoded text".
        let gzip: &[u8] = &[
            31, 139, 8, 0, 0, 0, 0, 0, 2, 3, 75, 203, 172, 40, 41, 45, 74, 85, 72, 73, 77, 206, 79,
            73, 77, 81, 40, 73, 173, 40, 1, 0, 68, 198, 196, 30, 20, 0, 0, 0,
        ];
        let cases = [
            ("Content-Encoding: gzip\r\n", "text/plain", gzip, false),
            (
                "Content-Encoding: br\r\n",
                "text/plain",
                b"encoded" as &[u8],
                false,
            ),
            (
                "Content-Encoding: identity, gzip\r\n",
                "text/plain",
                gzip,
                false,
            ),
            (
                "Content-Encoding: identity\r\nContent-Encoding: identity\r\n",
                "text/plain",
                b"ambiguous" as &[u8],
                false,
            ),
            (
                "Content-Encoding: \r\n",
                "text/plain",
                b"ambiguous" as &[u8],
                false,
            ),
            (
                "Content-Encoding: IDENTITY\r\n",
                "text/plain",
                b"fixture decoded text" as &[u8],
                true,
            ),
            ("", "text/plain", b"fixture decoded text" as &[u8], true),
            ("", "application/gzip", gzip, true),
        ];
        for send_bearer in [false, true] {
            for (headers, mime, body, accepted) in cases {
                let listener = TcpListener::bind("127.0.0.1:0").unwrap();
                listener.set_nonblocking(true).unwrap();
                let mut resolved = resolve_download_metadata(
                    &json!({"id":"file-1","download_url":if send_bearer {
                        "https://chatgpt.com/backend-api/estuary/content?id=fixture"
                    } else {"https://files.oaiusercontent.com/file?sig=fixture"}}),
                    "file-1",
                    Some("room-a"),
                )
                .unwrap();
                resolved.url =
                    url::Url::parse(&format!("http://{}/object", listener.local_addr().unwrap()))
                        .unwrap();
                let body = body.to_vec();
                let expected = body.clone();
                let worker = thread::spawn(move || {
                    let deadline = Instant::now() + Duration::from_secs(5);
                    let mut socket = loop {
                        match listener.accept() {
                            Ok((socket, _)) => break socket,
                            Err(e)
                                if e.kind() == std::io::ErrorKind::WouldBlock
                                    && Instant::now() < deadline =>
                            {
                                thread::sleep(Duration::from_millis(5))
                            }
                            Err(e) => panic!("{e}"),
                        }
                    };
                    socket
                        .set_read_timeout(Some(Duration::from_secs(5)))
                        .unwrap();
                    let mut reader = BufReader::new(&mut socket);
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    assert_eq!(line.trim(), "GET /object HTTP/1.1");
                    let mut encoding = vec![];
                    loop {
                        line.clear();
                        reader.read_line(&mut line).unwrap();
                        if line == "\r\n" {
                            break;
                        }
                        assert!(!line.is_empty());
                        if let Some((name, value)) = line.split_once(':')
                            && name.eq_ignore_ascii_case("accept-encoding")
                        {
                            encoding.push(value.trim().to_owned());
                        }
                    }
                    write!(socket, "HTTP/1.1 200 OK\r\n{headers}Content-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
                    socket.write_all(&body).unwrap();
                    encoding
                });
                let observed = fetch_file(&http, &target, resolved, &AtomicBool::new(false));
                let encoding = worker.join().unwrap();
                let dir = tempfile::tempdir().unwrap();
                let path = dir.path().join("explicit-output");
                if accepted {
                    let downloaded = observed.unwrap();
                    downloaded.save_new(&path).unwrap();
                    assert_eq!(std::fs::read(&path).unwrap(), expected);
                    assert_eq!(downloaded.receipt().bytes, expected.len());
                    assert_eq!(downloaded.receipt().mime_type.as_deref(), Some(mime));
                } else {
                    match observed {
                        Ok(downloaded) => {
                            downloaded.save_new(&path).unwrap();
                            assert_eq!(std::fs::read(&path).unwrap(), expected);
                            panic!(
                                "nonidentity/ambiguous transfer representation incorrectly saved as original file: {headers:?}"
                            );
                        }
                        Err(Error::Protocol) => assert!(!path.exists()),
                        Err(e) => panic!("unexpected rejection: {e}"),
                    }
                }
                assert_eq!(encoding, vec!["identity"]);
            }
        }
    }

    #[test]
    fn verified_room_metadata_mime_fallback_on_actual_storage_loopback() {
        use crate::download_preview::SavedPreview;
        use std::{
            io::{BufRead, BufReader, Write},
            net::TcpListener,
            thread,
            time::{Duration, Instant},
        };
        let (mut snapshot, id) = fixture();
        let a = snapshot.account(id).unwrap().clone();
        let page=parse_page(&a,None,32,&json!({"items":[{"id":"mime-test","role":"assistant","content":{"attachments":[{"type":"file","file_id":"CalpicoFile_mime"}]}}]})).unwrap();
        snapshot.merge_dot_page(id, page).unwrap();
        let target = snapshot
            .dot_download_target(id, "mime-test", "CalpicoFile_mime")
            .unwrap();
        let adapter = Adapter::for_account(&a).unwrap();
        let http = DotHttp::new(&adapter, &a, Some("must-not-forward")).unwrap();
        let mut png = std::io::Cursor::new(Vec::new());
        let mut jpeg = std::io::Cursor::new(Vec::new());
        let pixels = image::RgbImage::from_pixel(3, 2, image::Rgb([17, 74, 114]));
        pixels.write_to(&mut png, image::ImageFormat::Png).unwrap();
        pixels
            .write_to(&mut jpeg, image::ImageFormat::Jpeg)
            .unwrap();
        let png = png.into_inner();
        let jpeg = jpeg.into_inner();
        // (header lines, room declaration, bytes, normalized transport,
        // effective display MIME, expected actual saved preview)
        let cases = [
            (
                "Content-Type: application/octet-stream\r\n",
                "Image/PNG; x=fixture",
                png.as_slice(),
                Some("application/octet-stream"),
                Some("image/png"),
                Some("image"),
            ),
            (
                "",
                "image/jpeg",
                jpeg.as_slice(),
                None,
                Some("image/jpeg"),
                Some("image"),
            ),
            (
                "Content-Type: application/octet-stream\r\n",
                "text/markdown",
                b"plain **fixture**".as_slice(),
                Some("application/octet-stream"),
                Some("text/markdown"),
                Some("text"),
            ),
            (
                "Content-Type: text/plain\r\n",
                "image/png",
                png.as_slice(),
                Some("text/plain"),
                Some("text/plain"),
                None,
            ),
            (
                "Content-Type: text/html\r\n",
                "text/plain",
                b"<script>not executed</script>".as_slice(),
                Some("text/html"),
                Some("text/html"),
                None,
            ),
            (
                "Content-Type: application/octet-stream\r\n",
                "text/plain",
                b"\xffinvalid".as_slice(),
                Some("application/octet-stream"),
                Some("application/octet-stream"),
                None,
            ),
            (
                "Content-Type: application/octet-stream\r\n",
                "image/jpeg",
                png.as_slice(),
                Some("application/octet-stream"),
                Some("application/octet-stream"),
                None,
            ),
            (
                "Content-Type: application/octet-stream\r\n",
                "image/svg+xml",
                b"<svg></svg>".as_slice(),
                Some("application/octet-stream"),
                Some("application/octet-stream"),
                None,
            ),
            (
                "Content-Type: garbage\r\n",
                "text/plain",
                b"safe text".as_slice(),
                None,
                None,
                None,
            ),
            (
                "Content-Type: application/octet-stream\r\nContent-Type: text/html\r\n",
                "text/plain",
                b"safe text".as_slice(),
                None,
                None,
                None,
            ),
        ];
        let dir = tempfile::tempdir().unwrap();
        for (n, (headers, declared, bytes, transport, effective, preview)) in
            cases.into_iter().enumerate()
        {
            let mut resolved=resolve_download_metadata(&json!({"id":"CalpicoFile_mime","room_id":"room-a","mime_type":declared,"download_url":"https://files.oaiusercontent.com/mime?sig=synthetic"}),"CalpicoFile_mime",Some("room-a")).unwrap();
            assert!(!resolved.send_bearer);
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            // Test-only replacement of verified signed origin with an
            // isolated loopback server; production resolver never allows it.
            resolved.url = url::Url::parse(&format!(
                "http://{}/mime?sig=synthetic",
                listener.local_addr().unwrap()
            ))
            .unwrap();
            let data = bytes.to_vec();
            let worker = thread::spawn(move || {
                let deadline = Instant::now() + Duration::from_secs(5);
                let mut socket = loop {
                    match listener.accept() {
                        Ok((socket, _)) => break socket,
                        Err(e)
                            if e.kind() == std::io::ErrorKind::WouldBlock
                                && Instant::now() < deadline =>
                        {
                            thread::sleep(Duration::from_millis(5))
                        }
                        Err(e) => panic!("{e}"),
                    }
                };
                socket
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut reader = BufReader::new(&mut socket);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                assert_eq!(line.trim(), "GET /mime?sig=synthetic HTTP/1.1");
                loop {
                    line.clear();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" {
                        break;
                    }
                    assert!(!line.is_empty());
                    let lower = line.to_ascii_lowercase();
                    for forbidden in [
                        "authorization:",
                        "cookie:",
                        "chatgpt-account-id:",
                        "x-openai-expected-account-id:",
                        "origin:",
                        "referer:",
                    ] {
                        assert!(!lower.starts_with(forbidden));
                    }
                }
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n{headers}Connection: close\r\n\r\n",
                    data.len()
                )
                .unwrap();
                socket.write_all(&data).unwrap();
            });
            let downloaded = fetch_file(&http, &target, resolved, &AtomicBool::new(false)).unwrap();
            worker.join().unwrap();
            let receipt = downloaded.receipt();
            assert_eq!(
                receipt.transport_mime_type.as_deref(),
                transport,
                "transport case {n}"
            );
            assert_eq!(
                receipt.room_declared_mime_type,
                normalized_media_mime(declared)
            );
            assert_eq!(
                receipt.mime_type.as_deref(),
                effective,
                "effective case {n}"
            );
            let path = dir.path().join(format!("explicit-output-{n}"));
            let saved = downloaded.save_new_with_preview(&path).unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), bytes);
            let actual = match saved {
                Some(SavedPreview::Image(p)) => {
                    assert_eq!(p.dimensions(), (3, 2));
                    Some("image")
                }
                Some(SavedPreview::Text(p)) => {
                    assert_eq!(p.text(), "plain **fixture**");
                    Some("text")
                }
                #[cfg(all(feature = "pdf-preview", target_os = "linux", target_arch = "x86_64"))]
                Some(SavedPreview::Pdf(_)) => panic!("ordinary save has no PDF scope"),
                #[cfg(target_os = "linux")]
                Some(SavedPreview::Audio(_)) => panic!("ordinary save has no audio scope"),
                None => None,
            };
            assert_eq!(actual, preview, "preview case {n}");
            let encoded = serde_json::to_string(receipt).unwrap();
            assert!(!encoded.contains("synthetic") && !encoded.contains("must-not-forward"));
        }
        // Generic body without an exact room declaration stays generic:
        // no filename guess, no library metadata override.
        let library=resolve_download_metadata(&json!({"file_id":"file-1","mime_type":"image/png","download_url":"https://files.oaiusercontent.com/library"}),"file-1",None).unwrap();
        assert!(library.room_declared_mime.is_none());
        assert_eq!(
            effective_download_mime(Some("application/octet-stream"), true, None, &png).as_deref(),
            Some("application/octet-stream")
        );
        assert!(resolve_download_metadata(&json!({"id":"wrong","mime_type":"image/png","download_url":"https://files.oaiusercontent.com/mime"}),"CalpicoFile_mime",Some("room-a")).is_err());
    }
    #[test]
    fn transient_preview_exact_authenticated_body_has_no_path_or_disk_write() {
        use crate::download_preview::SavedPreview;
        let (mut state, id) = fixture();
        let account = state.account(id).unwrap().clone();
        let mut credentials = crate::Credentials::default();
        credentials.set(id, "fixture-token".into()).unwrap();
        let page=parse_page(&account,None,32,&json!({"items":[{"id":"preview-message","role":"assistant","content":{"attachments":[{"file_id":"preview-file"}]}}]})).unwrap();
        state.merge_dot_page(id, page).unwrap();
        let target = state
            .dot_download_target(id, "preview-message", "preview-file")
            .unwrap();
        let scope = || target.capture_media_scope(&state, &credentials).unwrap();
        let item = |mime: &str, data: Vec<u8>, file: &str, secret: &str, bad_digest: bool| {
            let sha256 = if bad_digest {
                "0".repeat(64)
            } else {
                ring::digest::digest(&ring::digest::SHA256, &data)
                    .as_ref()
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect()
            };
            Downloaded {
                receipt: DownloadReceipt {
                    message_id: Some("preview-message".into()),
                    library_node_id: None,
                    file_id: file.into(),
                    bytes: data.len(),
                    sha256,
                    mime_type: Some(mime.into()),
                    transport_mime_type: Some(mime.into()),
                    room_declared_mime_type: None,
                },
                bytes: data,
                source: Some((
                    account.clone(),
                    ring::digest::digest(&ring::digest::SHA256, secret.as_bytes()),
                )),
            }
        };
        let bytes = b"# Exact inert preview\n[link](https://invalid.invalid)".to_vec();
        let output = item(
            "text/markdown",
            bytes.clone(),
            "preview-file",
            "fixture-token",
            false,
        )
        .into_transient_preview(scope())
        .unwrap()
        .unwrap();
        assert!(output.path().is_none());
        let SavedPreview::Text(text) = output else {
            panic!("expected Markdown")
        };
        assert_eq!(text.text().as_bytes(), bytes);
        for (mime, data, bad_digest) in [
            ("text/html", bytes.clone(), false),
            ("text/plain", bytes.clone(), true),
            ("image/png", b"invalid pixels".to_vec(), false),
            (
                "text/plain",
                vec![b'x'; crate::download_preview::MAX_PREVIEW_BYTES + 1],
                false,
            ),
        ] {
            assert!(
                item(mime, data, "preview-file", "fixture-token", bad_digest)
                    .into_transient_preview(scope())
                    .unwrap()
                    .is_none()
            );
        }
        assert!(
            item(
                "text/plain",
                bytes.clone(),
                "wrong-file",
                "fixture-token",
                false
            )
            .into_transient_preview(scope())
            .is_err()
        );
        assert!(
            item("text/plain", bytes, "preview-file", "wrong-token", false)
                .into_transient_preview(scope())
                .is_err()
        );
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(2, 3, image::Rgb([1, 2, 3]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let image = item(
            "image/png",
            png.into_inner(),
            "preview-file",
            "fixture-token",
            false,
        )
        .into_transient_preview(scope())
        .unwrap()
        .unwrap();
        assert!(image.path().is_none());
        let SavedPreview::Image(image) = image else {
            panic!("expected image")
        };
        assert_eq!(image.dimensions(), (2, 3));
        #[cfg(all(feature = "pdf-preview", target_os = "linux", target_arch = "x86_64"))]
        {
            let pdf = item(
                "application/pdf",
                b"%PDF-1.7\nfixture bytes, never parse".to_vec(),
                "preview-file",
                "fixture-token",
                false,
            )
            .into_transient_preview(scope())
            .unwrap()
            .unwrap();
            assert!(pdf.path().is_none() && pdf.is_pdf());
        }
    }
    #[test]
    fn saved_pdf_candidate_binds_receipt_bytes_source_generation_and_pane() {
        use crate::download_preview::{MAX_PDF_SOURCE_BYTES, SavedPdfPane};
        let (mut state, id) = fixture();
        let account = state.account(id).unwrap().clone();
        let mut credentials = crate::Credentials::default();
        credentials.set(id, "fixture-token".into()).unwrap();
        let page = parse_page(&account, None, 32, &json!({"items":[{"id":"pdf-message","role":"assistant","content":{"attachments":[{"file_id":"pdf-file"}]}}]})).unwrap();
        state.merge_dot_page(id, page).unwrap();
        let target = state
            .dot_download_target(id, "pdf-message", "pdf-file")
            .unwrap();
        let scope = || target.capture_pdf_scope(&state, &credentials).unwrap();
        let bytes = b"%PDF-1.7
This is a header-only fixture; do not parse.
"
        .to_vec();
        let item = |data: Vec<u8>, mime: &str, file: &str, secret: &str, bad_digest: bool| {
            let sha256 = if bad_digest {
                "0".repeat(64)
            } else {
                ring::digest::digest(&ring::digest::SHA256, &data)
                    .as_ref()
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect()
            };
            Downloaded {
                source: Some((
                    account.clone(),
                    ring::digest::digest(&ring::digest::SHA256, secret.as_bytes()),
                )),
                receipt: DownloadReceipt {
                    message_id: Some("pdf-message".into()),
                    library_node_id: None,
                    file_id: file.into(),
                    bytes: data.len(),
                    sha256,
                    mime_type: Some(mime.into()),
                    transport_mime_type: Some(mime.into()),
                    room_declared_mime_type: None,
                },
                bytes: data,
            }
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("exact-pdf");
        let output = crate::export::PinnedOutput::prepare(&path).unwrap();
        for wrong in [
            item(
                bytes.clone(),
                "application/pdf",
                "other-file",
                "fixture-token",
                false,
            ),
            item(
                bytes.clone(),
                "application/pdf",
                "pdf-file",
                "other-token",
                false,
            ),
        ] {
            assert!(
                wrong
                    .save_pinned_with_pdf_candidate(&output, scope())
                    .is_err()
            );
            assert!(!path.exists());
        }
        let good = item(
            bytes.clone(),
            "application/pdf",
            "pdf-file",
            "fixture-token",
            false,
        );
        let pdf = good
            .save_pinned_with_pdf_candidate(&output, scope())
            .unwrap()
            .unwrap();
        assert_eq!(pdf.path(), Some(path.as_path()));
        assert_eq!(pdf.sha256(), good.receipt().sha256);
        assert_eq!(pdf.source_bytes(), bytes.len());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        std::fs::write(&path, b"replacement").unwrap();
        let issued = pdf
            .worker_bytes(&state, &credentials, SavedPdfPane::Media)
            .unwrap();
        assert_eq!(issued.as_slice(), bytes);
        assert!(
            pdf.worker_bytes(&state, &credentials, SavedPdfPane::Library)
                .is_err()
        );
        assert!(
            good.save_pinned_with_pdf_candidate(&output, scope())
                .is_err()
        );

        for (index, invalid) in [
            item(
                bytes.clone(),
                "application/octet-stream",
                "pdf-file",
                "fixture-token",
                false,
            ),
            item(
                b"not pdf".to_vec(),
                "application/pdf",
                "pdf-file",
                "fixture-token",
                false,
            ),
            item(
                bytes.clone(),
                "application/pdf",
                "pdf-file",
                "fixture-token",
                true,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let path = dir.path().join(format!("inert-{index}"));
            let output = crate::export::PinnedOutput::prepare(&path).unwrap();
            assert!(
                invalid
                    .save_pinned_with_pdf_candidate(&output, scope())
                    .unwrap()
                    .is_none()
            );
            // The explicit save still succeeded, but no viewer candidate exists.
            assert_eq!(std::fs::read(path).unwrap(), invalid.bytes);
        }
        // Candidate bounds are independent of any decoder. Existing save
        // limit also rejects a larger object without a new output file.
        let oversized = item(
            vec![0; MAX_PDF_SOURCE_BYTES + 1],
            "application/pdf",
            "pdf-file",
            "fixture-token",
            false,
        );
        let path = dir.path().join("oversize");
        let output = crate::export::PinnedOutput::prepare(&path).unwrap();
        assert!(
            oversized
                .save_pinned_with_pdf_candidate(&output, scope())
                .is_err()
        );
        assert!(!path.exists());

        let mut changed = state.clone();
        changed
            .accounts
            .iter_mut()
            .find(|a| a.id == id)
            .unwrap()
            .name = "Different".into();
        assert!(!pdf.matches_current(&changed, &credentials, SavedPdfPane::Media));
        let dead = parse_page(
            &account,
            None,
            32,
            &json!({"items":[{"id":"pdf-message","deleted_at":"2026-01-01T00:00:05Z"}]}),
        )
        .unwrap();
        changed = state.clone();
        changed.merge_dot_page(id, dead).unwrap();
        assert!(!pdf.matches_current(&changed, &credentials, SavedPdfPane::Media));
        credentials.set(id, "replacement-token".into()).unwrap();
        assert!(!pdf.matches_current(&state, &credentials, SavedPdfPane::Media));
    }

    #[test]
    fn downloaded_image_saves_exact_original_and_preview_is_not_a_reread() {
        use crate::download_preview::SavedPreview;
        let dir = tempfile::tempdir().unwrap();
        for (format, mime) in [
            (image::ImageFormat::Png, "image/png"),
            (image::ImageFormat::Jpeg, "image/jpeg"),
        ] {
            let mut out = std::io::Cursor::new(Vec::new());
            image::RgbImage::from_pixel(8, 4, image::Rgb([17, 74, 114]))
                .write_to(&mut out, format)
                .unwrap();
            let bytes = out.into_inner();
            let sha256 = ring::digest::digest(&ring::digest::SHA256, &bytes)
                .as_ref()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            let item = Downloaded {
                source: None,
                receipt: DownloadReceipt {
                    message_id: Some("fixture-message".into()),
                    library_node_id: None,
                    file_id: "file-fixture".into(),
                    bytes: bytes.len(),
                    sha256,
                    mime_type: Some(mime.into()),
                    transport_mime_type: Some(mime.into()),
                    room_declared_mime_type: None,
                },
                bytes,
            };
            let path = dir.path().join(if format == image::ImageFormat::Png {
                "saved-png"
            } else {
                "saved-jpeg"
            });
            let Some(SavedPreview::Image(preview)) = item.save_new_with_preview(&path).unwrap()
            else {
                panic!("expected image preview");
            };
            assert_eq!(std::fs::read(&path).unwrap(), item.bytes);
            assert_eq!(preview.sha256(), item.receipt().sha256);
            assert_eq!(preview.dimensions(), (8, 4));
            assert_eq!(
                preview.png(),
                crate::attachment::PreparedImage::decode(&item.bytes)
                    .unwrap()
                    .png()
            );
            assert!(item.save_new_with_preview(&path).is_err());
            std::fs::write(&path, b"different").unwrap();
            assert_eq!(
                preview.png(),
                crate::attachment::PreparedImage::decode(&item.bytes)
                    .unwrap()
                    .png()
            );
        }
        let bytes = b"<svg onload='never run'/>".to_vec();
        let sha256 = ring::digest::digest(&ring::digest::SHA256, &bytes)
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let item = Downloaded {
            source: None,
            receipt: DownloadReceipt {
                message_id: Some("fixture-message".into()),
                library_node_id: None,
                file_id: "file-svg".into(),
                bytes: bytes.len(),
                sha256,
                mime_type: Some("image/svg+xml".into()),
                transport_mime_type: Some("image/svg+xml".into()),
                room_declared_mime_type: None,
            },
            bytes,
        };
        let path = dir.path().join("saved-unsupported");
        assert!(item.save_new_with_preview(&path).unwrap().is_none());
        assert_eq!(std::fs::read(&path).unwrap(), item.bytes);
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn pinned_download_preserves_exact_bytes_and_rejects_replacement() {
        use crate::download_preview::SavedPreview;
        let bytes = b"synthetic private text".to_vec();
        let sha256 = ring::digest::digest(&ring::digest::SHA256, &bytes)
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let item = Downloaded {
            source: None,
            receipt: DownloadReceipt {
                message_id: Some("fixture".into()),
                library_node_id: None,
                file_id: "file".into(),
                bytes: bytes.len(),
                sha256,
                mime_type: Some("text/plain".into()),
                transport_mime_type: Some("text/plain".into()),
                room_declared_mime_type: None,
            },
            bytes,
        };
        let root = tempfile::tempdir().unwrap();
        let dest = root.path().join("approved");
        let moved = root.path().join("moved");
        std::fs::create_dir(&dest).unwrap();
        let path = dest.join("payload.txt");
        let pinned = crate::export::PinnedOutput::prepare(&path).unwrap();
        std::fs::rename(&dest, &moved).unwrap();
        std::fs::create_dir(&dest).unwrap();
        assert!(item.save_pinned_with_preview(&pinned).is_err());
        assert!(!path.exists() && !moved.join("payload.txt").exists());
        std::fs::remove_dir(&dest).unwrap();
        std::os::unix::fs::symlink(&moved, &dest).unwrap();
        assert!(item.save_pinned(&pinned).is_err());
        assert!(!moved.join("payload.txt").exists());
        std::fs::remove_file(&dest).unwrap();
        std::fs::rename(&moved, &dest).unwrap();
        let other = root.path().join("outside.txt");
        std::os::unix::fs::symlink(&other, &path).unwrap();
        assert!(item.save_pinned(&pinned).is_err());
        assert!(!other.exists());
        std::fs::remove_file(&path).unwrap();
        assert!(matches!(
            item.save_pinned_with_preview(&pinned).unwrap(),
            Some(SavedPreview::Text(_))
        ));
        assert_eq!(std::fs::read(&path).unwrap(), item.bytes);
        assert!(item.save_pinned(&pinned).is_err());
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    #[test]
    fn download_exact_observed_scope_and_no_arbitrary_hosts() {
        let (mut s, id) = fixture();
        let a = s.account(id).unwrap().clone();
        let p=parse_page(&a,None,32,&json!({"items":[{"id":"msg","role":"assistant","content":{"attachments":[{"file_id":"file-a","name":"x.png"}]}}]})).unwrap();
        s.merge_dot_page(id, p).unwrap();
        assert!(s.dot_download_target(id, "msg", "file-b").is_err());
        let t = s.dot_download_target(id, "msg", "file-a").unwrap();
        assert_eq!(t.file_id, "file-a");
        assert!(
            download_url("https://chatgpt.com/backend-api/files/file-a")
                .unwrap()
                .send_bearer
        );
        assert!(
            !download_url("https://files.oaiusercontent.com/file-a?sig=private")
                .unwrap()
                .send_bearer
        );
        assert!(
            !download_url("https://sdmnt-a.oaiusercontent.com/path")
                .unwrap()
                .send_bearer
        );
        for raw in [
            "http://files.oaiusercontent.com/file-a",
            "https://files.oaiusercontent.com.attacker.invalid",
            "https://chatgpt.com/backend-api/tbo",
            "https://127.0.0.1/file",
            "https://files.oaiusercontent.com:444/x",
            "https://user@files.oaiusercontent.com/x",
            "https://other.oaiusercontent.com/x",
        ] {
            assert!(download_url(raw).is_err(), "{raw}");
        }
        s.choose_dot(id, &profile("dot-b", "room-b")).unwrap();
        assert!(s.dot_download_target(id, "msg", "file-a").is_err());
    }
    #[test]
    fn incoming_attachment_identity_only_no_signed_urls_or_paths() {
        let (mut s, id) = fixture();
        let a = s.account(id).unwrap().clone();
        let v = json!({"items":[{"id":"image-reply","room_id":"room-a","role":"assistant","content":{
            "attachments":[{"attachment_id":"att-a","file":{"id":"file-a","name":"picture.png","mime_type":"image/png","download_url":"https://secret.invalid/?token=abc"}},{"file_id":"file-a","name":"duplicate"},{"attachment_id":"att-b","name":"/private/path.txt","content_type":"text/plain","url":"https://secret.invalid/2"}],
            "images":[{"file_id":"file-c","name":"third.png","mime_type":"image/png"}]}}]});
        let page = parse_page(&a, None, 32, &v).unwrap();
        assert_eq!(page.messages()[0].text, "[Attachment only]");
        assert_eq!(page.messages()[0].dot_attachments.len(), 3);
        assert_eq!(page.messages()[0].dot_attachments[1].name, None);
        assert_eq!(s.merge_dot_page(id, page).unwrap().added, 1);
        let encoded = serde_json::to_string(&s).unwrap();
        assert!(!encoded.contains("secret.invalid") && !encoded.contains("/private/path"));
        let next=parse_page(&a,None,32,&json!({"items":[{"id":"image-reply","room_id":"room-a","role":"assistant","text":"caption"}]})).unwrap();
        assert_eq!(s.merge_dot_page(id, next).unwrap().updated, 1);
        assert_eq!(s.messages(id)[0].dot_attachments.len(), 3);
        assert!(normalize_message(&json!({"id":"bad","role":"assistant","content":{"attachments":[{"url":"https://only.invalid"}]}}),"room-a").is_none());
    }
    #[test]
    fn sparse_attachment_metadata_enriches_only_exact_current_file_ids() {
        let (mut state, id) = fixture();
        let a = state.account(id).unwrap().clone();
        let raw = json!({"items":[{"id":"sparse-file","role":"assistant","content":{
            "text":"caption unchanged",
            "attachments":[
                {"type":"file","file_id":"CalpicoFile_a"},
                {"attachment_id":"CalpicoFile_a","name":"part only"},
                {"type":"file","file_id":"CalpicoFile_b","name":"Different private file.txt","mime_type":"text/plain"}
            ],
            "images":[{"type":"file","file_id":"CalpicoFile_a","attachment_id":"part-a","file":{"id":"CalpicoFile_a","name":"observed.png","mime_type":" IMAGE/PNG; metadata=discard ","download_url":"https://signed.invalid/?sig=never-store"}}],
            "files":[{"file_id":"CalpicoFile_a","name":"conflict.txt","mime_type":"text/plain","attachment_id":"other-part"}]
        }}]});
        let page = parse_page(&a, None, 32, &raw).unwrap();
        let attachments = &page.messages()[0].dot_attachments;
        assert_eq!(attachments.len(), 3);
        let first = &attachments[0];
        assert_eq!(first.file_id.as_deref(), Some("CalpicoFile_a"));
        assert_eq!(first.attachment_id.as_deref(), Some("part-a"));
        assert_eq!(first.name.as_deref(), Some("observed.png"));
        assert_eq!(first.mime_type.as_deref(), Some("image/png"));
        assert!(attachments[1].file_id.is_none());
        assert_eq!(attachments[1].name.as_deref(), Some("part only"));
        state.merge_dot_page(id, page).unwrap();
        assert!(
            state
                .dot_download_target(id, "sparse-file", "CalpicoFile_b")
                .is_ok()
        );
        // Native sparse file references do not erase known metadata for
        // the exact same file, but absent identities are not revived.
        let sparse=parse_page(&a,None,32,&json!({"items":[{"id":"sparse-file","role":"assistant",
            "content":{"text":"caption unchanged","attachments":[{"type":"file","file_id":"CalpicoFile_a"}]}}]})).unwrap();
        assert_eq!(state.merge_dot_page(id, sparse).unwrap().updated, 1);
        let files = &state.messages(id)[0].dot_attachments;
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].name.as_deref(), Some("observed.png"));
        assert_eq!(files[0].mime_type.as_deref(), Some("image/png"));
        assert!(files[0].attachment_id.is_none());
        assert!(
            state
                .dot_download_target(id, "sparse-file", "CalpicoFile_a")
                .is_ok()
        );
        assert!(
            state
                .dot_download_target(id, "sparse-file", "CalpicoFile_b")
                .is_err()
        );
        // New explicit values supersede prior hints, same file only.
        let changed=parse_page(&a,None,32,&json!({"items":[{"id":"sparse-file","role":"assistant",
            "content":{"text":"caption unchanged","files":[{"file_id":"CalpicoFile_a","name":"new.jpeg","mime_type":"image/jpeg","attachment_id":"part-a"}]}}]})).unwrap();
        state.merge_dot_page(id, changed).unwrap();
        let file = &state.messages(id)[0].dot_attachments[0];
        assert_eq!(file.name.as_deref(), Some("new.jpeg"));
        assert_eq!(file.mime_type.as_deref(), Some("image/jpeg"));
        // A different file ID sharing the same attachment ID is not the
        // same file. Never transfer old metadata, file IDs, or capability.
        let replacement=parse_page(&a,None,32,&json!({"items":[{"id":"sparse-file","role":"assistant",
            "content":{"text":"caption unchanged","attachments":[{"file_id":"CalpicoFile_new","attachment_id":"part-a"}]}}]})).unwrap();
        state.merge_dot_page(id, replacement).unwrap();
        let file = &state.messages(id)[0].dot_attachments[0];
        assert_eq!(file.file_id.as_deref(), Some("CalpicoFile_new"));
        assert!(file.name.is_none() && file.mime_type.is_none());
        assert!(
            state
                .dot_download_target(id, "sparse-file", "CalpicoFile_a")
                .is_err()
        );
        assert!(
            state
                .dot_download_target(id, "sparse-file", "CalpicoFile_new")
                .is_ok()
        );
        // Attachment-only part with same literal ID does not inherit file
        // identity or become a download target after a sparse update.
        let part = parse_page(
            &a,
            None,
            32,
            &json!({"items":[{"id":"sparse-file","role":"assistant","content":{
            "text":"caption unchanged","attachments":[{"attachment_id":"CalpicoFile_new"}]}}]}),
        )
        .unwrap();
        state.merge_dot_page(id, part).unwrap();
        assert!(state.messages(id)[0].dot_attachments[0].file_id.is_none());
        assert!(
            state
                .dot_download_target(id, "sparse-file", "CalpicoFile_new")
                .is_err()
        );
        let historical = state.messages(id).to_vec();
        let dead=parse_page(&a,None,32,&json!({"items":[{"id":"sparse-file","room_id":"room-a","deleted_at":"2026-01-01T00:00:00Z"}]})).unwrap();
        state.merge_dot_page(id, dead).unwrap();
        state
            .merge_dot_page(id, parse_page(&a, None, 32, &raw).unwrap())
            .unwrap();
        assert_eq!(state.messages(id), historical);
        assert!(
            state
                .dot_download_target(id, "sparse-file", "CalpicoFile_a")
                .is_err()
        );
        let encoded = serde_json::to_string(&state).unwrap();
        assert!(
            !encoded.contains("signed.invalid")
                && !encoded.contains("never-store")
                && !encoded.contains("metadata=discard")
        );
    }
    #[test]
    fn null_optional_attachment_arrays_preserve_text_and_known_attachment_history() {
        let (mut s, id) = fixture();
        let a = s.account(id).unwrap().clone();
        let first=parse_page(&a,None,32,&json!({"items":[{"id":"known","role":"assistant","content":{"text":"first","attachments":[{"file_id":"CalpicoFile_known","mime_type":"image/png"}]}}]})).unwrap();
        s.merge_dot_page(id, first).unwrap();
        let before = s.messages(id)[0].dot_attachments.clone();
        let update=parse_page(&a,None,32,&json!({"items":[{"id":"known","role":"assistant","content":{"text":"updated","attachments":null,"images":null,"videos":null,"media":null,"files":null}},
            {"id":"plain","role":"assistant","content":{"text":"new plain message","attachments":null,"images":null,"videos":null,"media":null,"files":null}}]})).unwrap();
        assert_eq!(update.messages().len(), 2);
        s.merge_dot_page(id, update).unwrap();
        let known = s
            .messages(id)
            .iter()
            .find(|m| m.remote_id.as_deref() == Some("known"))
            .unwrap();
        assert_eq!(known.text, "updated");
        assert_eq!(known.dot_attachments, before);
        assert!(
            s.messages(id)
                .iter()
                .any(|m| m.remote_id.as_deref() == Some("plain") && m.text == "new plain message")
        );
        assert!(normalize_message(&json!({"id":"malformed","role":"assistant","content":{"text":"invalid","attachments":{"file_id":"x"}}}),"room-a").is_none());
    }
    #[test]
    fn watcher_fences_target_and_rate() {
        let (mut s, id) = fixture();
        let mut watch = Watch::new(s.account(id).unwrap(), 1000).unwrap();
        assert!(watch.claim(1000));
        assert!(!watch.claim(1001));
        assert!(!watch.claim(10999));
        assert!(watch.claim(11000));
        s.choose_dot(id, &profile("dot-b", "room-b")).unwrap();
        assert!(!watch.matches(s.account(id).unwrap()));
    }
    #[test]
    fn dot_image_upload_requires_scoped_id_and_exact_message_link() {
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(2, 2, image::Rgb([10, 20, 30]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let img = crate::attachment::PreparedImage::decode(&png.into_inner()).unwrap();
        let approved = img.approve(&img.receipt().sha256).unwrap();
        let form = image_form(&approved).unwrap();
        // Build a local-only request object; actual external origin cannot be overridden.
        let req = reqwest::blocking::Client::new()
            .post("http://127.0.0.1:1/files")
            .multipart(form)
            .build()
            .unwrap();
        assert!(
            req.headers()["content-type"]
                .to_str()
                .unwrap()
                .starts_with("multipart/form-data; boundary=")
        );
        assert!(room_attachment(&json!({"id":"file-1","room_id":"another"}), "room").is_err());
        assert!(
            room_attachment(&json!({"upload_url":"https://untrusted.invalid"}), "room").is_err()
        );
        let att = room_attachment(
            &json!({"id":"file-1","room_id":"room","upload_url":"https://ignored.invalid"}),
            "room",
        )
        .unwrap();
        let body = send_body("inspect", Id::new_v4(), vec![att]).unwrap();
        assert_eq!(
            body["content"]["attachments"],
            json!([{"type":"file","file_id":"file-1"}])
        );
        assert!(!body.to_string().contains("ignored.invalid"));
    }
    #[test]
    fn exact_send_receipt_no_fabricated_acceptance() {
        let id = Id::new_v4();
        let body = send_body("hello", id, vec![]).unwrap();
        assert_eq!(body["request_id"], id.to_string());
        assert_eq!(body["idempotency_token"], id.to_string());
        assert_eq!(body["content"]["text"], "hello");
        assert_eq!(
            accepted_message(
                &json!({"id":"sent","room_id":"room","role":"user","request_id":id.to_string()}),
                "room",
                id
            )
            .unwrap(),
            "sent"
        );
        let rid = id.to_string();
        assert_eq!(
            accepted_message(&json!({"message_id":7,"request_id":rid}), "room", id).unwrap(),
            "7"
        );
        for v in [
            json!({}),
            json!({"id":"x","room_id":"room","role":"user"}),
            json!({"id":"x","idempotency_token":rid}),
            json!({"id":"x","request_id":null}),
            json!({"id":"x","request_id":7}),
            json!({"id":"x","request_id":"wrong","idempotency_token":rid}),
            json!({"id":"x","request_id":rid,"idempotency_token":"wrong"}),
            json!({"id":"x","request_id":rid,"idempotency_token":null}),
            json!({"id":"x","request_id":rid,"room_id":"other"}),
            json!({"id":"x","request_id":rid,"role":"assistant"}),
            json!({"id":"x","request_id":rid,"role":null}),
            json!({"id":"x","request_id":rid,"account_user_id":"calpico-member-other"}),
            json!({"id":"x","request_id":rid,"author":"bot"}),
            json!({"id":"x","message_id":"different","request_id":rid}),
            json!({"request_id":rid}),
        ] {
            assert!(matches!(
                accepted_message(&v, "room", id),
                Err(Error::Protocol)
            ));
        }
    }
    #[test]
    fn real_runtime_pause_and_stale_guard_no_resume() {
        use std::{
            io::{BufRead, BufReader, Read, Write},
            net::TcpListener,
            thread,
            time::{Duration, Instant},
        };
        let (s, id) = fixture();
        let mut credentials = crate::Credentials::default();
        credentials.set(id, "fixture-token".into()).unwrap();
        use crate::active_route::{RouteUse, SelectedRuntimeObservation, WorkerRoutePin};
        use std::collections::BTreeMap;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let root = url::Url::parse(&format!(
            "http://{}/backend-api",
            listener.local_addr().unwrap()
        ))
        .unwrap();
        let worker = thread::spawn(move || {
            for step in 0..5 {
                let start = Instant::now();
                let mut tcp = loop {
                    match listener.accept() {
                        Ok((s, _)) => break s,
                        Err(e)
                            if e.kind() == std::io::ErrorKind::WouldBlock
                                && start.elapsed() < Duration::from_secs(8) =>
                        {
                            thread::sleep(Duration::from_millis(10))
                        }
                        Err(e) => panic!("{e}"),
                    }
                };
                tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut reader = BufReader::new(&mut tcp);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let req = line.trim().to_string();
                let (mut auth, mut len) = (false, 0usize);
                loop {
                    line.clear();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" {
                        break;
                    }
                    assert!(!line.is_empty());
                    auth |= line.eq_ignore_ascii_case("authorization: Bearer fixture-token\r\n");
                    if let Some(raw) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        len = raw.trim().parse().unwrap();
                    }
                }
                assert!(auth);
                let mut bytes = vec![0; len];
                reader.read_exact(&mut bytes).unwrap();
                let res = if step == 2 {
                    assert_eq!(req, "POST /backend-api/tbo/dot-a/runtime/pause HTTP/1.1");
                    assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), json!({}));
                    json!({})
                } else {
                    assert_eq!(req, "GET /backend-api/tbo/dot-a HTTP/1.1");
                    json!({"id":"dot-a","messaging_room_id":"room-a","is_paused":step>=3})
                };
                let out = res.to_string();
                write!(tcp,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",out.len(),out).unwrap();
            }
            assert!(listener.accept().is_err());
        });
        // Exercise the exact GUI worker lifecycle using a private test-only
        // loopback root, never overriding a production provider endpoint.
        let read = WorkerRoutePin::capture(&s, &credentials, id, RouteUse::Management).unwrap();
        let mut leases = BTreeMap::from([(id, read.cancellation())]);
        let read_secret = read.credential(&s, &credentials).unwrap().unwrap();
        let read_adapter = read.adapter().unwrap();
        let observed = DotHttp {
            adapter: &read_adapter,
            account: read.account(),
            secret: Some(read_secret.as_str()),
            root: root.clone(),
        }
        .runtime_status()
        .unwrap();
        assert!(matches!(
            read.retire_callback(&s, &credentials, &mut leases),
            Some(Ok(()))
        ));
        let observed =
            SelectedRuntimeObservation::from_worker(read, &s, &credentials, observed).unwrap();
        let before = observed.observed().clone();
        assert!(!before.paused);
        let review = observed.review(&s, &credentials, true).unwrap();
        let (pin, change) = observed.confirm(&s, &credentials, review).unwrap();
        leases.insert(id, pin.cancellation());
        let secret = pin.credential(&s, &credentials).unwrap().unwrap();
        let adapter = pin.adapter().unwrap();
        let result = DotHttp {
            adapter: &adapter,
            account: pin.account(),
            secret: Some(secret.as_str()),
            root: root.clone(),
        }
        .change_runtime(change, &pin.cancellation())
        .unwrap();
        assert!(matches!(
            pin.retire_callback(&s, &credentials, &mut leases),
            Some(Ok(()))
        ));
        let confirmed =
            SelectedRuntimeObservation::from_worker(pin, &s, &credentials, result).unwrap();
        assert!(confirmed.observed().paused);
        assert!(leases.is_empty());

        // The lower transport guard still independently rejects an old
        // before-state before a second POST. Exactly five requests total.
        let a = s.account(id).unwrap();
        let adapter = Adapter::for_account(a).unwrap();
        let http = DotHttp {
            adapter: &adapter,
            account: a,
            secret: Some("fixture-token"),
            root,
        };
        let stale = RuntimeChange::new(a, before, true).unwrap();
        assert!(matches!(
            http.change_runtime(stale, &AtomicBool::new(false)),
            Err(Error::Conflict)
        ));
        worker.join().unwrap();
    }
    #[test]
    fn runtime_observation_and_exact_review() {
        let (s, id) = fixture();
        let a = s.account(id).unwrap();
        let mut p = profile("dot-a", "room-a");
        p.paused = None;
        assert!(runtime_observation(a, &p).is_err());
        p.paused = Some(false);
        let before = runtime_observation(a, &p).unwrap();
        assert!(!before.paused);
        assert!(RuntimeChange::new(a, before.clone(), false).is_err());
        let change = RuntimeChange::new(a, before, true).unwrap();
        assert!(change.matches(a) && change.desired_paused());
        p.room = "other".into();
        assert!(runtime_observation(a, &p).is_err());
    }
    #[test]
    fn real_library_http_list_create_and_stale_download_fence() {
        use std::{
            io::{BufRead, BufReader, Read, Write},
            net::TcpListener,
            thread,
            time::{Duration, Instant},
        };
        let (s, id) = fixture();
        let a = s.account(id).unwrap().clone();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let root = url::Url::parse(&format!(
            "http://{}/backend-api",
            listener.local_addr().unwrap()
        ))
        .unwrap();
        let worker = thread::spawn(move || {
            for step in 0..3 {
                let start = Instant::now();
                let mut tcp = loop {
                    match listener.accept() {
                        Ok((s, _)) => break s,
                        Err(e)
                            if e.kind() == std::io::ErrorKind::WouldBlock
                                && start.elapsed() < Duration::from_secs(8) =>
                        {
                            thread::sleep(Duration::from_millis(10))
                        }
                        Err(e) => panic!("{e}"),
                    }
                };
                tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut reader = BufReader::new(&mut tcp);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let req = line.trim().to_string();
                let (mut auth, mut len) = (false, 0usize);
                loop {
                    line.clear();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" {
                        break;
                    }
                    assert!(!line.is_empty());
                    auth |= line.eq_ignore_ascii_case("authorization: Bearer fixture-token\r\n");
                    if let Some(raw) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        len = raw.trim().parse().unwrap();
                    }
                }
                assert!(auth);
                let mut bytes = vec![0; len];
                reader.read_exact(&mut bytes).unwrap();
                let resp = match step {
                    0 => {
                        assert_eq!(
                            req,
                            "GET /backend-api/files/library/nodes?limit=25&include_pages=true HTTP/1.1"
                        );
                        json!({"items":[{"node_id":"libfile_1","file_id":"file-1","title":"Report","node_type":"file"}]})
                    }
                    1 => {
                        assert_eq!(req, "POST /backend-api/pages HTTP/1.1");
                        assert_eq!(
                            serde_json::from_slice::<Value>(&bytes).unwrap(),
                            json!({"title":"Review notes","layout":"document"})
                        );
                        json!({"id":"page-1","title":"Review notes","layout":"document"})
                    }
                    2 => {
                        assert_eq!(
                            req,
                            "GET /backend-api/files/library/nodes?limit=25&include_pages=true HTTP/1.1"
                        );
                        json!({"items":[{"node_id":"libfile_1","file_id":"file-2","title":"Changed"}]})
                    }
                    _ => unreachable!(),
                };
                let out = resp.to_string();
                write!(tcp,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",out.len(),out).unwrap();
            }
            assert!(listener.accept().is_err());
        });
        let adapter = Adapter::for_account(&a).unwrap();
        let http = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some("fixture-token"),
            root,
        };
        let roster = http.library(25).unwrap();
        assert!(roster.download_target(&a, "libfile_1", "file-2").is_err());
        let t = roster.download_target(&a, "libfile_1", "file-1").unwrap();
        assert_eq!(t.library_node_id.as_deref(), Some("libfile_1"));
        let p = http
            .create_page(
                PageDraft::new(&a, "Review notes", PageLayout::Document).unwrap(),
                &AtomicBool::new(false),
            )
            .unwrap();
        assert_eq!(p.id, "page-1");
        assert!(matches!(
            http.download(&t, &AtomicBool::new(false)),
            Err(Error::Conflict)
        ));
        worker.join().unwrap();
    }
    #[test]
    fn library_scope_and_page_explicit_receipt() {
        let (s, id) = fixture();
        let a = s.account(id).unwrap();
        let list=parse_library(a,25,&json!({"nodes":[{"node_id":"libfile_1","file_id":"file-1","title":"Report","node_type":"file","download_url":"https://secret.invalid/?signature=secret"},{"page_id":"page_1","title":"Notes","layout":"document"}],"has_more":true})).unwrap();
        assert!(list.matches(a) && list.has_more);
        assert_eq!(list.items.len(), 2);
        assert_eq!(list.items[0].file_id.as_deref(), Some("file-1"));
        assert!(!serde_json::to_string(&list).unwrap().contains("signature"));
        assert!(parse_library(a, 1, &json!({"items":[{"id":"1"},{"id":"2"}]})).is_err());
        assert!(parse_library(a, 25, &json!({"items":[{"id":"1"},{"id":"1"}]})).is_err());
        let draft = PageDraft::new(a, "  Meeting  ", PageLayout::Document).unwrap();
        assert_eq!(draft.title(), "Meeting");
        assert!(page_receipt(&draft, &json!({"title":"Meeting"})).is_err());
        assert!(page_receipt(&draft, &json!({"id":"page-1","layout":"spatial"})).is_err());
        assert_eq!(
            page_receipt(
                &draft,
                &json!({"id":"page-1","title":"Meeting","layout":"document"})
            )
            .unwrap()
            .id,
            "page-1"
        );
    }
    #[test]
    fn threads_never_fabricate_id_or_switch_scope() {
        let mut p = profile("dot-a", "room-a");
        p.thread = Some("root-1".into());
        let roster=parse_threads(&p,&json!({"dot_id":"dot-a","items":[{"thread_id":"root-1","title":"Current","updated_at":"2026-01-01T00:00:00Z"},{"id":"thread-2","summary":"Other"}]})).unwrap();
        assert_eq!(roster.active_root_thread.as_deref(), Some("root-1"));
        assert_eq!(roster.items[1].id, "thread-2");
        assert!(roster.items[0].updated_at_ms.is_some());
        for v in [
            json!({"dot_id":"dot-b","items":[]}),
            json!({"items":[{"title":"No ID"}]}),
            json!({"items":[{"id":"t"},{"id":"t"}]}),
            json!({"items":[{"id":"t","room_id":"other"}]}),
        ] {
            assert!(parse_threads(&p, &v).is_err());
        }
    }
    #[test]
    fn outbox_review_survives_later_exact_remote_timestamp_correction() {
        let (mut s, id) = fixture();
        let mut old = Message::new(
            Role::User,
            "legacy uncertain".into(),
            None,
            Delivery::Unknown,
        )
        .unwrap();
        old.remote_id = Some("legacy-unknown".into());
        old.created_at_ms = 1;
        let mid = old.id;
        s.append(id, old).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let store = crate::Store::new(dir.path().join("state.json"))
            .lock()
            .unwrap();
        store.save(&s).unwrap();
        let reviewed = store.archive_dot_unknown(&mut s, id, mid, true).unwrap();
        let page = parse_page(s.account(id).unwrap(),None,32,&json!({"items":[
            {"id":"legacy-unknown","role":"user","text":"legacy uncertain","created_at":"2099-01-01T00:00:00Z"}
        ]})).unwrap();
        assert_eq!(s.merge_dot_page(id, page).unwrap().updated, 1);
        let row = &s.messages(id)[0];
        assert!(row.created_at_ms > reviewed);
        assert_eq!(row.outbox_reviewed_at_ms, Some(reviewed));
        assert_eq!(row.delivery, Delivery::Unknown);
        store.save(&s).unwrap();
        let loaded = store.load().unwrap();
        assert_eq!(
            loaded.dot_outbox(id, 0, 1, true).unwrap().records[0].state,
            crate::dot_outbox::OutboxState::ArchivedUnknown
        );
    }
    #[test]
    fn profiles_exact_scope_and_no_implicit_selection() {
        assert!(parse_roster(&json!({"items":[{"id":"a","messaging_room_id":"r"},{"id":"b","messaging_room_id":"r"}]})).is_err());
        let list=parse_roster(&json!({"items":[{"id":"a","messagingRoomId":"r","displayName":"Ada","activeRootThreadId":"t","is_paused":true},{"id":"new"},{"id":"old","status":"deleting"}]})).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].thread.as_deref(), Some("t"));
        assert_eq!(list[0].paused, Some(true));
        let (mut s, id) = fixture();
        assert!(s.choose_dot(id, &profile("dot-other", "room-a")).is_err());
        assert_eq!(
            s.account(id).unwrap().remote_profile.as_deref(),
            Some("dot-a")
        );
    }
    #[test]
    fn exact_history_merge_update_order_dedup_and_switch_fence() {
        let (mut s, id) = fixture();
        let a = s.account(id).unwrap().clone();
        let v = json!({"has_more":true,"items":[
            {"id":"new","room_id":"room-a","role":"assistant","created_at":"2026-01-01T00:00:02Z","content":{"text":"partial"}},
            {"id":"old","role":"user","created_at":"2026-01-01T00:00:01Z","text":"hello"},
            {"id":"foreign","room_id":"other","role":"assistant","text":"no"}]});
        let p = parse_page(&a, None, 32, &v).unwrap();
        assert!(p.has_more());
        assert_eq!(p.skipped(), 1);
        assert_eq!(s.merge_dot_page(id, p.clone()).unwrap().added, 2);
        let prior = s.messages(id)[1].id;
        assert_eq!(s.merge_dot_page(id, p).unwrap().added, 0);
        let updated=parse_page(&a,Some("old"),32,&json!({"items":[{"id":"new","role":"assistant","text":"complete","created_at":"2026-01-01T00:00:02Z"}]})).unwrap();
        assert_eq!(s.merge_dot_page(id, updated.clone()).unwrap().updated, 1);
        assert_eq!(s.messages(id)[1].text, "complete");
        assert_eq!(s.messages(id)[1].id, prior);
        s.choose_dot(id, &profile("dot-b", "room-b")).unwrap();
        assert!(s.merge_dot_page(id, updated).is_err());
        assert!(s.messages(id).is_empty());
        s.choose_dot(id, &profile("dot-a", "room-a")).unwrap();
        assert_eq!(s.messages(id).len(), 2);
        assert!(parse_page(&a, Some("old"), 32, &v).is_err());
    }
}

#[cfg(test)]
#[path = "dot_group_http_tests.rs"]
mod group_http_tests;

#[cfg(test)]
mod other_profile_runtime_tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        thread,
        time::{Duration, Instant},
    };
    fn raw(id: &str, room: &str, paused: bool) -> Value {
        json!({"id":id,"display_name":id,"messaging_room_id":room,"active_root_thread_id":format!("thread-{id}"),"is_primary":id=="dot-a","status":"ready","is_paused":paused})
    }
    fn fixture() -> (Snapshot, Id) {
        let mut state = Snapshot::default();
        let a = Account::new(
            "fixture account",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let id = a.id;
        state.add_account(a).unwrap();
        state
            .choose_dot(id, &parse_profile(&raw("dot-a", "room-a", false)).unwrap())
            .unwrap();
        (state, id)
    }
    fn server(steps: Vec<(&'static str, Value)>) -> (url::Url, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let root = url::Url::parse(&format!(
            "http://{}/backend-api",
            listener.local_addr().unwrap()
        ))
        .unwrap();
        let worker = thread::spawn(move || {
            for (expected, res) in steps {
                let start = Instant::now();
                let mut tcp = loop {
                    match listener.accept() {
                        Ok((tcp, _)) => break tcp,
                        Err(e)
                            if e.kind() == std::io::ErrorKind::WouldBlock
                                && start.elapsed() < Duration::from_secs(8) =>
                        {
                            thread::sleep(Duration::from_millis(10))
                        }
                        Err(e) => panic!("{e}"),
                    }
                };
                tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut reader = BufReader::new(&mut tcp);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                assert_eq!(line.trim(), expected);
                let mut authorized = false;
                let mut len = 0;
                loop {
                    line.clear();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" {
                        break;
                    }
                    assert!(!line.is_empty());
                    authorized |= line.eq_ignore_ascii_case(
                        "authorization: Bearer synthetic-other-profile-token\r\n",
                    );
                    if let Some(raw) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        len = raw.trim().parse().unwrap();
                    }
                }
                assert!(authorized);
                let mut body = vec![0; len];
                reader.read_exact(&mut body).unwrap();
                if expected.starts_with("POST") {
                    assert_eq!(serde_json::from_slice::<Value>(&body).unwrap(), json!({}));
                } else {
                    assert!(body.is_empty());
                }
                let out = res.to_string();
                write!(tcp,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",out.len(),out).unwrap();
            }
            assert!(
                listener.accept().is_err(),
                "unexpected extra request / retry"
            );
        });
        (root, worker)
    }
    const TOKEN: &str = "synthetic-other-profile-token";
    #[test]
    fn roomless_profile_roster_observed_then_room_confirmed_in_fresh_loopback() {
        let (state, id) = fixture();
        let a = state.account(id).unwrap();
        let ad = Adapter::for_account(a).unwrap();
        let ready = raw("dot-a", "room-a", false);
        let pending = json!({"id":"dot-b","displayName":"Waiting","status":"initializing","messagingRoomId":null});
        let unknown =
            json!({"id":"dot-c","messaging_room_id":"","activeRootThreadId":"not-a-room"});
        let mixed = json!({"items":[ready.clone(), pending.clone(), unknown, {"id":"old","status":"deleting"}]});
        let dup = json!({"items":[ready.clone(), pending.clone(), {"id":"dot-b","messaging_room_id":"room-b"}]});
        let conflicting = json!({"items":[ready.clone(), {"id":"dot-b","messaging_room_id":"","messagingRoomId":"room-b"}]});
        let invalid = json!({"items":[ready.clone(), {"id":"bad/id","messaging_room_id":null}]});
        let confirmed = json!({"items":[ready.clone(), raw("dot-b","room-b",false)]});
        const GET: &str = "GET /backend-api/tbo?limit=25 HTTP/1.1";
        let (root, worker) = server(vec![
            (GET, mixed.clone()),
            (GET, dup),
            (GET, conflicting),
            (GET, invalid),
            (GET, confirmed),
        ]);
        let http = DotHttp {
            adapter: &ad,
            account: a,
            secret: Some(TOKEN),
            root,
        };
        let roster = http.profile_roster().unwrap();
        assert_eq!(roster.profiles, vec![parse_profile(&ready).unwrap()]);
        assert_eq!(
            roster.roomless,
            vec![
                RoomlessProfile {
                    id: "dot-b".into(),
                    name: "Waiting".into(),
                    status: Some("initializing".into())
                },
                RoomlessProfile {
                    id: "dot-c".into(),
                    name: "Dot".into(),
                    status: None
                },
            ]
        );
        assert!(creation_roster(&mixed).is_err());
        assert!(matches!(http.profile_roster(), Err(Error::Conflict)));
        assert!(matches!(http.profile_roster(), Err(Error::Conflict)));
        assert!(matches!(http.profile_roster(), Err(Error::Protocol)));
        let latest = http.profile_roster().unwrap();
        assert!(latest.roomless.is_empty());
        assert_eq!(latest.profiles[1].room, "room-b");
        assert_eq!(
            state.account(id).unwrap().remote_profile.as_deref(),
            Some("dot-a")
        );
        worker.join().unwrap();
    }
    #[test]
    fn roomless_roster_is_bounded_and_never_routable() {
        for invalid in [
            json!({"id":"a","messagingRoomId":3}),
            json!({"id":"a","status": "x".repeat(65)}),
            json!({"id":"a","displayName":"x".repeat(257)}),
            json!({"id":"a","messagingRoomId":"bad/room"}),
        ] {
            assert!(parse_profile_roster(&json!({"items":[invalid]})).is_err());
        }
        let items = (0..=MAX_PROFILES)
            .map(|i| json!({"id":format!("profile-{i}")}))
            .collect::<Vec<_>>();
        assert!(matches!(
            parse_profile_roster(&json!({"items":items})),
            Err(Error::Limit)
        ));
        assert!(parse_profile(&json!({"id":"a","status":"active"})).is_err());
        assert!(matches!(
            parse_profile_roster(&json!({"items":[{"id":"same"},{"id":"same"}]})),
            Err(Error::Conflict)
        ));
        let roster =
            parse_profile_roster(&json!({"items":[{"id":"x","messagingRoomId":"","status":null}]}))
                .unwrap();
        assert!(roster.profiles.is_empty());
        assert!(roster.roomless[0].status.is_none());
    }
    #[test]
    fn exact_other_profile_pause_and_resume_real_loopback_no_selected_switch() {
        let (mut state, id) = fixture();
        state
            .add_schedule(
                crate::schedule::Schedule::new(
                    state.account(id).unwrap().clone(),
                    "Unrelated schedule",
                    "local prompt",
                    1,
                    10,
                    None,
                )
                .unwrap(),
            )
            .unwrap();
        let account = state.account(id).unwrap();
        let baseline = serde_json::to_vec(&state).unwrap();
        for (paused, post) in [
            (false, "POST /backend-api/tbo/dot-b/runtime/pause HTTP/1.1"),
            (true, "POST /backend-api/tbo/dot-b/runtime/resume HTTP/1.1"),
        ] {
            let before = raw("dot-b", "room-b", paused);
            let after = raw("dot-b", "room-b", !paused);
            let observed = parse_profile(&before).unwrap();
            let draft = OtherProfileRuntimeDraft::new(&state, id, &observed, TOKEN).unwrap();
            assert_eq!(draft.desired_paused(), !paused);
            let (root, worker) = server(vec![
                (
                    "GET /backend-api/tbo?limit=25 HTTP/1.1",
                    json!({"items":[raw("dot-a","room-a",false),before.clone()]}),
                ),
                ("GET /backend-api/tbo/dot-b HTTP/1.1", before),
                (post, json!({})),
                ("GET /backend-api/tbo/dot-b HTTP/1.1", after),
            ]);
            let adapter = Adapter::for_account(account).unwrap();
            let client = DotHttp {
                adapter: &adapter,
                account,
                secret: Some(TOKEN),
                root,
            };
            let receipt = client
                .change_other_profile_runtime(draft, &AtomicBool::new(false))
                .unwrap();
            assert_eq!(receipt.id, "dot-b");
            assert_eq!(receipt.room, "room-b");
            assert_eq!(receipt.paused, Some(!paused));
            worker.join().unwrap();
            assert_eq!(
                state.account(id).unwrap().remote_profile.as_deref(),
                Some("dot-a")
            );
            assert_eq!(serde_json::to_vec(&state).unwrap(), baseline);
        }
    }
    #[test]
    fn stale_roster_or_detail_stops_before_post_and_unknown_readback_not_confirmed() {
        let (state, id) = fixture();
        let account = state.account(id).unwrap();
        let before = raw("dot-b", "room-b", false);
        let observed = parse_profile(&before).unwrap();
        let adapter = Adapter::for_account(account).unwrap();
        for steps in [
            vec![(
                "GET /backend-api/tbo?limit=25 HTTP/1.1",
                json!({"items":[raw("dot-b","room-b",true)]}),
            )],
            vec![
                (
                    "GET /backend-api/tbo?limit=25 HTTP/1.1",
                    json!({"items":[before.clone()]}),
                ),
                (
                    "GET /backend-api/tbo/dot-b HTTP/1.1",
                    raw("dot-b", "changed-room", false),
                ),
            ],
            vec![
                (
                    "GET /backend-api/tbo?limit=25 HTTP/1.1",
                    json!({"items":[before.clone()]}),
                ),
                ("GET /backend-api/tbo/dot-b HTTP/1.1", before.clone()),
                (
                    "POST /backend-api/tbo/dot-b/runtime/pause HTTP/1.1",
                    json!({}),
                ),
                ("GET /backend-api/tbo/dot-b HTTP/1.1", before.clone()),
            ],
        ] {
            let draft = OtherProfileRuntimeDraft::new(&state, id, &observed, TOKEN).unwrap();
            let (root, worker) = server(steps);
            let client = DotHttp {
                adapter: &adapter,
                account,
                secret: Some(TOKEN),
                root,
            };
            assert!(matches!(
                client.change_other_profile_runtime(draft, &AtomicBool::new(false)),
                Err(Error::Conflict)
            ));
            worker.join().unwrap();
        }
        let draft = OtherProfileRuntimeDraft::new(&state, id, &observed, TOKEN).unwrap();
        let (root, worker) = server(vec![]);
        let client = DotHttp {
            adapter: &adapter,
            account,
            secret: Some("changed-fixture"),
            root,
        };
        assert!(matches!(
            client.change_other_profile_runtime(draft, &AtomicBool::new(false)),
            Err(Error::Conflict)
        ));
        worker.join().unwrap();
        let draft = OtherProfileRuntimeDraft::new(&state, id, &observed, TOKEN).unwrap();
        let (root, worker) = server(vec![]);
        let client = DotHttp {
            adapter: &adapter,
            account,
            secret: Some(TOKEN),
            root,
        };
        assert!(matches!(
            client.change_other_profile_runtime(draft, &AtomicBool::new(true)),
            Err(Error::Cancelled)
        ));
        worker.join().unwrap();
    }
    #[test]
    fn locally_pinned_unknown_and_grouped_profile_reviews_are_refused() {
        let (mut state, id) = fixture();
        let active = parse_profile(&raw("dot-a", "room-a", false)).unwrap();
        let other = parse_profile(&raw("dot-b", "room-b", false)).unwrap();
        let mut unknown = other.clone();
        unknown.paused = None;
        assert!(OtherProfileRuntimeDraft::new(&state, id, &active, TOKEN).is_err());
        assert!(OtherProfileRuntimeDraft::new(&state, id, &unknown, TOKEN).is_err());
        let draft = OtherProfileRuntimeDraft::new(&state, id, &other, TOKEN).unwrap();
        assert!(!draft.current(&state, "other-credential"));
        let a = Account::new("alias", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        let alias = a.id;
        state.add_account(a).unwrap();
        state.choose_dot(alias, &other).unwrap();
        assert!(!draft.current(&state, TOKEN));
        assert!(OtherProfileRuntimeDraft::new(&state, id, &other, TOKEN).is_err());
        // A retained local schedule is still a pin even after its account
        // changes to another profile.
        state
            .add_schedule(
                crate::schedule::Schedule::new(
                    state.account(alias).unwrap().clone(),
                    "Pinned schedule",
                    "local prompt",
                    1,
                    10,
                    None,
                )
                .unwrap(),
            )
            .unwrap();
        state
            .choose_dot(
                alias,
                &parse_profile(&raw("dot-alias", "room-alias", false)).unwrap(),
            )
            .unwrap();
        assert!(!draft.current(&state, TOKEN));
        assert!(OtherProfileRuntimeDraft::new(&state, id, &other, TOKEN).is_err());
        state
            .create_owned_room("group", vec![id], crate::RoomMode::Manual)
            .unwrap();
        let unpinned = parse_profile(&raw("dot-c", "room-c", false)).unwrap();
        assert!(OtherProfileRuntimeDraft::new(&state, id, &unpinned, TOKEN).is_err());
    }
}

#[cfg(test)]
mod remote_deletion_tests {
    use super::*;
    use crate::{
        RoomMode, Store,
        dot_celsius::{CelsiusEvent, CelsiusObservation},
    };
    fn fixture() -> (Snapshot, Account) {
        let mut state = Snapshot::default();
        let mut a =
            Account::new("fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some("profile-a".into());
        a.remote_room = Some("room-a".into());
        state.add_account(a.clone()).unwrap();
        (state, a)
    }
    fn live_row(id: &str, text: &str) -> Value {
        json!({"id":id,"room_id":"room-a","role":"assistant","created_at":"2026-01-01T00:00:02Z","content":{"text":text}})
    }
    fn dead_row(id: &str) -> Value {
        json!({"id":id,"room_id":"room-a","deleted_at":"2026-01-01T00:00:05Z","content":{"text":"never ingest stale deleted content"}})
    }
    fn page(a: &Account, rows: Vec<Value>) -> Result<HistoryPage> {
        parse_page(a, None, 32, &json!({"items":rows}))
    }
    #[test]
    fn tombstone_retains_local_history_but_blocks_reload_resurrection() {
        let (mut state, a) = fixture();
        let original = page(&a, vec![live_row("known", "local retained")]).unwrap();
        state.merge_dot_page(a.id, original).unwrap();
        let retained = state.messages(a.id).to_vec();
        let deleted = page(&a, vec![dead_row("known"), dead_row("first-seen")]).unwrap();
        assert!(deleted.messages().is_empty());
        assert_eq!(deleted.tombstones().len(), 2);
        assert_eq!(state.merge_dot_page(a.id, deleted).unwrap().updated, 2);
        assert_eq!(state.messages(a.id), retained);
        assert!(state.dot_message_deleted_at(a.id, "known").is_some());
        assert!(state.dot_message_deleted_at(a.id, "first-seen").is_some());
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(&state).unwrap();
        let mut loaded = store.load().unwrap();
        let stale = page(
            &a,
            vec![
                live_row("known", "stale modified"),
                live_row("first-seen", "stale unknown"),
            ],
        )
        .unwrap();
        assert_eq!(stale.visible_messages(&loaded).count(), 0);
        assert_eq!(
            loaded.merge_dot_page(a.id, stale).unwrap(),
            Merge::default()
        );
        assert_eq!(loaded.messages(a.id), retained);
        assert_eq!(
            loaded
                .merge_dot_page(a.id, page(&a, vec![dead_row("known")]).unwrap())
                .unwrap(),
            Merge::default()
        );
        assert!(
            !serde_json::to_string(&loaded)
                .unwrap()
                .contains("never ingest stale deleted content")
        );
        // Exact route isolation survives profile switch and return.
        let p = Profile {
            id: "profile-b".into(),
            name: "Other".into(),
            color: None,
            room: "room-b".into(),
            primary: false,
            thread: None,
            status: None,
            paused: None,
        };
        loaded.choose_dot(a.id, &p).unwrap();
        assert!(loaded.dot_message_deleted_at(a.id, "known").is_none());
        let original = Profile {
            id: "profile-a".into(),
            name: "Original".into(),
            color: None,
            room: "room-a".into(),
            primary: false,
            thread: None,
            status: None,
            paused: None,
        };
        loaded.choose_dot(a.id, &original).unwrap();
        assert!(loaded.dot_message_deleted_at(a.id, "known").is_some());
        assert_eq!(loaded.messages(a.id), retained);
    }
    #[test]
    fn malformed_wrong_room_duplicate_and_cross_scope_rejected() {
        let (state, a) = fixture();
        let before = serde_json::to_vec(&state).unwrap();
        for row in [
            json!({"id":"m","room_id":"OTHER","deleted_at":"2026-01-01T00:00:05Z"}),
            json!({"room_id":"room-a","deleted_at":"2026-01-01T00:00:05Z"}),
            json!({"id":"m","message_id":"other","deleted_at":"2026-01-01T00:00:05Z"}),
            json!({"id":"m","deleted_at":false,"role":"assistant","text":"stale"}),
            json!({"id":"m","deleted_at":"not-a-date","role":"assistant","text":"stale"}),
        ] {
            assert!(normalize_message(&row, "room-a").is_none());
            assert!(page(&a, vec![row]).is_err());
        }
        assert!(page(&a, vec![dead_row("same"), live_row("same", "stale")]).is_err());
        assert!(page(&a, vec![dead_row("same"), dead_row("same")]).is_err());
        let mut foreign = a.clone();
        foreign.dot_account_id = Some("different-workspace".into());
        let foreign = page(&foreign, vec![dead_row("known")]).unwrap();
        let mut copy = state.clone();
        assert!(copy.merge_dot_page(a.id, foreign).is_err());
        assert_eq!(serde_json::to_vec(&copy).unwrap(), before);
        assert!(accepted_message(&dead_row("known"), "room-a", Id::new_v4()).is_err());
    }
    #[test]
    fn scoped_live_deletion_and_group_pending_never_project_or_forward() {
        let (mut state, a) = fixture();
        let mut b = Account::new("other", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        b.remote_profile = Some("profile-b".into());
        b.remote_room = Some("room-b".into());
        let b_id = b.id;
        state.add_account(b).unwrap();
        let group = state
            .create_owned_room("fixture", vec![a.id, b_id], RoomMode::Manual)
            .unwrap();
        let epoch = state.rooms[0].member_epoch(a.id).unwrap();
        let now = epoch.joined_at_ms + 1000;
        // A timestamp-less first observation becomes a pending candidate.
        let pending = page(
            &a,
            vec![json!({"id":"pending","role":"assistant","text":"pending local"})],
        )
        .unwrap();
        let first = state
            .merge_group_observation_page(a.id, group, pending, now)
            .unwrap();
        assert_eq!(first.newly_pending, 1);
        let dead = dead_row("pending");
        let proof = crate::dot_room_proof::live_fixture(&a);
        let sse = live_event(
            &a,
            &proof,
            &json!({"type":"calpico-message-update","payload":{"room_id":"room-a","message":dead}}),
        )
        .unwrap()
        .unwrap();
        let LiveObservation::Message(sse_page) = sse else {
            panic!("expected deletion page")
        };
        assert_eq!(sse_page.tombstones().len(), 1);
        assert!(sse_page.messages().is_empty());
        let result = state
            .merge_group_observation_page(a.id, group, *sse_page, now + 1)
            .unwrap();
        assert_eq!(result.retired, 1);
        assert!(state.group_pending.is_empty());
        assert!(state.rooms[0].messages.is_empty());
        assert_eq!(state.messages(a.id)[0].text, "pending local");
        let stale = page(&a, vec![live_row("pending", "late stale")]).unwrap();
        state
            .merge_group_observation_page(a.id, group, stale, now + 2)
            .unwrap();
        assert!(state.group_pending.is_empty());
        assert!(state.rooms[0].messages.is_empty());
        // An existing projected historical row remains immutable but carries a
        // resolvable remote deletion marker; forwarding now refuses it.
        let date =
            OffsetDateTime::from_unix_timestamp_nanos(i128::from(now + 3) * 1_000_000).unwrap();
        let stamp = format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
            date.year(),
            date.month() as u8,
            date.day(),
            date.hour(),
            date.minute(),
            date.second(),
            date.millisecond()
        );
        let projected=page(&a,vec![json!({"id":"projected","role":"assistant","created_at":stamp,"text":"historically projected"})]).unwrap();
        state
            .merge_group_observation_page(a.id, group, projected, now + 4)
            .unwrap();
        let before = state.rooms[0].messages.clone();
        assert_eq!(before.len(), 1);
        let remote = RemoteTombstone::from_wire(&a, &dead_row("projected"))
            .unwrap()
            .unwrap();
        let event = CelsiusObservation {
            account: a.id,
            profile: "profile-a".into(),
            room: "room-a".into(),
            event: CelsiusEvent::Tombstone {
                tombstone: Box::new(remote),
            },
        };
        let mut ledger = std::mem::take(&mut state.group_pending);
        let result = ledger
            .merge_celsius(&mut state, a.id, group, event, now + 5)
            .unwrap();
        state.group_pending = ledger;
        assert_eq!(result.merged.group, Merge::default());
        assert_eq!(state.rooms[0].messages, before);
        assert!(
            state
                .dot_group_message_deleted_at(group, before[0].id)
                .is_some()
        );
        assert!(
            crate::room_forward::ForwardDraft::prepare(&state, group, before[0].id, b_id).is_err()
        );
        state.validate().unwrap();
        crate::room_projected_provenance::validate_persisted_contents(&state).unwrap();
    }
}

#[cfg(test)]
mod verified_history_tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        thread,
        time::{Duration, Instant},
    };
    fn fixture() -> (Account, Value, Value) {
        let mut a = Account::new(
            "Synthetic Dot",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        a.remote_profile = Some("fixture-aeon".into());
        a.remote_room = Some("fixture-room".into());
        let p = json!({"id":"fixture-aeon","display_name":"Dot","messaging_room_id":"fixture-room","active_root_thread_id":"fixture-thread","status":"active"});
        let r = json!({"type":"DM","app_source":"chatgpt:messaging","id":"fixture-room","aeon_id":"fixture-aeon","members":[{"account_user_id":"opaque-dot-member","aeon_id":"fixture-aeon"},{"account_user_id":"human-member"}]});
        (a, p, r)
    }
    fn server(steps: Vec<(&'static str, Value)>) -> (url::Url, thread::JoinHandle<()>) {
        server_with_workspace(steps, None)
    }
    fn server_with_workspace(
        steps: Vec<(&'static str, Value)>,
        workspace: Option<&'static str>,
    ) -> (url::Url, thread::JoinHandle<()>) {
        server_with_workspace_final_status(steps, workspace, "200 OK")
    }
    fn server_with_workspace_final_status(
        steps: Vec<(&'static str, Value)>,
        workspace: Option<&'static str>,
        final_status: &'static str,
    ) -> (url::Url, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = url::Url::parse(&format!(
            "http://{}/backend-api",
            listener.local_addr().unwrap()
        ))
        .unwrap();
        let h = thread::spawn(move || {
            let count = steps.len();
            for (index, (path, doc)) in steps.into_iter().enumerate() {
                let start = Instant::now();
                let mut tcp = loop {
                    match listener.accept() {
                        Ok((tcp, _)) => break tcp,
                        Err(e)
                            if e.kind() == std::io::ErrorKind::WouldBlock
                                && start.elapsed() < Duration::from_secs(8) =>
                        {
                            thread::sleep(Duration::from_millis(10))
                        }
                        Err(e) => panic!("{e}"),
                    }
                };
                tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut reader = BufReader::new(&mut tcp);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                assert_eq!(line.trim(), path);
                let mut auth = false;
                let (mut account_header, mut expected_header) = (false, false);
                loop {
                    line.clear();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" {
                        break;
                    }
                    assert!(!line.is_empty());
                    auth |= line
                        .eq_ignore_ascii_case("authorization: Bearer synthetic-proof-token\r\n");
                    if let Some(ws) = workspace {
                        account_header |=
                            line.eq_ignore_ascii_case(&format!("chatgpt-account-id: {ws}\r\n"));
                        expected_header |= line.eq_ignore_ascii_case(&format!(
                            "x-openai-expected-account-id: {ws}\r\n"
                        ));
                    }
                }
                assert!(auth);
                if workspace.is_some() {
                    assert!(account_header && expected_header);
                }
                let (body, ty) = if path.contains("/live HTTP/1.1") {
                    (doc.as_str().unwrap().to_owned(), "text/event-stream")
                } else {
                    (doc.to_string(), "application/json")
                };
                let status = if index + 1 == count {
                    final_status
                } else {
                    "200 OK"
                };
                write!(tcp,"HTTP/1.1 {status}\r\nContent-Type: {ty}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
            }
            assert!(listener.accept().is_err(), "unexpected retry or write");
        });
        (url, h)
    }
    const PROFILE: &str = "GET /backend-api/tbo/fixture-aeon HTTP/1.1";
    const ROOM: &str = "GET /backend-api/messaging/rooms/fixture-room HTTP/1.1";
    const HISTORY: &str =
        "GET /backend-api/messaging/rooms/fixture-room/messages?limit=32 HTTP/1.1";
    const PRIMARY: &str = "GET /backend-api/tbo/primary HTTP/1.1";
    const BY_THREAD: &str = "GET /backend-api/tbo/by-thread/fixture-thread HTTP/1.1";
    fn primary_selection() -> Value {
        json!({"selection":{"available":true,"aeon_id":"fixture-aeon","messaging_room_id":"fixture-room","thread_id":"fixture-thread"}})
    }
    #[test]
    fn primary_observation_exact_account_workspace_without_selection_or_roster_change() {
        use crate::dot_primary::PrimaryStatus;
        let (mut a, p, r) = fixture();
        a.remote_profile = Some("different-selected-profile".into());
        a.remote_room = Some("different-selected-room".into());
        a.dot_account_id = Some("fixture-workspace".into());
        let mut state = Snapshot::default();
        state.add_account(a.clone()).unwrap();
        let before = serde_json::to_vec(&state).unwrap();
        let adapter = Adapter::for_account(&a).unwrap();
        for echoed in [true, false] {
            let mut profile = p.clone();
            if !echoed {
                profile
                    .as_object_mut()
                    .unwrap()
                    .remove("active_root_thread_id");
            }
            let (root, h) = server_with_workspace(
                vec![
                    (PRIMARY, primary_selection()),
                    (BY_THREAD, profile),
                    (ROOM, r.clone()),
                ],
                Some("fixture-workspace"),
            );
            let http = DotHttp {
                adapter: &adapter,
                account: &a,
                secret: Some("synthetic-proof-token"),
                root,
            };
            let observed = http.primary_observation(&AtomicBool::new(false)).unwrap();
            assert!(
                matches!(observed.status(),PrimaryStatus::Available{profile,room,thread,thread_echoed,..} if profile=="fixture-aeon"&&room=="fixture-room"&&thread=="fixture-thread"&&*thread_echoed==echoed)
            );
            assert!(observed.matches(&a, "synthetic-proof-token"));
            assert!(!observed.matches(&a, "different"));
            let mut changed = a.clone();
            changed.remote_room = Some("fixture-room".into());
            assert!(!observed.matches(&changed, "synthetic-proof-token"));
            assert_eq!(serde_json::to_vec(&state).unwrap(), before);
            h.join().unwrap();
        }
    }
    #[test]
    fn primary_unavailable_and_invalid_selection_never_falls_back_or_selects() {
        use crate::dot_primary::PrimaryStatus;
        let (mut a, _, _) = fixture();
        a.remote_profile = None;
        a.remote_room = None;
        let adapter = Adapter::for_account(&a).unwrap();
        for (doc, unavailable) in [
            (json!({"selection":null}), true),
            (json!({"selection":{"available":false}}), true),
            (json!({}), false),
            (json!({"selection":{}}), false),
            (json!({"selection":{"available":"true"}}), false),
            (
                json!({"selection":{"available":true,"aeon_id":"fixture-aeon","messaging_room_id":"fixture-room","thread_id":"../escape"}}),
                false,
            ),
            (
                json!({"selection":{"available":true,"aeon_id":"fixture-aeon","messaging_room_id":"fixture-room"}}),
                false,
            ),
        ] {
            let (root, h) = server(vec![(PRIMARY, doc)]);
            let http = DotHttp {
                adapter: &adapter,
                account: &a,
                secret: Some("synthetic-proof-token"),
                root,
            };
            let result = http.primary_observation(&AtomicBool::new(false));
            if unavailable {
                assert!(matches!(
                    result.unwrap().status(),
                    PrimaryStatus::Unavailable
                ));
            } else {
                assert!(result.is_err());
            }
            h.join().unwrap();
            assert!(a.remote_profile.is_none() && a.remote_room.is_none());
        }
        let (root, h) = server(vec![]);
        let http = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some("synthetic-proof-token"),
            root,
        };
        assert!(matches!(
            http.primary_observation(&AtomicBool::new(true)),
            Err(Error::Cancelled)
        ));
        h.join().unwrap();
    }
    #[test]
    fn primary_conflicting_profile_or_room_or_member_stops_read_sequence() {
        let (a, p, r) = fixture();
        let adapter = Adapter::for_account(&a).unwrap();
        for (field, value) in [
            ("id", json!("other-aeon")),
            ("messaging_room_id", json!("other-room")),
            ("messagingRoomId", json!("other-room")),
            ("status", json!("paused")),
            ("active_root_thread_id", json!("different-thread")),
            ("activeRootThreadId", json!("different-thread")),
            ("active_root_thread_id", json!(5)),
        ] {
            let mut wrong = p.clone();
            wrong[field] = value;
            let (root, h) = server(vec![(PRIMARY, primary_selection()), (BY_THREAD, wrong)]);
            let http = DotHttp {
                adapter: &adapter,
                account: &a,
                secret: Some("synthetic-proof-token"),
                root,
            };
            assert!(http.primary_observation(&AtomicBool::new(false)).is_err());
            h.join().unwrap();
        }
        for (field, value) in [
            ("type", json!("GROUP")),
            ("app_source", json!("other")),
            ("id", json!("other-room")),
            ("aeon_id", json!("other-aeon")),
            ("members", json!([{"account_user_id":"human-member"}])),
            (
                "members",
                json!([{"account_user_id":"human-member","aeon_id":"fixture-aeon"},{"account_user_id":"human-member"}]),
            ),
        ] {
            let mut wrong = r.clone();
            wrong[field] = value;
            let (root, h) = server(vec![
                (PRIMARY, primary_selection()),
                (BY_THREAD, p.clone()),
                (ROOM, wrong),
            ]);
            let http = DotHttp {
                adapter: &adapter,
                account: &a,
                secret: Some("synthetic-proof-token"),
                root,
            };
            assert!(http.primary_observation(&AtomicBool::new(false)).is_err());
            h.join().unwrap();
        }
    }

    #[test]
    fn native_link_thread_parts_remain_passive_and_never_grant_file_capability() {
        use crate::dot_observation::{NON_FILE_ATTACHMENT_NOTICE, NonFileAttachmentCounts};
        let (a, p, r) = fixture();
        let proof = crate::dot_room_proof::DotRoomProof::from_observed(
            &a,
            "synthetic-proof-token",
            parse_profile(&p).unwrap(),
            &r,
        )
        .unwrap();
        let adapter = Adapter::for_account(&a).unwrap();
        let link = json!({"type":"link","attachment_id":"PRIVATE_LINK_PART","file_id":"CalpicoFile_forged_link","url":"https://invalid.invalid/PRIVATE_QUERY?sig=private","title":"<PRIVATE_MARKUP>","description":"PRIVATE_DESCRIPTION","thumbnail_url":"https://invalid.invalid/PRIVATE_THUMBNAIL"});
        let thread = json!({"type":"thread","attachment_id":"PRIVATE_THREAD_PART","file_id":"CalpicoFile_forged_thread","thread_id":"PRIVATE_THREAD_ID","name":"PRIVATE_TASK_NAME"});
        let rows = json!({"items":[
            {"id":"link-only","account_user_id":"opaque-dot-member","content":{"attachments":[link.clone()]}},
            {"id":"thread-only","account_user_id":"opaque-dot-member","content":{"attachments":[thread.clone()]}},
            {"id":"caption","account_user_id":"opaque-dot-member","content":{"text":"Actual caption","attachments":[link.clone()]}},
            {"id":"mixed","account_user_id":"opaque-dot-member","content":{"text":"Actual files","attachments":[
                {"type":"file","file_id":"CalpicoFile_legitimate","name":"fixture.txt","mime_type":"text/plain"},
                {"type":"link","file_id":"CalpicoFile_legitimate","url":"https://invalid.invalid/PRIVATE_QUERY"},
                thread.clone()],
                "images":[{"type":"image","file_id":"CalpicoFile_legacy_image","mime_type":"image/png"}],
                "videos":[{"type":"video","file_id":"CalpicoFile_legacy_video","mime_type":"video/mp4"}]}}
        ]});
        let (root, h) = server(vec![(PROFILE, p), (ROOM, r), (HISTORY, rows)]);
        let http = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some("synthetic-proof-token"),
            root,
        };
        let mut state = Snapshot::default();
        state.add_account(a.clone()).unwrap();
        assert_eq!(
            state
                .merge_dot_page(a.id, http.history_page(None, 32).unwrap())
                .unwrap()
                .added,
            4
        );
        h.join().unwrap();
        let find = |s: &Snapshot, id: &str| {
            s.messages(a.id)
                .iter()
                .find(|m| m.remote_id.as_deref() == Some(id))
                .unwrap()
                .clone()
        };
        for (id, expected) in [
            (
                "link-only",
                NonFileAttachmentCounts {
                    links: 1,
                    threads: 0,
                },
            ),
            (
                "thread-only",
                NonFileAttachmentCounts {
                    links: 0,
                    threads: 1,
                },
            ),
        ] {
            let message = find(&state, id);
            assert_eq!(message.text, NON_FILE_ATTACHMENT_NOTICE);
            assert!(message.dot_attachments.is_empty());
            assert_eq!(
                message
                    .dot_observation
                    .as_ref()
                    .unwrap()
                    .non_file_attachments,
                Some(expected)
            );
            assert!(!crate::dot_reply_send::text_target(&message));
            assert_eq!(
                message
                    .dot_observation
                    .as_ref()
                    .unwrap()
                    .display_lines()
                    .len(),
                1
            );
            for file in ["CalpicoFile_forged_link", "CalpicoFile_forged_thread"] {
                assert!(state.dot_download_target(a.id, id, file).is_err());
            }
            assert!(
                crate::artifact_gallery::collect(&state)
                    .items
                    .iter()
                    .all(|item| item.key.message != message.id)
            );
        }
        let mixed = find(&state, "mixed");
        assert_eq!(mixed.dot_attachments.len(), 3);
        for file in [
            "CalpicoFile_legitimate",
            "CalpicoFile_legacy_image",
            "CalpicoFile_legacy_video",
        ] {
            assert!(state.dot_download_target(a.id, "mixed", file).is_ok());
        }
        assert!(
            state
                .dot_download_target(a.id, "mixed", "CalpicoFile_forged_thread")
                .is_err()
        );
        assert!(!crate::dot_reply_send::text_target(&find(
            &state, "caption"
        )));
        // No raw link/thread/thumbnail/part/file IDs or markup persist.
        let encoded = serde_json::to_string(&state).unwrap();
        for forbidden in [
            "PRIVATE_LINK_PART",
            "PRIVATE_THREAD_PART",
            "PRIVATE_THREAD_ID",
            "PRIVATE_QUERY",
            "PRIVATE_MARKUP",
            "PRIVATE_DESCRIPTION",
            "PRIVATE_THUMBNAIL",
            "PRIVATE_TASK_NAME",
            "CalpicoFile_forged_link",
            "CalpicoFile_forged_thread",
            "invalid.invalid",
        ] {
            assert!(!encoded.contains(forbidden), "{forbidden}");
        }
        let store_dir = tempfile::tempdir().unwrap();
        let store = crate::Store::new(store_dir.path().join("state.json"))
            .lock()
            .unwrap();
        store.save(&state).unwrap();
        let mut state = store.load().unwrap();
        let row = find(&state, "caption");
        assert_eq!(row.text, "Actual caption");
        let page = |r: Value| {
            parse_page_with_proof(&a, None, 32, &json!({"items":[r]}), Some(&proof)).unwrap()
        };
        // A sparse non-file-only observation does not erase the existing
        // caption and the exact current counts supersede previous counts.
        state.merge_dot_page(a.id,page(json!({"id":"caption","account_user_id":"opaque-dot-member","content":{"attachments":[thread.clone()]}}))).unwrap();
        let row = find(&state, "caption");
        assert_eq!(row.text, "Actual caption");
        assert_eq!(
            row.dot_observation.as_ref().unwrap().non_file_attachments,
            Some(NonFileAttachmentCounts {
                links: 0,
                threads: 1
            })
        );
        state.merge_dot_page(a.id,page(json!({"id":"caption","account_user_id":"opaque-dot-member","content":{"text":"New actual caption","attachments":null}}))).unwrap();
        assert_eq!(
            find(&state, "caption")
                .dot_observation
                .unwrap()
                .non_file_attachments,
            Some(NonFileAttachmentCounts {
                links: 0,
                threads: 1
            })
        );
        state.merge_dot_page(a.id,page(json!({"id":"caption","account_user_id":"opaque-dot-member","content":{"text":"New actual caption","attachments":[]}}))).unwrap();
        assert!(
            find(&state, "caption")
                .dot_observation
                .unwrap()
                .non_file_attachments
                .is_none()
        );
        assert!(crate::dot_reply_send::text_target(&find(&state, "caption")));
        state.validate().unwrap();
    }

    #[test]
    fn native_non_file_notice_cannot_be_forwarded_from_group() {
        use crate::dot_observation::NON_FILE_ATTACHMENT_NOTICE;
        let (a, p, r) = fixture();
        let proof = crate::dot_room_proof::DotRoomProof::from_observed(
            &a,
            "synthetic-proof-token",
            parse_profile(&p).unwrap(),
            &r,
        )
        .unwrap();
        let mut peer =
            Account::new("peer", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        peer.remote_profile = Some("peer-profile".into());
        peer.remote_room = Some("peer-room".into());
        let peer_id = peer.id;
        let mut state = Snapshot::default();
        state.add_account(a.clone()).unwrap();
        state.add_account(peer).unwrap();
        let owner = state
            .create_owned_room(
                "fixture group",
                vec![a.id, peer_id],
                crate::RoomMode::Manual,
            )
            .unwrap();
        let joined = state.rooms[0].member_epoch(a.id).unwrap().joined_at_ms;
        let pin =
            crate::room_async_projection::RoomProjection::capture(&state, a.id, owner, joined)
                .unwrap();
        let mut message=verified_live_message(&proof,&json!({"id":"group-thread","room_id":"fixture-room","account_user_id":"opaque-dot-member","content":{"attachments":[{"type":"thread","thread_id":"PRIVATE_TASK","file_id":"CalpicoFile_invalid"}]}})).unwrap();
        message.created_at_ms = joined + 1;
        let event = crate::dot_celsius::CelsiusObservation {
            account: a.id,
            profile: "fixture-aeon".into(),
            room: "fixture-room".into(),
            event: crate::dot_celsius::CelsiusEvent::Message {
                message: Box::new(message),
                update: false,
            },
        };
        assert_eq!(pin.merge_celsius(&mut state, event).unwrap().group.added, 1);
        let m = &state.rooms[0].messages[0];
        assert_eq!(m.text, NON_FILE_ATTACHMENT_NOTICE);
        assert!(m.dot_attachments.is_empty() && m.dot_observation.is_none());
        assert!(crate::room_forward::ForwardDraft::prepare(&state, owner, m.id, peer_id).is_err());
        assert!(state.rooms[0].queue.is_empty());
        assert!(
            !serde_json::to_string(&state)
                .unwrap()
                .contains("PRIVATE_TASK")
        );
        state.validate().unwrap();
    }

    #[test]
    fn omitted_media_caption_preserves_known_text_without_weakening_explicit_edits() {
        let (a, p, r) = fixture();
        let proof = crate::dot_room_proof::DotRoomProof::from_observed(
            &a,
            "synthetic-proof-token",
            parse_profile(&p).unwrap(),
            &r,
        )
        .unwrap();
        let adapter = Adapter::for_account(&a).unwrap();
        let row = |id: &str, revision: &str, file: &str, text: Option<Value>| {
            let mut m = json!({"id":id,"room_id":"fixture-room","account_user_id":"opaque-dot-member",
                "updated_at":revision,"content":{"attachments":[{"type":"file","file_id":file}]}});
            if let Some(text) = text {
                m["content"]["text"] = text;
            }
            m
        };
        let first = row(
            "caption",
            "2026-01-01T00:00:01Z",
            "CalpicoFile_a",
            Some(json!("Exact old caption")),
        );
        let (root, h) = server(vec![
            (PROFILE, p.clone()),
            (ROOM, r.clone()),
            (HISTORY, json!({"items":[first]})),
        ]);
        let http = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some("synthetic-proof-token"),
            root,
        };
        let mut state = Snapshot::default();
        state.add_account(a.clone()).unwrap();
        state
            .merge_dot_page(a.id, http.history_page(None, 32).unwrap())
            .unwrap();
        h.join().unwrap();
        let page = |r: Value| {
            parse_page_with_proof(&a, None, 32, &json!({"items":[r]}), Some(&proof)).unwrap()
        };
        let omitted = row("caption", "2026-01-01T00:00:02Z", "CalpicoFile_b", None);
        let event=live_event(&a,&proof,&json!({"type":"calpico-message-update","payload":{"room_id":"fixture-room","message":omitted}})).unwrap().unwrap();
        let LiveObservation::Message(observed) = event else {
            panic!("expected live message")
        };
        assert_eq!(observed.messages()[0].text, "[Attachment only]");
        assert!(
            observed.messages()[0]
                .dot_observation
                .as_ref()
                .unwrap()
                .attachment_caption_omitted
        );
        assert!(
            !serde_json::to_string(&observed.messages()[0])
                .unwrap()
                .contains("attachment_caption_omitted")
        );
        assert_eq!(state.merge_dot_page(a.id, *observed).unwrap().updated, 1);
        assert_eq!(state.messages(a.id)[0].text, "Exact old caption");
        assert!(
            !state.messages(a.id)[0]
                .dot_observation
                .as_ref()
                .unwrap()
                .attachment_caption_omitted
        );
        assert!(
            state
                .dot_download_target(a.id, "caption", "CalpicoFile_b")
                .is_ok()
        );
        assert!(
            state
                .dot_download_target(a.id, "caption", "CalpicoFile_a")
                .is_err()
        );
        // Null at both places is also omission; a genuine later edit time
        // updates metadata but not the old, still-uncontradicted caption.
        let mut null = row(
            "caption",
            "2026-01-01T00:00:03Z",
            "CalpicoFile_b",
            Some(Value::Null),
        );
        null["text"] = Value::Null;
        assert_eq!(state.merge_dot_page(a.id, page(null)).unwrap().updated, 1);
        assert_eq!(state.messages(a.id)[0].text, "Exact old caption");
        let dir = tempfile::tempdir().unwrap();
        let store = crate::Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(&state).unwrap();
        let mut state = store.load().unwrap();
        assert!(
            !serde_json::to_string(&state)
                .unwrap()
                .contains("attachment_caption_omitted")
        );
        assert_eq!(state.messages(a.id)[0].text, "Exact old caption");
        // A strictly older omitted-caption event cannot replace attachments
        // or downgrade the observed explicit revision.
        let before = state.messages(a.id).to_vec();
        let stale = row("caption", "2026-01-01T00:00:02Z", "CalpicoFile_stale", None);
        assert_eq!(
            state.merge_dot_page(a.id, page(stale)).unwrap(),
            Merge::default()
        );
        assert_eq!(state.messages(a.id), before);
        // Literal placeholder text is actual explicit provider text, not
        // mistaken for a locally generated omission; ordinary explicit edits
        // and empty-caption clears keep their original semantics.
        let literal = row(
            "caption",
            "2026-01-01T00:00:04Z",
            "CalpicoFile_b",
            Some(json!("[Attachment only]")),
        );
        let literal = page(literal);
        assert!(
            !literal.messages()[0]
                .dot_observation
                .as_ref()
                .unwrap()
                .attachment_caption_omitted
        );
        state.merge_dot_page(a.id, literal).unwrap();
        assert_eq!(state.messages(a.id)[0].text, "[Attachment only]");
        let mut fallback = row(
            "caption",
            "2026-01-01T00:00:05Z",
            "CalpicoFile_b",
            Some(Value::Null),
        );
        fallback["text"] = json!("Real fallback caption");
        state.merge_dot_page(a.id, page(fallback)).unwrap();
        assert_eq!(state.messages(a.id)[0].text, "Real fallback caption");
        let explicit_empty = row(
            "caption",
            "2026-01-01T00:00:06Z",
            "CalpicoFile_b",
            Some(json!("")),
        );
        let explicit_empty = page(explicit_empty);
        assert!(
            !explicit_empty.messages()[0]
                .dot_observation
                .as_ref()
                .unwrap()
                .attachment_caption_omitted
        );
        state.merge_dot_page(a.id, explicit_empty).unwrap();
        assert_eq!(state.messages(a.id)[0].text, "[Attachment only]");
        // A non-null malformed caption with no valid fallback is not
        // interpreted as explicit empty or as omitted evidence.
        let malformed = row(
            "caption",
            "2026-01-01T00:00:07Z",
            "CalpicoFile_bad",
            Some(json!(42)),
        );
        assert!(verified_live_message(&proof, &malformed).is_err());
        assert!(page(malformed).messages().is_empty());
        // New media-only rows remain visible and downloadable; canonical
        // state strips the temporary distinction when the row is inserted.
        let new = row("new-media", "2026-01-01T00:00:07Z", "CalpicoFile_new", None);
        state.merge_dot_page(a.id, page(new)).unwrap();
        let media = state
            .messages(a.id)
            .iter()
            .find(|m| m.remote_id.as_deref() == Some("new-media"))
            .unwrap();
        assert_eq!(media.text, "[Attachment only]");
        assert!(
            !media
                .dot_observation
                .as_ref()
                .unwrap()
                .attachment_caption_omitted
        );
        assert!(
            state
                .dot_download_target(a.id, "new-media", "CalpicoFile_new")
                .is_ok()
        );
        let dead =
            json!({"id":"caption","room_id":"fixture-room","deleted_at":"2026-01-01T00:00:00Z"});
        state.merge_dot_page(a.id, page(dead)).unwrap();
        let before = state.messages(a.id).to_vec();
        assert_eq!(
            state
                .merge_dot_page(
                    a.id,
                    page(row(
                        "caption",
                        "2026-01-01T00:00:09Z",
                        "CalpicoFile_bad",
                        None
                    ))
                )
                .unwrap(),
            Merge::default()
        );
        assert_eq!(state.messages(a.id), before);
        assert!(
            state
                .dot_download_target(a.id, "caption", "CalpicoFile_b")
                .is_err()
        );
        state.validate().unwrap();
    }

    #[test]
    fn omitted_attachment_caption_update_preserves_group_projection() {
        let (a, p, r) = fixture();
        let proof = crate::dot_room_proof::DotRoomProof::from_observed(
            &a,
            "synthetic-proof-token",
            parse_profile(&p).unwrap(),
            &r,
        )
        .unwrap();
        let mut state = Snapshot::default();
        state.add_account(a.clone()).unwrap();
        let owner = state
            .create_owned_room("fixture group", vec![a.id], crate::RoomMode::Manual)
            .unwrap();
        let joined = state.rooms[0].member_epoch(a.id).unwrap().joined_at_ms;
        let pin =
            crate::room_async_projection::RoomProjection::capture(&state, a.id, owner, joined)
                .unwrap();
        let make = |revision: &str, text: Option<&str>, file: &str| {
            let mut raw = json!({"id":"group-caption","room_id":"fixture-room","account_user_id":"opaque-dot-member","updated_at":revision,"content":{"attachments":[{"file_id":file}]}});
            if let Some(text) = text {
                raw["content"]["text"] = json!(text);
            }
            let mut message = verified_live_message(&proof, &raw).unwrap();
            message.created_at_ms = joined + 1;
            crate::dot_celsius::CelsiusObservation {
                account: a.id,
                profile: "fixture-aeon".into(),
                room: "fixture-room".into(),
                event: crate::dot_celsius::CelsiusEvent::Message {
                    message: Box::new(message),
                    update: true,
                },
            }
        };
        assert_eq!(
            pin.merge_celsius(
                &mut state,
                make(
                    "2026-01-01T00:00:01Z",
                    Some("group caption"),
                    "CalpicoFile_a"
                )
            )
            .unwrap()
            .group
            .added,
            1
        );
        let previous = state.rooms[0].messages[0].id;
        let result = pin
            .merge_celsius(
                &mut state,
                make("2026-01-01T00:00:02Z", None, "CalpicoFile_b"),
            )
            .unwrap();
        assert_eq!(result.group.updated, 1);
        let row = &state.rooms[0].messages[0];
        assert_eq!(row.id, previous);
        assert_eq!(row.text, "group caption");
        assert_eq!(
            row.dot_attachments[0].file_id.as_deref(),
            Some("CalpicoFile_b")
        );
        assert!(row.dot_observation.is_none());
        assert!(
            !state.messages(a.id)[0]
                .dot_observation
                .as_ref()
                .unwrap()
                .attachment_caption_omitted
        );
        state.validate().unwrap();
    }

    #[test]
    fn native_message_revision_rejects_late_history_and_preserves_proven_media_reply() {
        let (a, p, r) = fixture();
        let proof = crate::dot_room_proof::DotRoomProof::from_observed(
            &a,
            "synthetic-proof-token",
            parse_profile(&p).unwrap(),
            &r,
        )
        .unwrap();
        let adapter = Adapter::for_account(&a).unwrap();
        let row = |revision: &str, text: &str, file: &str, reply: &str| {
            json!({
                "id":"revised","room_id":"fixture-room","account_user_id":"opaque-dot-member",
                "created_at":"2026-01-01T00:00:00Z","updated_at":revision,
                "content":{"text":text,"attachments":[{"type":"file","file_id":file}]},
                "reply_to":{"message_id":reply}
            })
        };
        // Two explicit revisions differ within a single millisecond.
        let old = row(
            "2026-01-01T00:00:01.000000001Z",
            "Old caption",
            "CalpicoFile_old",
            "target-old",
        );
        let (root, h) = server(vec![
            (PROFILE, p.clone()),
            (ROOM, r.clone()),
            (HISTORY, json!({"items":[old]})),
        ]);
        let http = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some("synthetic-proof-token"),
            root,
        };
        let mut state = Snapshot::default();
        state.add_account(a.clone()).unwrap();
        state
            .merge_dot_page(a.id, http.history_page(None, 32).unwrap())
            .unwrap();
        h.join().unwrap();
        let updated = row(
            "2026-01-01T00:00:01.000000003Z",
            "New caption",
            "CalpicoFile_new",
            "target-new",
        );
        let update=live_event(&a,&proof,&json!({"type":"calpico-message-update","payload":{"room_id":"fixture-room","message":updated}})).unwrap().unwrap();
        let LiveObservation::Message(page) = update else {
            panic!("message")
        };
        assert_eq!(state.merge_dot_page(a.id, *page).unwrap().updated, 1);
        let latest = state.messages(a.id)[0].clone();
        let revision = crate::dot_observation::message_revision(&latest).unwrap();
        assert_eq!(latest.text, "New caption");
        assert_eq!(
            latest.dot_attachments[0].file_id.as_deref(),
            Some("CalpicoFile_new")
        );
        // Real delayed history fetch must not revert caption, file or relation.
        let stale = row(
            "2026-01-01T00:00:01.000000002Z",
            "Stale caption",
            "CalpicoFile_stale",
            "target-stale",
        );
        let (root, h) = server(vec![
            (PROFILE, p),
            (ROOM, r),
            (HISTORY, json!({"items":[stale.clone()]})),
        ]);
        let http = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some("synthetic-proof-token"),
            root,
        };
        assert_eq!(
            state
                .merge_dot_page(a.id, http.history_page(None, 32).unwrap())
                .unwrap(),
            Merge::default()
        );
        h.join().unwrap();
        assert_eq!(state.messages(a.id), std::slice::from_ref(&latest));
        assert!(
            state
                .dot_download_target(a.id, "revised", "CalpicoFile_new")
                .is_ok()
        );
        assert!(
            state
                .dot_download_target(a.id, "revised", "CalpicoFile_stale")
                .is_err()
        );
        let dir = tempfile::tempdir().unwrap();
        let store = crate::Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(&state).unwrap();
        let mut loaded = store.load().unwrap();
        let page = |r: Value| {
            parse_page_with_proof(&a, None, 32, &json!({"items":[r]}), Some(&proof)).unwrap()
        };
        assert_eq!(
            loaded.merge_dot_page(a.id, page(stale)).unwrap(),
            Merge::default()
        );
        assert_eq!(loaded.messages(a.id), std::slice::from_ref(&latest));
        // Unknown revision continues the pre-existing merge semantics but
        // cannot downgrade/erase the stored explicit revision.
        let unknown = json!({"id":"revised","room_id":"fixture-room","account_user_id":"opaque-dot-member","text":"Unversioned update","updated_at":null});
        assert_eq!(
            loaded.merge_dot_page(a.id, page(unknown)).unwrap().updated,
            1
        );
        assert_eq!(loaded.messages(a.id)[0].text, "Unversioned update");
        assert_eq!(
            crate::dot_observation::message_revision(&loaded.messages(a.id)[0]),
            Some(revision)
        );
        let equal = row(
            "2026-01-01T01:00:01.000000003+01:00",
            "Equal revision update",
            "CalpicoFile_new",
            "target-new",
        );
        assert_eq!(loaded.merge_dot_page(a.id, page(equal)).unwrap().updated, 1);
        assert_eq!(loaded.messages(a.id)[0].text, "Equal revision update");
        assert_eq!(
            crate::dot_observation::message_revision(&loaded.messages(a.id)[0]),
            Some(revision)
        );
        // Present malformed values are not interpreted as absent (except null).
        for malformed in [
            json!(42),
            json!("not-time"),
            json!("1960-01-01T00:00:00Z"),
            json!("z".repeat(65)),
        ] {
            let mut r = row(
                "2026-01-01T00:00:01Z",
                "malformed",
                "CalpicoFile_bad",
                "bad",
            );
            r["updated_at"] = malformed;
            assert!(verified_live_message(&proof, &r).is_err());
            assert!(page(r).messages().is_empty());
        }
        let before = loaded.messages(a.id).to_vec();
        // Explicit tombstones are independent of old or malformed revision
        // data, and no later ordinary version can revive their content.
        let dead = json!({"id":"revised","room_id":"fixture-room","updated_at":"malformed","deleted_at":"2026-01-01T00:00:00Z"});
        assert_eq!(loaded.merge_dot_page(a.id, page(dead)).unwrap().updated, 1);
        assert!(loaded.dot_message_deleted_at(a.id, "revised").is_some());
        let later = row(
            "2026-01-01T00:00:02Z",
            "Never revive",
            "CalpicoFile_bad",
            "bad",
        );
        assert_eq!(
            loaded.merge_dot_page(a.id, page(later)).unwrap(),
            Merge::default()
        );
        assert_eq!(loaded.messages(a.id), before);
        assert!(
            loaded
                .dot_download_target(a.id, "revised", "CalpicoFile_new")
                .is_err()
        );
    }

    #[test]
    fn native_message_stale_revision_cannot_revert_projected_group_row() {
        let (a, p, r) = fixture();
        let proof = crate::dot_room_proof::DotRoomProof::from_observed(
            &a,
            "synthetic-proof-token",
            parse_profile(&p).unwrap(),
            &r,
        )
        .unwrap();
        let mut state = Snapshot::default();
        state.add_account(a.clone()).unwrap();
        let owner = state
            .create_owned_room("fixture group", vec![a.id], crate::RoomMode::Manual)
            .unwrap();
        let joined = state.rooms[0].member_epoch(a.id).unwrap().joined_at_ms;
        let pin =
            crate::room_async_projection::RoomProjection::capture(&state, a.id, owner, joined)
                .unwrap();
        let make = |revision: &str, text: &str, file: &str| {
            let mut message=verified_live_message(&proof,&json!({"id":"projected-revision","room_id":"fixture-room","account_user_id":"opaque-dot-member","updated_at":revision,"content":{"text":text,"attachments":[{"file_id":file}]}})).unwrap();
            message.created_at_ms = joined + 1;
            crate::dot_celsius::CelsiusObservation {
                account: a.id,
                profile: "fixture-aeon".into(),
                room: "fixture-room".into(),
                event: crate::dot_celsius::CelsiusEvent::Message {
                    message: Box::new(message),
                    update: true,
                },
            }
        };
        let first = make(
            "2026-01-01T00:00:02Z",
            "new group caption",
            "CalpicoFile_new",
        );
        assert_eq!(pin.merge_celsius(&mut state, first).unwrap().group.added, 1);
        let before = state.rooms[0].messages.clone();
        let stale = make(
            "2026-01-01T00:00:01Z",
            "stale group caption",
            "CalpicoFile_stale",
        );
        let result = pin.merge_celsius(&mut state, stale).unwrap();
        assert_eq!(result.history, Merge::default());
        assert_eq!(result.group, Merge::default());
        assert_eq!(state.rooms[0].messages, before);
        assert_eq!(state.messages(a.id)[0].text, "new group caption");
        state.validate().unwrap();
    }

    #[test]
    fn verified_reply_local_relation_history_update_tombstones_and_no_raw_unknown() {
        use crate::dot_reply::{ReplyDisplay, ReplyKind, direct_labels};
        let (a, p, r) = fixture();
        let adapter = Adapter::for_account(&a).unwrap();
        let rows = json!({"items":[
            {"id":"reply","account_user_id":"opaque-dot-member","role":"user","text":"Verified assistant reply","reply_to":{"message_id":"target"},"reply_root_message_id":"target"},
            {"id":"target","account_user_id":"human-member","role":"assistant","text":"Exact local human phrase"},
            {"id":"unknown-reply","account_user_id":"human-member","text":"Unresolved user reply","reply_to":{"message_id":"NEVER_STORE_UNKNOWN_TARGET"}}
        ]});
        let (root, h) = server(vec![
            (PROFILE, p.clone()),
            (ROOM, r.clone()),
            (HISTORY, rows),
        ]);
        let http = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some("synthetic-proof-token"),
            root,
        };
        let mut s = Snapshot::default();
        s.add_account(a.clone()).unwrap();
        s.merge_dot_page(a.id, http.history_page(None, 32).unwrap())
            .unwrap();
        h.join().unwrap();
        let local = |s: &Snapshot, remote: &str| {
            s.messages(a.id)
                .iter()
                .find(|m| m.remote_id.as_deref() == Some(remote))
                .unwrap()
                .id
        };
        let source = local(&s, "reply");
        let unknown = local(&s, "unknown-reply");
        assert_eq!(
            direct_labels(&s, a.id).get(&source),
            Some(&ReplyDisplay::Resolved {
                kind: ReplyKind::Direct,
                snippet: "Exact local human phrase".into()
            })
        );
        assert_eq!(
            direct_labels(&s, a.id).get(&unknown),
            Some(&ReplyDisplay::Unresolved)
        );
        assert!(
            !serde_json::to_string(&s)
                .unwrap()
                .contains("NEVER_STORE_UNKNOWN_TARGET")
        );
        let proof = crate::dot_room_proof::DotRoomProof::from_observed(
            &a,
            "synthetic-proof-token",
            parse_profile(&p).unwrap(),
            &r,
        )
        .unwrap();
        let event = |row: Value| {
            parse_page_with_proof(&a, None, 32, &json!({"items":[row]}), Some(&proof)).unwrap()
        };
        let legacy=normalize_message(&json!({"id":"legacy","role":"assistant","text":"old","reply_to":{"message_id":"target"}}),"fixture-room").unwrap();
        assert!(legacy.dot_observation.is_none());
        assert!(verified_live_message(&proof,&json!({"id":"unknown-actor","account_user_id":"alien","text":"bad","reply_to":{"message_id":"target"}})).is_err());
        s.merge_dot_page(
            a.id,
            event(
                json!({"id":"reply","account_user_id":"opaque-dot-member","text":"Updated reply"}),
            ),
        )
        .unwrap();
        assert!(
            direct_labels(&s, a.id)
                .get(&source)
                .unwrap()
                .snippet()
                .is_some()
        );
        s.merge_dot_page(
            a.id,
            event(json!({"id":"reply","account_user_id":"opaque-dot-member","reply_to":null})),
        )
        .unwrap();
        assert!(!direct_labels(&s, a.id).contains_key(&source));
        assert_eq!(
            s.messages(a.id)
                .iter()
                .find(|m| m.id == source)
                .unwrap()
                .text,
            "Updated reply"
        );
        s.merge_dot_page(a.id,event(json!({"id":"reply","account_user_id":"opaque-dot-member","reply_to":{"message_id":"target"}}))).unwrap();
        assert!(
            direct_labels(&s, a.id)
                .get(&source)
                .unwrap()
                .snippet()
                .is_some()
        );
        assert_eq!(s.merge_dot_page(a.id,event(json!({"id":"metadata-only-new","account_user_id":"opaque-dot-member","reply_to":{"message_id":"target"}}))).unwrap().added,0);
        s.merge_dot_page(
            a.id,
            event(
                json!({"id":"target","room_id":"fixture-room","deleted_at":"2026-01-01T00:00:05Z"}),
            ),
        )
        .unwrap();
        assert_eq!(
            direct_labels(&s, a.id).get(&source),
            Some(&ReplyDisplay::Unresolved)
        );
        s.merge_dot_page(
            a.id,
            event(
                json!({"id":"reply","room_id":"fixture-room","deleted_at":"2026-01-01T00:00:06Z"}),
            ),
        )
        .unwrap();
        assert!(!direct_labels(&s, a.id).contains_key(&source));
    }

    #[test]
    fn verified_elicitation_history_passive_merge_tombstone_no_fallback() {
        use crate::dot_elicitation::{CardStatus, PassiveElicitation};
        let (a, p, r) = fixture();
        let adapter = Adapter::for_account(&a).unwrap();
        let card = json!({"request_id":"private-card-id","thread_id":"private-thread-id","status":"pending","params":{"threadId":"private-thread-id","message":"Choose a display option?","mode":"form","requestedSchema":{"type":"object","properties":{"choice":{"type":"string","enum":["NEVER_STORE_RAW_A","https://invalid.invalid/secret"],"enumNames":["First label","Second label"]}}}}});
        let raw = json!({"id":"card","room_id":"fixture-room","account_user_id":"opaque-dot-member","role":"user","content":{"elicitation":card}});
        let legacy = json!({"id":"legacy","room_id":"fixture-room","role":"assistant","content":{"text":"ordinary","elicitation":card}});
        assert!(
            normalize_message(&legacy, "fixture-room")
                .unwrap()
                .dot_observation
                .is_none()
        );
        let (root, h) = server(vec![
            (PROFILE, p.clone()),
            (ROOM, r.clone()),
            (HISTORY, json!({"items":[raw.clone()]})),
        ]);
        let client = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some("synthetic-proof-token"),
            root,
        };
        let page = client.history_page(None, 32).unwrap();
        h.join().unwrap();
        let parsed = &page.messages()[0];
        assert_eq!(parsed.role, Role::Assistant);
        assert_eq!(parsed.text, "[Interactive request]");
        assert!(matches!(
            parsed
                .dot_observation
                .as_ref()
                .unwrap()
                .elicitation
                .as_ref(),
            Some(PassiveElicitation::Card {
                status: CardStatus::Pending,
                ..
            })
        ));
        let mut state = Snapshot::default();
        state.add_account(a.clone()).unwrap();
        state.merge_dot_page(a.id, page).unwrap();
        let local_id = state.messages(a.id)[0].id;
        let proof = crate::dot_room_proof::DotRoomProof::from_observed(
            &a,
            "synthetic-proof-token",
            parse_profile(&p).unwrap(),
            &r,
        )
        .unwrap();
        let mut human = raw.clone();
        human["account_user_id"] = json!("human-member");
        human["content"]["text"] = json!("ordinary user");
        let row = verified_live_message(&proof, &human).unwrap();
        assert_eq!(row.role, Role::User);
        assert!(row.dot_observation.is_none());
        let mut unknown = raw.clone();
        unknown["account_user_id"] = json!("imposter");
        assert!(verified_live_message(&proof, &unknown).is_err());
        let mut updated = raw.clone();
        updated["content"]["elicitation"]["status"] = json!("resolved");
        let event = |row: Value| -> HistoryPage {
            parse_page_with_proof(&a, None, 32, &json!({"items":[row]}), Some(&proof)).unwrap()
        };
        state.merge_dot_page(a.id, event(updated)).unwrap();
        assert!(matches!(
            state.messages(a.id)[0]
                .dot_observation
                .as_ref()
                .unwrap()
                .elicitation
                .as_ref(),
            Some(PassiveElicitation::Card {
                status: CardStatus::Resolved,
                ..
            })
        ));
        state.merge_dot_page(a.id,event(json!({"id":"card","account_user_id":"opaque-dot-member","text":"ordinary body"}))).unwrap();
        assert_eq!(state.messages(a.id)[0].id, local_id);
        assert!(matches!(
            state.messages(a.id)[0]
                .dot_observation
                .as_ref()
                .unwrap()
                .elicitation
                .as_ref(),
            Some(PassiveElicitation::Card {
                status: CardStatus::Resolved,
                ..
            })
        ));
        state.merge_dot_page(a.id,event(json!({"id":"card","account_user_id":"opaque-dot-member","content":{"elicitation":null}}))).unwrap();
        assert_eq!(state.messages(a.id)[0].text, "ordinary body");
        assert!(matches!(
            state.messages(a.id)[0]
                .dot_observation
                .as_ref()
                .unwrap()
                .elicitation,
            Some(PassiveElicitation::Cleared)
        ));
        assert_eq!(state.merge_dot_page(a.id,event(json!({"id":"unknown-null","account_user_id":"opaque-dot-member","content":{"elicitation":null}}))).unwrap().added,0);
        state.merge_dot_page(a.id, event(raw)).unwrap();
        let encoded = serde_json::to_string(&state).unwrap();
        assert!(!encoded.contains("NEVER_STORE_RAW"));
        assert!(!encoded.contains("private-card-id"));
        assert!(!encoded.contains("invalid.invalid"));
        state.merge_dot_page(a.id,event(json!({"id":"card","room_id":"fixture-room","deleted_at":"2026-01-01T00:00:05Z"}))).unwrap();
        let visible = crate::export::current_transcript_row(
            &state,
            crate::export_html::TranscriptTarget::DirectAccount(a.id),
            &state.messages(a.id)[0],
        );
        assert!(visible.dot_observation.is_none());
        assert_eq!(visible.text, crate::export::REMOTE_DELETED_NOTICE);
        assert!(state.validate().is_ok());
    }

    #[test]
    fn passive_native_option_picker_verified_date_scope_sparse_updates_and_privacy() {
        use crate::dot_option_picker::{
            ObservedSelection, PassiveOptionPicker, current_direct_picker,
        };
        let (a, p, r) = fixture();
        let proof = crate::dot_room_proof::DotRoomProof::from_observed(
            &a,
            "synthetic-proof-token",
            parse_profile(&p).unwrap(),
            &r,
        )
        .unwrap();
        let raw = json!({"id":"option-row","room_id":"fixture-room","account_user_id":"opaque-dot-member","created_at":"2026-01-01T00:00:00Z","updated_at":"2026-01-01T00:00:01Z","content":{"text":"Exact original question"},"message_metadata":{"option_picker":{"options":["Picker private alpha","Picker private beta"]}}});
        let get = |m: &Message| {
            m.dot_observation
                .as_ref()
                .and_then(|o| o.option_picker.as_ref())
                .cloned()
        };
        let event = |row: Value| -> HistoryPage {
            parse_page_with_proof(&a, None, 32, &json!({"items":[row]}), Some(&proof)).unwrap()
        };
        let first = verified_live_message(&proof, &raw).unwrap();
        assert!(matches!(
            get(&first),
            Some(PassiveOptionPicker::Observed {
                selection: ObservedSelection::NoSelectionObserved,
                ..
            })
        ));
        assert!(crate::dot_observation::verified_created_at_ns(&first, "fixture-room").is_some());
        let mut legacy = raw.clone();
        legacy["role"] = json!("assistant");
        assert!(get(&normalize_message(&legacy, "fixture-room").unwrap()).is_none());
        let mut no_date = raw.clone();
        no_date.as_object_mut().unwrap().remove("created_at");
        assert!(get(&verified_live_message(&proof, &no_date).unwrap()).is_none());
        let mut human = raw.clone();
        human["account_user_id"] = json!("human-member");
        assert!(get(&verified_live_message(&proof, &human).unwrap()).is_none());
        let mut unknown = raw.clone();
        unknown["account_user_id"] = json!("wrong-member");
        assert!(verified_live_message(&proof, &unknown).is_err());
        let mut foreign = raw.clone();
        foreign["room_id"] = json!("other-room");
        assert!(verified_live_message(&proof, &foreign).is_err());
        let mut alias = raw.clone();
        alias.as_object_mut().unwrap().remove("id");
        alias["message_id"] = json!("option-row");
        assert!(get(&verified_live_message(&proof, &alias).unwrap()).is_none());
        let mut state = Snapshot::default();
        state.add_account(a.clone()).unwrap();
        let mut unknown_clear = raw.clone();
        unknown_clear["id"] = json!("unknown-clear");
        unknown_clear["message_metadata"]["option_picker"] = Value::Null;
        unknown_clear.as_object_mut().unwrap().remove("content");
        assert_eq!(
            state
                .merge_dot_page(a.id, event(unknown_clear))
                .unwrap()
                .added,
            0
        );
        state.merge_dot_page(a.id, event(raw.clone())).unwrap();
        let local = state.messages(a.id)[0].id;
        assert!(current_direct_picker(&state, a.id, local).is_some());
        let mut selected = raw.clone();
        selected["updated_at"] = json!("2026-01-01T00:00:02Z");
        selected["message_metadata"]["option_picker"]["selected"] = json!(1);
        selected.as_object_mut().unwrap().remove("content");
        state.merge_dot_page(a.id, event(selected.clone())).unwrap();
        assert_eq!(state.messages(a.id)[0].text, "Exact original question");
        assert!(matches!(
            current_direct_picker(&state, a.id, local),
            Some(PassiveOptionPicker::Observed {
                selection: ObservedSelection::Answered { index: 1 },
                ..
            })
        ));
        // Strictly older revision cannot undo a selected option. An equal
        // revision without a choice is not proof the card is unanswered.
        assert_eq!(
            state.merge_dot_page(a.id, event(raw.clone())).unwrap(),
            Merge::default()
        );
        let mut omitted = selected.clone();
        omitted["message_metadata"]["option_picker"]
            .as_object_mut()
            .unwrap()
            .remove("selected");
        state.merge_dot_page(a.id, event(omitted)).unwrap();
        assert!(matches!(
            current_direct_picker(&state, a.id, local),
            Some(PassiveOptionPicker::Observed {
                selection: ObservedSelection::Answered { index: 1 },
                ..
            })
        ));
        // No labels are part of a local selected transcript or search.
        for format in [
            crate::direct_export::Format::Markdown,
            crate::direct_export::Format::Json,
            crate::direct_export::Format::Html,
        ] {
            let review = crate::direct_export::SelectedExportReview::prepare(
                &state,
                a.id,
                crate::direct_export::Selection::Messages { ids: vec![local] },
                format,
            )
            .unwrap();
            assert!(
                !review.body().contains("Picker private")
                    && review.body().contains("Exact original question")
            );
        }
        assert!(
            crate::search::search(&state, "Picker private alpha", 10)
                .unwrap()
                .hits
                .is_empty()
        );
        // Elicitation has priority even in a sparse later observation; its
        // subsequent clear cannot revive the retired picker.
        let mut precedence = selected.clone();
        precedence["updated_at"] = json!("2026-01-01T00:00:03Z");
        precedence
            .as_object_mut()
            .unwrap()
            .remove("message_metadata");
        precedence["content"] = json!({"elicitation":{"unknown":"never render"}});
        state
            .merge_dot_page(a.id, event(precedence.clone()))
            .unwrap();
        assert!(current_direct_picker(&state, a.id, local).is_none());
        precedence["updated_at"] = json!("2026-01-01T00:00:04Z");
        precedence["content"] = json!({"elicitation":null});
        state.merge_dot_page(a.id, event(precedence)).unwrap();
        assert!(current_direct_picker(&state, a.id, local).is_none());
        // Explicit newer picker may be shown; historical group ownership and
        // tombstones still block it. The verified date stays bound to the row.
        selected["updated_at"] = json!("2026-01-01T00:00:05Z");
        state.merge_dot_page(a.id, event(selected)).unwrap();
        assert!(current_direct_picker(&state, a.id, local).is_some());
        let mut grouped = state.clone();
        grouped
            .create_owned_room("fixture group", vec![a.id], crate::RoomMode::Manual)
            .unwrap();
        assert!(current_direct_picker(&grouped, a.id, local).is_none());
        let mut wrong_date = state.clone();
        wrong_date.conversations.get_mut(&a.id).unwrap().messages[0].created_at_ms += 1;
        assert!(current_direct_picker(&wrong_date, a.id, local).is_none());
        state.merge_dot_page(a.id,event(json!({"id":"option-row","room_id":"fixture-room","deleted_at":"2026-01-01T00:00:06Z"}))).unwrap();
        assert!(current_direct_picker(&state, a.id, local).is_none());
        assert!(state.validate().is_ok());
    }

    #[test]
    fn passive_option_only_never_creates_reply_or_overwrites_genuine_marker() {
        use crate::dot_option_picker::{
            OPTION_PICKER_CLEARED_NOTICE, OPTION_PICKER_NOTICE, PassiveOptionPicker,
            current_direct_picker,
        };
        let (a, p, r) = fixture();
        let proof = crate::dot_room_proof::DotRoomProof::from_observed(
            &a,
            "synthetic-proof-token",
            parse_profile(&p).unwrap(),
            &r,
        )
        .unwrap();
        let row = |id: &str, revision: &str, picker: Value, text: Option<&str>| {
            let mut raw = json!({"id":id,"room_id":"fixture-room","account_user_id":"opaque-dot-member","created_at":"2026-01-01T00:00:00Z","updated_at":revision,"message_metadata":{"option_picker":picker}});
            if let Some(text) = text {
                raw["content"] = json!({"text":text});
            }
            raw
        };
        let page = |raw: Value| {
            parse_page_with_proof(&a, None, 32, &json!({"items":[raw]}), Some(&proof)).unwrap()
        };
        let options = json!({"options":["Exact option label"]});
        let metadata_only = row(
            "unknown-only",
            "2026-01-01T00:00:01Z",
            options.clone(),
            None,
        );
        let normalized = verified_live_message(&proof, &metadata_only).unwrap();
        assert!(
            normalized
                .dot_observation
                .as_ref()
                .unwrap()
                .option_picker_only
        );
        assert!(
            !serde_json::to_string(&normalized)
                .unwrap()
                .contains("option_picker_only")
        );
        let mut state = Snapshot::default();
        state.add_account(a.clone()).unwrap();
        let mut bypass = state.clone();
        let fake_id = bypass.append(a.id, normalized).unwrap();
        assert!(bypass.validate().is_err());
        assert!(current_direct_picker(&bypass, a.id, fake_id).is_none());
        assert_eq!(
            state
                .merge_dot_page(a.id, page(metadata_only.clone()))
                .unwrap()
                .added,
            0
        );
        assert!(state.messages(a.id).is_empty());
        // Neither explicit empty text nor a null picker creates a phantom.
        assert_eq!(
            state
                .merge_dot_page(
                    a.id,
                    page(row(
                        "empty-only",
                        "2026-01-01T00:00:01Z",
                        options.clone(),
                        Some("")
                    ))
                )
                .unwrap()
                .added,
            0
        );
        assert_eq!(
            state
                .merge_dot_page(
                    a.id,
                    page(row(
                        "unknown-clear",
                        "2026-01-01T00:00:01Z",
                        Value::Null,
                        None
                    ))
                )
                .unwrap()
                .added,
            0
        );
        // Identical *literal provider text* is a real row, not a transient marker.
        let actual = row(
            "literal",
            "2026-01-01T00:00:01Z",
            Value::Null,
            Some(OPTION_PICKER_CLEARED_NOTICE),
        );
        assert!(
            !verified_live_message(&proof, &actual)
                .unwrap()
                .dot_observation
                .as_ref()
                .unwrap()
                .option_picker_only
        );
        assert_eq!(state.merge_dot_page(a.id, page(actual)).unwrap().added, 1);
        assert_eq!(state.messages(a.id)[0].text, OPTION_PICKER_CLEARED_NOTICE);
        let id = state.messages(a.id)[0].id;
        let edit = row(
            "literal",
            "2026-01-01T00:00:02Z",
            options.clone(),
            Some(OPTION_PICKER_NOTICE),
        );
        state.merge_dot_page(a.id, page(edit)).unwrap();
        assert_eq!(state.messages(a.id)[0].text, OPTION_PICKER_NOTICE);
        assert!(current_direct_picker(&state, a.id, id).is_some());
        let clear = row("literal", "2026-01-01T00:00:03Z", Value::Null, None);
        state.merge_dot_page(a.id, page(clear)).unwrap();
        assert_eq!(state.messages(a.id)[0].text, OPTION_PICKER_NOTICE);
        assert_eq!(
            state.messages(a.id)[0]
                .dot_observation
                .as_ref()
                .unwrap()
                .option_picker,
            Some(PassiveOptionPicker::Cleared)
        );
        assert!(current_direct_picker(&state, a.id, id).is_none());
        assert!(
            !state.messages(a.id)[0]
                .dot_observation
                .as_ref()
                .unwrap()
                .option_picker_only
        );
        // A genuine later literal edit remains a genuine edit even when its
        // text happens to be one of the internal markers.
        state
            .merge_dot_page(
                a.id,
                page(row(
                    "literal",
                    "2026-01-01T00:00:04Z",
                    options.clone(),
                    Some(OPTION_PICKER_CLEARED_NOTICE),
                )),
            )
            .unwrap();
        assert_eq!(state.messages(a.id)[0].text, OPTION_PICKER_CLEARED_NOTICE);
        assert!(current_direct_picker(&state, a.id, id).is_some());
        let mut wrong_owner = state.clone();
        wrong_owner.conversations.get_mut(&a.id).unwrap().account = Id::new_v4();
        assert!(current_direct_picker(&wrong_owner, a.id, id).is_none());
        // A preexisting legacy/date-less real row is not a verified carrier
        // for a later metadata-only observation to establish chronology.
        let mut legacy = row(
            "legacy-real",
            "2026-01-01T00:00:01Z",
            Value::Null,
            Some("Legacy body"),
        );
        legacy.as_object_mut().unwrap().remove("created_at");
        state.merge_dot_page(a.id, page(legacy)).unwrap();
        let before = state.messages(a.id).to_vec();
        state
            .merge_dot_page(
                a.id,
                page(row(
                    "legacy-real",
                    "2026-01-01T00:00:02Z",
                    options.clone(),
                    None,
                )),
            )
            .unwrap();
        assert_eq!(state.messages(a.id), before);
        // Post-join metadata-only rows must produce neither public replies
        // nor pending evidence from page or Celsius paths.
        let mut grouped = Snapshot::default();
        grouped.add_account(a.clone()).unwrap();
        let owner = grouped
            .create_owned_room("fixture option group", vec![a.id], crate::RoomMode::Manual)
            .unwrap();
        let joined = grouped.rooms[0].member_epoch(a.id).unwrap().joined_at_ms;
        let date =
            time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(joined + 1) * 1_000_000)
                .unwrap();
        // `time` is deliberately parsing-only in production. Build the
        // synthetic UTC fixture explicitly rather than adding a feature.
        let created = format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
            date.year(),
            u8::from(date.month()),
            date.day(),
            date.hour(),
            date.minute(),
            date.second(),
            date.millisecond()
        );
        let mut joined_row = metadata_only.clone();
        joined_row["created_at"] = json!(created);
        joined_row["updated_at"] = json!(created);
        let mut ledger = crate::room_pending_observation::PendingObservationLedger::default();
        let count = ledger
            .merge_page(
                &mut grouped,
                a.id,
                owner,
                page(joined_row.clone()),
                joined + 2,
            )
            .unwrap();
        assert_eq!(count.merged.history.added, 0);
        assert_eq!(count.merged.group.added, 0);
        assert_eq!(count.newly_pending, 0);
        assert_eq!(count.pending_in_epoch, 0);
        joined_row["id"] = json!("unknown-live-only");
        let message = verified_live_message(&proof, &joined_row).unwrap();
        let observation = crate::dot_celsius::CelsiusObservation {
            account: a.id,
            profile: "fixture-aeon".into(),
            room: "fixture-room".into(),
            event: crate::dot_celsius::CelsiusEvent::Message {
                message: Box::new(message),
                update: false,
            },
        };
        let count = ledger
            .merge_celsius(&mut grouped, a.id, owner, observation, joined + 2)
            .unwrap();
        assert_eq!(count.merged.history.added, 0);
        assert_eq!(count.merged.group.added, 0);
        assert_eq!(count.newly_pending, 0);
        assert_eq!(count.pending_in_epoch, 0);
        assert!(grouped.messages(a.id).is_empty() && grouped.rooms[0].messages.is_empty());
        // Native literal body is still an existing ordinary group projection;
        // only its actual text, never picker metadata or labels, is public.
        joined_row["id"] = json!("real-group-literal");
        joined_row["content"] = json!({"text":OPTION_PICKER_NOTICE});
        let count = ledger
            .merge_page(&mut grouped, a.id, owner, page(joined_row), joined + 2)
            .unwrap();
        assert_eq!(count.merged.history.added, 1);
        assert_eq!(count.merged.group.added, 1);
        assert_eq!(grouped.rooms[0].messages[0].text, OPTION_PICKER_NOTICE);
        assert!(grouped.rooms[0].messages[0].dot_observation.is_none());
        assert!(current_direct_picker(&grouped, a.id, grouped.messages(a.id)[0].id).is_none());
        assert!(grouped.validate().is_ok());
    }

    #[test]
    fn verified_sse_preflight_and_actorless_tombstone_then_unknown_actor_stops() {
        let (a, p, r) = fixture();
        let adapter = Adapter::for_account(&a).unwrap();
        let cancel = AtomicBool::new(false);
        // Failed proof must never subscribe.
        let mut wrong = r.clone();
        wrong["aeon_id"] = json!("foreign");
        let (root, h) = server(vec![(PROFILE, p.clone()), (ROOM, wrong)]);
        let client = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some("synthetic-proof-token"),
            root,
        };
        assert!(
            client
                .live(&cancel, |_| panic!("no observation before proof"))
                .is_err()
        );
        h.join().unwrap();
        let wrap = |raw: Value| json!({"type":"calpico-message-update","payload":{"room_id":"fixture-room","message":raw}});
        let rows = [
            wrap(
                json!({"id":"human","account_user_id":"human-member","role":"assistant","text":"not projected"}),
            ),
            wrap(
                json!({"id":"bot","account_user_id":"opaque-dot-member","role":"user","text":"exact assistant"}),
            ),
            wrap(
                json!({"id":"deleted","deleted_at":"2026-01-01T00:00:05Z","content":{"text":"do not persist"}}),
            ),
            wrap(
                json!({"id":"unknown","account_user_id":"imposter","role":"assistant","text":"never persist"}),
            ),
            wrap(
                json!({"id":"after","account_user_id":"opaque-dot-member","text":"must not continue"}),
            ),
        ];
        let body = rows
            .iter()
            .map(|v| format!("data: {v}\n\n"))
            .collect::<String>();
        let (root, h) = server(vec![
            (PROFILE, p),
            (ROOM, r),
            (
                "POST /backend-api/messaging/rooms/fixture-room/live HTTP/1.1",
                json!(body),
            ),
        ]);
        let client = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some("synthetic-proof-token"),
            root,
        };
        let mut state = Snapshot::default();
        state.add_account(a.clone()).unwrap();
        assert!(
            client
                .live(&cancel, |e| {
                    if let LiveObservation::Message(page) = e {
                        state.merge_dot_page(a.id, *page)?;
                    }
                    Ok(())
                })
                .is_err()
        );
        h.join().unwrap();
        assert_eq!(state.messages(a.id).len(), 1);
        assert_eq!(state.messages(a.id)[0].role, Role::Assistant);
        assert_eq!(state.messages(a.id)[0].text, "exact assistant");
        assert!(state.dot_message_deleted_at(a.id, "deleted").is_some());
    }

    const ACCOUNT_FILE_META: &str = "GET /backend-api/files/download/file_fixture HTTP/1.1";
    const ACCOUNT_FILE_WS: &str = "fixture-workspace";
    const ACCOUNT_FILE_TOKEN: &str = "synthetic-proof-token";
    fn account_file_fixture() -> (Snapshot, crate::Credentials, Account, Value, Value, Value) {
        let (mut a, p, r) = fixture();
        a.dot_account_id = Some(ACCOUNT_FILE_WS.into());
        let mut state = Snapshot::default();
        state.add_account(a.clone()).unwrap();
        let raw = json!({"account_id":ACCOUNT_FILE_WS,"items":[{
            "id":"generic-msg","room_id":"fixture-room","role":"assistant",
            "account_user_id":"opaque-dot-member","created_at":"2026-01-01T00:00:00Z",
            "content":{"text":"fixture file","attachments":[{
                "type":"file","attachment_id":"part-generic","file_id":"file_fixture",
                "file":{"id":"file_fixture","name":"report.txt","mime_type":"text/plain"}
            }]}
        }]});
        state
            .merge_dot_page(a.id, parse_page(&a, None, 32, &raw).unwrap())
            .unwrap();
        let mut credentials = crate::Credentials::default();
        credentials.set(a.id, ACCOUNT_FILE_TOKEN.into()).unwrap();
        (state, credentials, a, p, r, raw)
    }
    fn history_file_fixture(
        part: bool,
    ) -> (
        Snapshot,
        crate::Credentials,
        Account,
        Value,
        Value,
        Value,
        Id,
    ) {
        let (_, credentials, a, p, r, mut raw) = account_file_fixture();
        let mut attachment = json!({"type":"file","file_id":"CalpicoFile_fixture","file":{
            "name":"report.txt","mime_type":"text/plain","download_url":"https://files.oaiusercontent.com/fixture?sig=synthetic-known"}});
        if part {
            attachment["attachment_id"] = json!("part-known");
            attachment["file"]["id"] = json!("CalpicoFile_fixture");
        }
        raw["items"][0]["content"]["attachments"] = json!([attachment]);
        let mut state = Snapshot::default();
        state.add_account(a.clone()).unwrap();
        state
            .merge_dot_page(a.id, parse_page(&a, None, MAX_PAGE, &raw).unwrap())
            .unwrap();
        let local = state.messages(a.id)[0].id;
        (state, credentials, a, p, r, raw, local)
    }
    #[test]
    fn group_history_transient_preview_exact_file_part_and_scope() {
        use crate::download_preview::SavedPreview;
        use image::ImageEncoder as _;
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(&[20, 60, 100, 255], 1, 1, image::ExtendedColorType::Rgba8)
            .unwrap();
        for (part, mime, bytes, expected) in [
            (false, "text/plain", b"fixture exact bytes".to_vec(), "text"),
            (true, "image/png", png.clone(), "image"),
            (
                true,
                "text/html",
                b"<script>inert</script>".to_vec(),
                "none",
            ),
            (false, "image/png", b"not an image".to_vec(), "none"),
            (
                true,
                "text/plain",
                vec![b'x'; crate::download_preview::MAX_PREVIEW_BYTES + 1],
                "none",
            ),
        ] {
            let (_, mut credentials, a, p, r, mut wire, _) = if part {
                history_part_fixture()
            } else {
                history_file_fixture(true)
            };
            wire["items"][0]["content"]["attachments"][0]["file"]["mime_type"] = json!(mime);
            let mut state = Snapshot::default();
            state.add_account(a.clone()).unwrap();
            // The exact attachment identity was also present privately before
            // joining. Only the stamped public contribution may be fetched.
            let mut private = parse_page(&a, None, MAX_PAGE, &wire).unwrap().messages()[0].clone();
            private.remote_id = Some("private-file-before-join".into());
            let private_id = state.append(a.id, private).unwrap();
            let room = state
                .create_owned_room("Preview group", vec![a.id], crate::RoomMode::Manual)
                .unwrap();
            state.rooms[0]
                .member_epochs
                .get_mut(&a.id)
                .unwrap()
                .joined_at_ms = 1;
            let projection =
                crate::room_async_projection::RoomProjection::capture(&state, a.id, room, 1)
                    .unwrap();
            let proof = crate::dot_room_proof::DotRoomProof::from_observed(
                &a,
                ACCOUNT_FILE_TOKEN,
                parse_profile(&p).unwrap(),
                &r,
            )
            .unwrap();
            let page = parse_page_with_proof(&a, None, MAX_PAGE, &wire, Some(&proof)).unwrap();
            projection.merge_page(&mut state, page).unwrap();
            let row = state.rooms[0].messages[0].id;
            let source = state.rooms[0].projection_provenance[&row].source_id;
            let baseline = serde_json::to_vec(&state).unwrap();
            let adapter = Adapter::for_account(&a).unwrap();
            let cancel = AtomicBool::new(false);
            let (root, witness) = server_with_workspace(
                vec![(PROFILE, p), (ROOM, r), (HISTORY, wire)],
                Some(ACCOUNT_FILE_WS),
            );
            let http = DotHttp {
                adapter: &adapter,
                account: &a,
                secret: Some(ACCOUNT_FILE_TOKEN),
                root,
            };
            let identity = if part {
                "part-generic"
            } else {
                "CalpicoFile_fixture"
            };
            let mut stale = state.clone();
            stale.rooms[0].member_epochs.get_mut(&a.id).unwrap().id = Id::new_v4();
            let mut wrong = crate::Credentials::default();
            wrong.set(a.id, "synthetic-changed".into()).unwrap();
            let preview = if part {
                assert!(
                    HistoryPartDownloadPlan::prepare_group(
                        &state,
                        &credentials,
                        room,
                        private_id,
                        identity
                    )
                    .is_err()
                );
                assert!(
                    HistoryPartDownloadPlan::prepare(&state, &credentials, a.id, source, identity)
                        .is_err()
                );
                let plan = HistoryPartDownloadPlan::prepare_group(
                    &state,
                    &credentials,
                    room,
                    row,
                    identity,
                )
                .unwrap();
                let other = HistoryPartDownloadPlan::prepare_group(
                    &state,
                    &credentials,
                    room,
                    row,
                    identity,
                )
                .unwrap();
                let resolved = http.resolve_history_part(&plan, &cancel).unwrap();
                witness.join().unwrap();
                let (url, storage) = account_file_storage_body("200 OK", mime, bytes.clone());
                let download = history_part::finish_history_part(
                    &http,
                    &plan,
                    DownloadUrl { url, ..resolved },
                    &cancel,
                )
                .unwrap();
                storage.join().unwrap();
                assert!(!plan.direct_preview_current(&state, &credentials));
                assert!(
                    download
                        .test_clone()
                        .sanitize_direct_preview(&plan)
                        .is_err()
                );
                // Repeat sanitization from synthetic test-only clone of the
                // exact body result to exercise each stale completion.
                let stale_preview = download.test_clone().sanitize_group_preview(&plan).unwrap();
                assert!(
                    stale_preview
                        .into_current_part(&plan, &stale, &credentials)
                        .is_err()
                );
                assert!(
                    download
                        .test_clone()
                        .sanitize_group_preview(&other)
                        .is_err()
                );
                assert!(
                    download
                        .test_clone()
                        .sanitize_group_preview(&plan)
                        .unwrap()
                        .into_current_part(&other, &state, &credentials)
                        .is_err()
                );
                assert!(
                    download
                        .test_clone()
                        .sanitize_group_preview(&plan)
                        .unwrap()
                        .into_current_part(&plan, &state, &wrong)
                        .is_err()
                );
                download
                    .sanitize_group_preview(&plan)
                    .unwrap()
                    .into_current_part(&plan, &state, &credentials)
                    .unwrap()
            } else {
                assert!(
                    HistoryFileDownloadPlan::prepare_group(
                        &state,
                        &credentials,
                        room,
                        private_id,
                        identity
                    )
                    .is_err()
                );
                assert!(
                    HistoryFileDownloadPlan::prepare(&state, &credentials, a.id, source, identity)
                        .is_err()
                );
                let plan = HistoryFileDownloadPlan::prepare_group(
                    &state,
                    &credentials,
                    room,
                    row,
                    identity,
                )
                .unwrap();
                let other = HistoryFileDownloadPlan::prepare_group(
                    &state,
                    &credentials,
                    room,
                    row,
                    identity,
                )
                .unwrap();
                let resolved = http.resolve_history_file(&plan, &cancel).unwrap();
                witness.join().unwrap();
                let (url, storage) = account_file_storage_body("200 OK", mime, bytes.clone());
                let download = history_part::finish_history_file(
                    &http,
                    &plan,
                    DownloadUrl { url, ..resolved },
                    &cancel,
                )
                .unwrap();
                storage.join().unwrap();
                assert!(
                    download
                        .test_clone()
                        .sanitize_group_preview(&other)
                        .is_err()
                );
                assert!(
                    download
                        .test_clone()
                        .sanitize_group_preview(&plan)
                        .unwrap()
                        .into_current_file(&other, &state, &credentials)
                        .is_err()
                );
                assert!(
                    download
                        .test_clone()
                        .sanitize_group_preview(&plan)
                        .unwrap()
                        .into_current_file(&plan, &stale, &credentials)
                        .is_err()
                );
                assert!(
                    download
                        .test_clone()
                        .sanitize_group_preview(&plan)
                        .unwrap()
                        .into_current_file(&plan, &state, &wrong)
                        .is_err()
                );
                download
                    .sanitize_group_preview(&plan)
                    .unwrap()
                    .into_current_file(&plan, &state, &credentials)
                    .unwrap()
            };
            match (expected, preview) {
                ("text", Some(SavedPreview::Text(text))) => {
                    assert!(text.path().is_none());
                    assert_eq!(text.text().as_bytes(), bytes);
                }
                ("image", Some(SavedPreview::Image(image))) => {
                    assert!(image.path().is_none());
                    assert_eq!(image.dimensions(), (1, 1));
                    let pixels = ::image::load_from_memory(image.png()).unwrap().to_rgba8();
                    assert_eq!(pixels.as_raw(), &[20, 60, 100, 255]);
                }
                ("none", None) => {}
                _ => panic!("unexpected transient result for {expected} {mime}"),
            }
            assert_eq!(serde_json::to_vec(&state).unwrap(), baseline);
            credentials.set(a.id, "synthetic-rekey".into()).unwrap();
        }
    }

    #[test]
    fn group_current_public_history_file_exact_download_and_save_only() {
        let (prior, mut credentials, a, p, r, wire, _) = history_file_fixture(true);
        let mut state = Snapshot::default();
        state.add_account(a.clone()).unwrap();
        let mut private = prior.messages(a.id)[0].clone();
        private.remote_id = Some("private-file-before-join".into());
        let private_id = state.append(a.id, private).unwrap();
        let room = state
            .create_owned_room("Public group", vec![a.id], crate::RoomMode::Manual)
            .unwrap();
        state.rooms[0]
            .member_epochs
            .get_mut(&a.id)
            .unwrap()
            .joined_at_ms = 1;
        let projection =
            crate::room_async_projection::RoomProjection::capture(&state, a.id, room, 1).unwrap();
        let proof = crate::dot_room_proof::DotRoomProof::from_observed(
            &a,
            ACCOUNT_FILE_TOKEN,
            parse_profile(&p).unwrap(),
            &r,
        )
        .unwrap();
        let page = parse_page_with_proof(&a, None, MAX_PAGE, &wire, Some(&proof)).unwrap();
        projection.merge_page(&mut state, page).unwrap();
        let group_row = state.rooms[0].messages[0].id;
        let source = state.rooms[0].projection_provenance[&group_row].source_id;
        let file = "CalpicoFile_fixture";
        assert!(
            HistoryFileDownloadPlan::prepare(&state, &credentials, a.id, source, file).is_err()
        );
        assert!(
            HistoryFileDownloadPlan::prepare_group(&state, &credentials, room, private_id, file)
                .is_err()
        );
        assert!(
            HistoryFileDownloadPlan::prepare_group(&state, &credentials, room, source, file)
                .is_err()
        );
        assert!(
            HistoryPartDownloadPlan::prepare_group(
                &state,
                &credentials,
                room,
                group_row,
                "part-known"
            )
            .is_err()
        );
        let plan =
            HistoryFileDownloadPlan::prepare_group(&state, &credentials, room, group_row, file)
                .unwrap();
        assert!(plan.current(&state, &credentials));
        assert_eq!(plan.local_message_id(), source);
        assert_eq!(plan.account(), &a);
        let baseline = serde_json::to_vec(&state).unwrap();
        let adapter = Adapter::for_account(&a).unwrap();
        let cancel = AtomicBool::new(false);
        let (root, witness) = server_with_workspace(
            vec![(PROFILE, p), (ROOM, r), (HISTORY, wire)],
            Some(ACCOUNT_FILE_WS),
        );
        let http = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some(ACCOUNT_FILE_TOKEN),
            root,
        };
        let resolved = http.resolve_history_file(&plan, &cancel).unwrap();
        witness.join().unwrap();
        let (url, storage) = account_file_storage("200 OK");
        let downloaded = history_part::finish_history_file(
            &http,
            &plan,
            DownloadUrl { url, ..resolved },
            &cancel,
        )
        .unwrap();
        storage.join().unwrap();
        assert!(
            !serde_json::to_string(downloaded.receipt())
                .unwrap()
                .contains("synthetic-known")
        );
        let dir = tempfile::tempdir().unwrap();
        let out = crate::export::PinnedOutput::prepare(&dir.path().join("exact.txt")).unwrap();
        // A different review/nonce, stale projection, stale source or ownership
        // update may never spend this result, even before output exists.
        let other =
            HistoryFileDownloadPlan::prepare_group(&state, &credentials, room, group_row, file)
                .unwrap();
        assert!(
            downloaded
                .save_pinned(&other, &state, &credentials, &out)
                .is_err()
        );
        for mode in [
            "public-edit",
            "source-edit",
            "unstamped",
            "epoch",
            "leave",
            "alias",
            "tombstone",
        ] {
            let mut changed = state.clone();
            match mode {
                "public-edit" => changed.rooms[0].messages[0].text.push_str(" changed"),
                "source-edit" => changed
                    .conversations
                    .get_mut(&a.id)
                    .unwrap()
                    .messages
                    .iter_mut()
                    .find(|m| m.id == source)
                    .unwrap()
                    .text
                    .push_str(" changed"),
                "unstamped" => {
                    changed.rooms[0].projection_provenance.clear();
                }
                "epoch" => {
                    changed.rooms[0].member_epochs.get_mut(&a.id).unwrap().id = Id::new_v4();
                }
                "leave" => {
                    changed.remove_owned_member(room, a.id).unwrap();
                }
                "alias" => {
                    let mut alias = a.clone();
                    alias.id = Id::new_v4();
                    alias.name = "alias".into();
                    changed.accounts.push(alias);
                }
                "tombstone" => {
                    let tomb=parse_page(&a,None,MAX_PAGE,&json!({"items":[{"id":"generic-msg","room_id":"fixture-room","deleted_at":"2026-01-02T00:00:00Z"}]})).unwrap();
                    changed.merge_dot_page(a.id, tomb).unwrap();
                }
                _ => unreachable!(),
            }
            assert!(!plan.current(&changed, &credentials), "{mode}");
            assert!(
                downloaded
                    .save_pinned(&plan, &changed, &credentials, &out)
                    .is_err(),
                "{mode}"
            );
            assert!(!out.path().exists());
        }
        downloaded
            .save_pinned(&plan, &state, &credentials, &out)
            .unwrap();
        assert_eq!(std::fs::read(out.path()).unwrap(), b"fixture exact bytes");
        assert_eq!(serde_json::to_vec(&state).unwrap(), baseline);
        credentials.set(a.id, "synthetic-rekey".into()).unwrap();
        assert!(!plan.current(&state, &credentials));
    }
    #[test]
    fn explicit_history_known_file_url_opaque_identity_and_exact_save() {
        for with_part in [true, false] {
            let (state, mut credentials, a, p, r, wire, local) = history_file_fixture(with_part);
            let baseline = serde_json::to_vec(&state).unwrap();
            assert!(!String::from_utf8_lossy(&baseline).contains("synthetic-known"));
            assert!(
                state
                    .dot_download_target(a.id, "generic-msg", "CalpicoFile_fixture")
                    .is_ok()
            );
            assert!(
                AccountFileDownloadPlan::prepare(
                    &state,
                    &credentials,
                    a.id,
                    "generic-msg",
                    "CalpicoFile_fixture"
                )
                .is_err()
            );
            assert!(
                HistoryPartDownloadPlan::prepare(
                    &state,
                    &credentials,
                    a.id,
                    local,
                    "CalpicoFile_fixture"
                )
                .is_err()
            );
            if with_part {
                assert!(
                    HistoryPartDownloadPlan::prepare(
                        &state,
                        &credentials,
                        a.id,
                        local,
                        "part-known"
                    )
                    .is_err()
                );
            }
            let plan = HistoryFileDownloadPlan::prepare(
                &state,
                &credentials,
                a.id,
                local,
                "CalpicoFile_fixture",
            )
            .unwrap();
            assert_eq!(
                plan.attachment().attachment_id.as_deref(),
                with_part.then_some("part-known")
            );
            let adapter = Adapter::for_account(&a).unwrap();
            let cancel = AtomicBool::new(false);
            let (root, witness) = server_with_workspace(
                vec![(PROFILE, p), (ROOM, r), (HISTORY, wire)],
                Some(ACCOUNT_FILE_WS),
            );
            let http = DotHttp {
                adapter: &adapter,
                account: &a,
                secret: Some(ACCOUNT_FILE_TOKEN),
                root,
            };
            let resolved = http.resolve_history_file(&plan, &cancel).unwrap();
            witness.join().unwrap();
            assert!(!resolved.send_bearer);
            assert_eq!(
                resolved.url.as_str(),
                "https://files.oaiusercontent.com/fixture?sig=synthetic-known"
            );
            let (url, storage) = account_file_storage("200 OK");
            let download = history_part::finish_history_file(
                &http,
                &plan,
                DownloadUrl { url, ..resolved },
                &cancel,
            )
            .unwrap();
            storage.join().unwrap();
            assert_eq!(download.receipt().file_id, "CalpicoFile_fixture");
            assert_eq!(
                download.receipt().attachment_id.as_deref(),
                with_part.then_some("part-known")
            );
            assert_eq!(download.receipt().message_id, "generic-msg");
            assert_eq!(
                download.receipt().sha256,
                ring::digest::digest(&ring::digest::SHA256, b"fixture exact bytes")
                    .as_ref()
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>()
            );
            assert!(
                !serde_json::to_string(download.receipt())
                    .unwrap()
                    .contains("synthetic-known")
            );
            let dir = tempfile::tempdir().unwrap();
            let output =
                crate::export::PinnedOutput::prepare(&dir.path().join("exact.txt")).unwrap();
            let other = HistoryFileDownloadPlan::prepare(
                &state,
                &credentials,
                a.id,
                local,
                "CalpicoFile_fixture",
            )
            .unwrap();
            assert!(
                download
                    .save_pinned(&other, &state, &credentials, &output)
                    .is_err()
            );
            download
                .save_pinned(&plan, &state, &credentials, &output)
                .unwrap();
            assert_eq!(
                std::fs::read(output.path()).unwrap(),
                b"fixture exact bytes"
            );
            assert!(
                download
                    .save_pinned(&plan, &state, &credentials, &output)
                    .is_err()
            );
            credentials
                .set(a.id, "replacement-synthetic".into())
                .unwrap();
            let stale =
                crate::export::PinnedOutput::prepare(&dir.path().join("stale.txt")).unwrap();
            assert!(
                download
                    .save_pinned(&plan, &state, &credentials, &stale)
                    .is_err()
            );
            assert!(!stale.path().exists());
            assert_eq!(serde_json::to_vec(&state).unwrap(), baseline);
        }
    }
    #[test]
    fn explicit_history_known_file_rejects_hidden_alias_collisions_before_storage() {
        let (state, credentials, a, p, r, wire, local) = history_file_fixture(true);
        let plan = HistoryFileDownloadPlan::prepare(
            &state,
            &credentials,
            a.id,
            local,
            "CalpicoFile_fixture",
        )
        .unwrap();
        let adapter = Adapter::for_account(&a).unwrap();
        let cancel = AtomicBool::new(false);
        let mut cases = Vec::new();
        for (field, value) in [
            ("file_id", json!("other-file")),
            ("attachment_id", json!("other-part")),
            ("type", json!("thread")),
            ("url", json!("https://files.oaiusercontent.com/other")),
        ] {
            let mut bad = wire.clone();
            bad["items"][0]["content"]["attachments"][0][field] = value;
            cases.push(bad);
        }
        let mut bad = wire.clone();
        bad["items"][0]["content"]["attachments"][0]["file"]["id"] = json!("other-file");
        cases.push(bad);
        let mut bad = wire.clone();
        bad["items"][0]["content"]["attachments"][0]["file"]["download_url"] =
            json!("https://chatgpt.com/backend-api/files/private");
        cases.push(bad);
        let mut bad = wire.clone();
        bad["items"][0]["content"]["attachments"][0]["file"]["account_id"] =
            json!("foreign-workspace");
        cases.push(bad);
        let mut bad = wire.clone();
        bad["items"][0]["content"]["attachments"]
            .as_array_mut()
            .unwrap()
            .push(json!({"type":"file","attachment_id":"part-known","file_id":"different-file"}));
        cases.push(bad);
        let mut bad = wire.clone();
        bad["items"][0]["content"]["attachments"]
            .as_array_mut()
            .unwrap()
            .push(json!({"type":"widget","attachment_id":"CalpicoFile_fixture"}));
        cases.push(bad);
        let mut bad = wire.clone();
        bad["items"][0]["content"]["files"] = bad["items"][0]["content"]["attachments"].clone();
        cases.push(bad);
        let mut bad = wire.clone();
        let mut other = bad["items"][0].clone();
        other["id"] = json!("different-msg");
        bad["items"].as_array_mut().unwrap().push(other);
        cases.push(bad);
        let mut bad = wire.clone();
        bad["items"][0]["message_id"] = json!("other-id");
        cases.push(bad);
        cases.push(json!({"items":[{"id":"generic-msg","room_id":"fixture-room","deleted_at":"2026-01-02T00:00:00Z"}]}));
        for value in cases {
            let (root, witness) = server_with_workspace(
                vec![(PROFILE, p.clone()), (ROOM, r.clone()), (HISTORY, value)],
                Some(ACCOUNT_FILE_WS),
            );
            let http = DotHttp {
                adapter: &adapter,
                account: &a,
                secret: Some(ACCOUNT_FILE_TOKEN),
                root,
            };
            assert!(matches!(
                http.resolve_history_file(&plan, &cancel),
                Err(HistoryPartDownloadError::Other(_))
            ));
            witness.join().unwrap();
        }
        let mut absent = wire.clone();
        absent["items"][0]["content"]["attachments"][0]["file"]
            .as_object_mut()
            .unwrap()
            .remove("download_url");
        let (root, witness) = server_with_workspace(
            vec![(PROFILE, p.clone()), (ROOM, r.clone()), (HISTORY, absent)],
            Some(ACCOUNT_FILE_WS),
        );
        let http = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some(ACCOUNT_FILE_TOKEN),
            root,
        };
        assert!(matches!(
            http.resolve_history_file(&plan, &cancel),
            Err(HistoryPartDownloadError::MissingUrl)
        ));
        witness.join().unwrap();
        let (root, witness) = server_with_workspace(
            vec![(PROFILE, p), (ROOM, r), (HISTORY, json!({"items":[]}))],
            Some(ACCOUNT_FILE_WS),
        );
        let http = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some(ACCOUNT_FILE_TOKEN),
            root,
        };
        assert!(matches!(
            http.resolve_history_file(&plan, &cancel),
            Err(HistoryPartDownloadError::LatestPageMiss)
        ));
        witness.join().unwrap();
    }
    fn history_part_fixture() -> (
        Snapshot,
        crate::Credentials,
        Account,
        Value,
        Value,
        Value,
        Id,
    ) {
        let (_, credentials, a, p, r, mut raw) = account_file_fixture();
        raw["items"][0]["content"]["attachments"] = json!([{
            "type":"file","attachment_id":"part-generic",
            "file":{"name":"report.txt","mime_type":"text/plain",
                "download_url":"https://files.oaiusercontent.com/part_fixture?sig=synthetic-part-only"}
        }]);
        let mut state = Snapshot::default();
        state.add_account(a.clone()).unwrap();
        state
            .merge_dot_page(a.id, parse_page(&a, None, MAX_PAGE, &raw).unwrap())
            .unwrap();
        let local = state.messages(a.id)[0].id;
        assert!(state.messages(a.id)[0].dot_attachments[0].file_id.is_none());
        (state, credentials, a, p, r, raw, local)
    }
    #[test]
    fn direct_history_part_transient_preview_exact_scope_no_write() {
        use crate::download_preview::SavedPreview;
        use image::ImageEncoder as _;
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(&[70, 20, 120, 255], 1, 1, image::ExtendedColorType::Rgba8)
            .unwrap();
        for (mime, bytes, expected) in [
            ("text/plain", b"exact direct part text".to_vec(), "text"),
            ("image/png", png, "image"),
            ("image/png", b"bad bytes".to_vec(), "none"),
            (
                "text/html",
                b"<script>literal unsafe type</script>".to_vec(),
                "none",
            ),
            (
                "text/plain",
                vec![b'x'; crate::download_preview::MAX_PREVIEW_BYTES + 1],
                "none",
            ),
        ] {
            let (_, credentials, a, p, r, mut history, _) = history_part_fixture();
            history["items"][0]["content"]["attachments"][0]["file"]["mime_type"] = json!(mime);
            let mut state = Snapshot::default();
            state.add_account(a.clone()).unwrap();
            state
                .merge_dot_page(a.id, parse_page(&a, None, MAX_PAGE, &history).unwrap())
                .unwrap();
            let local = state.messages(a.id)[0].id;
            let plan =
                HistoryPartDownloadPlan::prepare(&state, &credentials, a.id, local, "part-generic")
                    .unwrap();
            assert!(plan.direct_preview_current(&state, &credentials));
            assert!(plan.attachment().file_id.is_none());
            let other =
                HistoryPartDownloadPlan::prepare(&state, &credentials, a.id, local, "part-generic")
                    .unwrap();
            let baseline = serde_json::to_vec(&state).unwrap();
            let adapter = Adapter::for_account(&a).unwrap();
            let cancel = AtomicBool::new(false);
            let (root, witness) = server_with_workspace(
                vec![(PROFILE, p), (ROOM, r), (HISTORY, history)],
                Some(ACCOUNT_FILE_WS),
            );
            let http = DotHttp {
                adapter: &adapter,
                account: &a,
                secret: Some(ACCOUNT_FILE_TOKEN),
                root,
            };
            let resolved = http.resolve_history_part(&plan, &cancel).unwrap();
            witness.join().unwrap();
            assert!(!resolved.send_bearer);
            let (url, storage) = account_file_storage_body("200 OK", mime, bytes.clone());
            let download = history_part::finish_history_part(
                &http,
                &plan,
                DownloadUrl { url, ..resolved },
                &cancel,
            )
            .unwrap();
            storage.join().unwrap();
            let receipt = serde_json::to_value(download.receipt()).unwrap();
            assert!(receipt.get("file_id").is_none() && receipt.get("download_url").is_none());
            assert!(download.test_clone().sanitize_group_preview(&plan).is_err());
            assert!(
                download
                    .test_clone()
                    .sanitize_direct_preview(&other)
                    .is_err()
            );
            assert!(
                download
                    .test_clone()
                    .sanitize_direct_preview(&plan)
                    .unwrap()
                    .into_current(&other, &state, &credentials)
                    .is_err()
            );
            for mode in [
                "row-revision",
                "attachment",
                "tombstone",
                "ownership",
                "alias",
                "duplicate-local",
            ] {
                let mut changed = state.clone();
                match mode {
                    "row-revision" => {
                        changed.conversations.get_mut(&a.id).unwrap().messages[0]
                            .text
                            .push_str(" changed");
                        // Existing attachment-level Save behavior remains
                        // intact; the new display-only plan is stricter.
                        assert!(plan.current(&changed, &credentials));
                    }
                    "attachment" => {
                        changed.conversations.get_mut(&a.id).unwrap().messages[0].dot_attachments
                            [0]
                        .name = Some("changed.txt".into())
                    }
                    "tombstone" => {
                        let page=parse_page(&a,None,MAX_PAGE,&json!({"items":[{"id":"generic-msg","room_id":"fixture-room","deleted_at":"2026-01-02T00:00:00Z"}]})).unwrap();
                        changed.merge_dot_page(a.id, page).unwrap();
                    }
                    "ownership" => {
                        changed
                            .create_owned_room("Other owner", vec![a.id], crate::RoomMode::Manual)
                            .unwrap();
                    }
                    "alias" => {
                        let mut alias = a.clone();
                        alias.id = Id::new_v4();
                        alias.name = "Alias".into();
                        changed.accounts.push(alias);
                    }
                    "duplicate-local" => {
                        let rows = &mut changed.conversations.get_mut(&a.id).unwrap().messages;
                        let mut duplicate = rows[0].clone();
                        duplicate.remote_id = Some("different-remote".into());
                        rows.push(duplicate);
                    }
                    _ => unreachable!(),
                }
                assert!(
                    !plan.direct_preview_current(&changed, &credentials),
                    "{mode}"
                );
                assert!(
                    download
                        .test_clone()
                        .sanitize_direct_preview(&plan)
                        .unwrap()
                        .into_current(&plan, &changed, &credentials)
                        .is_err(),
                    "{mode}"
                );
            }
            let mut changed_credentials = credentials.clone();
            changed_credentials
                .set(a.id, "different-synthetic-key".into())
                .unwrap();
            assert!(
                download
                    .test_clone()
                    .sanitize_direct_preview(&plan)
                    .unwrap()
                    .into_current(&plan, &state, &changed_credentials)
                    .is_err()
            );
            changed_credentials
                .set(a.id, ACCOUNT_FILE_TOKEN.into())
                .unwrap();
            // Even restoration of identical token bytes is a new reviewed
            // credential generation, so old result cannot display.
            assert!(
                download
                    .test_clone()
                    .sanitize_direct_preview(&plan)
                    .unwrap()
                    .into_current(&plan, &state, &changed_credentials)
                    .is_err()
            );
            let sha = download.receipt().sha256.clone();
            let preview = download
                .sanitize_direct_preview(&plan)
                .unwrap()
                .into_current(&plan, &state, &credentials)
                .unwrap();
            match (expected, preview) {
                ("text", Some(SavedPreview::Text(text))) => {
                    assert!(text.path().is_none());
                    assert_eq!(text.text().as_bytes(), bytes);
                    assert_eq!(text.sha256(), sha);
                }
                ("image", Some(SavedPreview::Image(image))) => {
                    assert!(image.path().is_none());
                    assert_eq!(image.sha256(), sha);
                    assert_eq!(
                        ::image::load_from_memory(image.png())
                            .unwrap()
                            .to_rgba8()
                            .as_raw(),
                        &[70, 20, 120, 255]
                    );
                }
                ("none", None) => {}
                _ => panic!("unexpected Direct part preview for {expected} {mime}"),
            }
            assert_eq!(serde_json::to_vec(&state).unwrap(), baseline);
        }
    }

    #[test]
    fn explicit_history_part_latest_url_exact_storage_and_scoped_pinned_save() {
        let (state, mut credentials, a, p, r, history, local) = history_part_fixture();
        let baseline = serde_json::to_vec(&state).unwrap();
        assert!(!String::from_utf8_lossy(&baseline).contains("synthetic-part-only"));
        assert!(
            state
                .dot_download_target(a.id, "generic-msg", "part-generic")
                .is_err()
        );
        assert!(
            AccountFileDownloadPlan::prepare(
                &state,
                &credentials,
                a.id,
                "generic-msg",
                "part-generic"
            )
            .is_err()
        );
        let plan =
            HistoryPartDownloadPlan::prepare(&state, &credentials, a.id, local, "part-generic")
                .unwrap();
        let adapter = Adapter::for_account(&a).unwrap();
        let cancel = AtomicBool::new(false);
        let (root, witness) = server_with_workspace(
            vec![(PROFILE, p.clone()), (ROOM, r.clone()), (HISTORY, history)],
            Some(ACCOUNT_FILE_WS),
        );
        let http = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some(ACCOUNT_FILE_TOKEN),
            root,
        };
        let resolved = http.resolve_history_part(&plan, &cancel).unwrap();
        witness.join().unwrap();
        assert!(!resolved.send_bearer);
        assert_eq!(resolved.room_declared_mime.as_deref(), Some("text/plain"));
        assert_eq!(
            resolved.url.as_str(),
            "https://files.oaiusercontent.com/part_fixture?sig=synthetic-part-only"
        );
        // Test-only rewrite after the genuine allowlist check. Body GET is
        // real literal loopback; no access to a provider or secret URL.
        let (url, storage) = account_file_storage("200 OK");
        let downloaded = history_part::finish_history_part(
            &http,
            &plan,
            DownloadUrl { url, ..resolved },
            &cancel,
        )
        .unwrap();
        storage.join().unwrap();
        let receipt = downloaded.receipt();
        assert_eq!(receipt.message_id, "generic-msg");
        assert_eq!(receipt.attachment_id, "part-generic");
        assert_eq!(receipt.bytes, b"fixture exact bytes".len());
        assert_eq!(
            receipt.sha256,
            ring::digest::digest(&ring::digest::SHA256, b"fixture exact bytes")
                .as_ref()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        );
        let receipt_json = serde_json::to_value(receipt).unwrap();
        assert!(
            receipt_json.get("file_id").is_none() && receipt_json.get("download_url").is_none()
        );
        let dir = tempfile::tempdir().unwrap();
        let output = crate::export::PinnedOutput::prepare(&dir.path().join("report.txt")).unwrap();
        let other =
            HistoryPartDownloadPlan::prepare(&state, &credentials, a.id, local, "part-generic")
                .unwrap();
        assert!(
            downloaded
                .save_pinned(&other, &state, &credentials, &output)
                .is_err()
        );
        assert!(!output.path().exists());
        downloaded
            .save_pinned(&plan, &state, &credentials, &output)
            .unwrap();
        assert_eq!(
            std::fs::read(output.path()).unwrap(),
            b"fixture exact bytes"
        );
        assert!(
            downloaded
                .save_pinned(&plan, &state, &credentials, &output)
                .is_err()
        );
        let (url, storage) = account_file_storage("206 Partial Content");
        assert!(
            history_part::finish_history_part(
                &http,
                &plan,
                DownloadUrl {
                    url,
                    send_bearer: false,
                    room_declared_mime: None
                },
                &cancel
            )
            .is_err()
        );
        storage.join().unwrap();
        credentials
            .set(a.id, "replacement-synthetic".into())
            .unwrap();
        let stale = crate::export::PinnedOutput::prepare(&dir.path().join("stale.txt")).unwrap();
        assert!(
            downloaded
                .save_pinned(&plan, &state, &credentials, &stale)
                .is_err()
        );
        assert!(!stale.path().exists());
        assert_eq!(serde_json::to_vec(&state).unwrap(), baseline);
    }
    #[test]
    fn explicit_history_part_rejects_collisions_scope_url_and_missing_latest_before_storage() {
        let (state, credentials, a, p, r, history, local) = history_part_fixture();
        let plan =
            HistoryPartDownloadPlan::prepare(&state, &credentials, a.id, local, "part-generic")
                .unwrap();
        let adapter = Adapter::for_account(&a).unwrap();
        let cancel = AtomicBool::new(false);
        let mut cases = Vec::new();
        for (path, value) in [
            (
                "/items/0/content/attachments/0/file/id",
                json!("foreign-file"),
            ),
            ("/items/0/content/attachments/0/type", json!("widget")),
            (
                "/items/0/content/attachments/0/file/name",
                json!("changed.txt"),
            ),
            (
                "/items/0/content/attachments/0/file/download_url",
                json!("https://files.oaiusercontent.com.attacker.invalid/file"),
            ),
            (
                "/items/0/content/attachments/0/file/download_url",
                json!("https://chatgpt.com/backend-api/files/private"),
            ),
            (
                "/items/0/content/attachments/0/file/download_url",
                json!("https://chatgpt.com/backend-api/estuary/content?id=part-generic"),
            ),
            (
                "/items/0/content/attachments/0/file/download_url",
                json!("http://files.oaiusercontent.com/file"),
            ),
            (
                "/items/0/content/attachments/0/file/download_url",
                json!("https://files.oaiusercontent.com/a\\b"),
            ),
        ] {
            let mut bad = history.clone();
            if path.ends_with("/file/id") {
                bad["items"][0]["content"]["attachments"][0]["file"]["id"] = value;
            } else {
                *bad.pointer_mut(path).unwrap() = value;
            }
            cases.push(bad);
        }
        let mut bad = history.clone();
        bad["items"][0]["content"]["attachments"][0]["url"] =
            json!("https://files.oaiusercontent.com/other?sig=bad");
        cases.push(bad);
        let mut bad = history.clone();
        bad["items"][0]["content"]["attachments"][0]["name"] = json!("contradictory.txt");
        cases.push(bad);
        let mut bad = history.clone();
        bad["items"][0]["content"]["attachments"][0]["account_id"] = json!("foreign-workspace");
        cases.push(bad);
        let mut bad = history.clone();
        bad["items"][0]["content"]["attachments"][0]["file"]["workspace_id"] =
            json!("foreign-workspace");
        cases.push(bad);
        let mut bad = history.clone();
        bad["items"][0]["content"]["files"] = bad["items"][0]["content"]["attachments"].clone();
        cases.push(bad);
        let mut bad = history.clone();
        let mut alias = bad["items"][0].clone();
        alias["id"] = json!("different-msg");
        bad["items"].as_array_mut().unwrap().push(alias);
        cases.push(bad);
        let mut bad = history.clone();
        bad["items"][0]["message_id"] = json!("different-id");
        cases.push(bad);
        let mut bad = history.clone();
        bad["items"][0]["account_user_id"] = json!("human-member");
        cases.push(bad);
        let mut bad = history.clone();
        bad["account_id"] = json!("foreign-workspace");
        cases.push(bad);
        cases.push(json!({"items":[{"id":"generic-msg","room_id":"fixture-room","deleted_at":"2026-01-02T00:00:00Z"}]}));
        for wire in cases {
            let (root, witness) = server_with_workspace(
                vec![(PROFILE, p.clone()), (ROOM, r.clone()), (HISTORY, wire)],
                Some(ACCOUNT_FILE_WS),
            );
            let http = DotHttp {
                adapter: &adapter,
                account: &a,
                secret: Some(ACCOUNT_FILE_TOKEN),
                root,
            };
            assert!(matches!(
                http.resolve_history_part(&plan, &cancel),
                Err(HistoryPartDownloadError::Other(_))
            ));
            witness.join().unwrap();
        }
        let mut no_url = history.clone();
        no_url["items"][0]["content"]["attachments"][0]["file"]
            .as_object_mut()
            .unwrap()
            .remove("download_url");
        let (root, witness) = server_with_workspace(
            vec![(PROFILE, p.clone()), (ROOM, r.clone()), (HISTORY, no_url)],
            Some(ACCOUNT_FILE_WS),
        );
        let http = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some(ACCOUNT_FILE_TOKEN),
            root,
        };
        assert!(matches!(
            http.resolve_history_part(&plan, &cancel),
            Err(HistoryPartDownloadError::MissingUrl)
        ));
        witness.join().unwrap();
        let (root, witness) = server_with_workspace(
            vec![(PROFILE, p), (ROOM, r), (HISTORY, json!({"items":[]}))],
            Some(ACCOUNT_FILE_WS),
        );
        let http = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some(ACCOUNT_FILE_TOKEN),
            root,
        };
        assert!(matches!(
            http.resolve_history_part(&plan, &cancel),
            Err(HistoryPartDownloadError::LatestPageMiss)
        ));
        witness.join().unwrap();
    }
    fn account_file_plan(
        state: &Snapshot,
        credentials: &crate::Credentials,
        a: &Account,
    ) -> AccountFileDownloadPlan {
        AccountFileDownloadPlan::prepare(state, credentials, a.id, "generic-msg", "file_fixture")
            .unwrap()
    }
    fn account_file_metadata() -> Value {
        json!({"file_id":"file_fixture","account_id":ACCOUNT_FILE_WS,
            "download_url":"https://files.oaiusercontent.com/file_fixture?sig=synthetic-only"})
    }
    fn account_file_storage(status: &'static str) -> (url::Url, thread::JoinHandle<()>) {
        account_file_storage_body(status, "text/plain", b"fixture exact bytes".to_vec())
    }
    fn account_file_storage_body(
        status: &'static str,
        mime: &'static str,
        body: Vec<u8>,
    ) -> (url::Url, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let base = url::Url::parse(&format!(
            "http://{}/file_fixture",
            listener.local_addr().unwrap()
        ))
        .unwrap();
        let worker = thread::spawn(move || {
            let start = Instant::now();
            let mut tcp = loop {
                match listener.accept() {
                    Ok((tcp, _)) => break tcp,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && start.elapsed() < Duration::from_secs(8) =>
                    {
                        thread::sleep(Duration::from_millis(5))
                    }
                    Err(e) => panic!("{e}"),
                }
            };
            tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut reader = BufReader::new(&mut tcp);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert_eq!(line.trim(), "GET /file_fixture HTTP/1.1");
            loop {
                line.clear();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" {
                    break;
                }
                assert!(!line.is_empty());
                let name = line.split_once(':').unwrap().0.to_ascii_lowercase();
                assert!(!matches!(
                    name.as_str(),
                    "authorization"
                        | "chatgpt-account-id"
                        | "x-openai-expected-account-id"
                        | "origin"
                        | "referer"
                        | "cookie"
                        | "range"
                ));
            }
            write!(tcp,"HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",body.len()).unwrap();
            tcp.write_all(&body).unwrap();
            assert!(listener.accept().is_err());
        });
        (base, worker)
    }
    #[test]
    fn account_file_alternative_exact_history_metadata_storage_and_pinned_save_loopback() {
        let (state, credentials, a, p, r, history) = account_file_fixture();
        let plan = account_file_plan(&state, &credentials, &a);
        let baseline = serde_json::to_vec(&state).unwrap();
        let adapter = Adapter::for_account(&a).unwrap();
        let (root, worker) = server_with_workspace(
            vec![
                (PROFILE, p),
                (ROOM, r),
                (HISTORY, history),
                (ACCOUNT_FILE_META, account_file_metadata()),
            ],
            Some(ACCOUNT_FILE_WS),
        );
        let http = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some(ACCOUNT_FILE_TOKEN),
            root,
        };
        let cancel = AtomicBool::new(false);
        let resolved = http.resolve_account_file(&plan, &cancel).unwrap();
        worker.join().unwrap();
        assert!(!resolved.send_bearer);
        assert_eq!(
            resolved.url.as_str(),
            "https://files.oaiusercontent.com/file_fixture?sig=synthetic-only"
        );
        // Rewrite exclusively after the real URL capability has passed
        // validation, so every fixture transfer remains literal loopback.
        let (local, storage) = account_file_storage("200 OK");
        let download = fetch_file(
            &http,
            &plan.target,
            DownloadUrl {
                url: local,
                ..resolved
            },
            &cancel,
        )
        .unwrap();
        storage.join().unwrap();
        assert_eq!(
            download.receipt().message_id.as_deref(),
            Some("generic-msg")
        );
        assert_eq!(download.receipt().file_id, "file_fixture");
        let expected = b"fixture exact bytes";
        assert_eq!(download.receipt().bytes, expected.len());
        let digest = ring::digest::digest(&ring::digest::SHA256, expected)
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        assert_eq!(download.receipt().sha256, digest);
        assert!(plan.current(&state, &credentials));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("report.txt");
        let output = crate::export::PinnedOutput::prepare(&path).unwrap();
        download.save_pinned(&output).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), expected);
        assert!(download.save_pinned(&output).is_err());
        let (local, storage) = account_file_storage("206 Partial Content");
        assert!(
            fetch_file(
                &http,
                &plan.target,
                DownloadUrl {
                    url: local,
                    send_bearer: false,
                    room_declared_mime: None
                },
                &cancel
            )
            .is_err()
        );
        storage.join().unwrap();
        assert_eq!(serde_json::to_vec(&state).unwrap(), baseline);
    }
    #[test]
    fn account_file_alternative_latest_page_miss_is_not_metadata_not_found_or_conflict() {
        let (state, credentials, a, p, r, history) = account_file_fixture();
        let plan = account_file_plan(&state, &credentials, &a);
        let adapter = Adapter::for_account(&a).unwrap();
        let baseline = serde_json::to_vec(&state).unwrap();
        assert!(
            state
                .dot_download_target(a.id, plan.message_id(), plan.file_id())
                .is_ok()
        );
        let rows = (0..MAX_PAGE)
            .map(|n| {
                json!({
                    "id":format!("newer-message-{n}"),
                    "room_id":"fixture-room","account_user_id":"opaque-dot-member",
                    "created_at":"2026-01-02T00:00:00Z","content":{"text":"newer message"}
                })
            })
            .collect::<Vec<_>>();
        let latest = json!({"account_id":ACCOUNT_FILE_WS,"items":rows,"has_more":true});
        let (root, worker) = server_with_workspace(
            vec![
                (PROFILE, p.clone()),
                (ROOM, r.clone()),
                (HISTORY, latest.clone()),
            ],
            Some(ACCOUNT_FILE_WS),
        );
        let http = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some(ACCOUNT_FILE_TOKEN),
            root,
        };
        let cancel = AtomicBool::new(false);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old-report.txt");
        let destination = crate::export::PinnedOutput::prepare(&path).unwrap();
        // Locally retained older row is still visible, but this newly
        // verified bounded page does not contain it. The fixture allows
        // absolutely no metadata/body request after the page.
        let result = http.download_account_file(&plan, &cancel);
        assert!(matches!(
            result,
            Err(AccountFileDownloadError::LatestPageMiss)
        ));
        worker.join().unwrap();
        assert!(!destination.path().exists());
        assert_eq!(serde_json::to_vec(&state).unwrap(), baseline);
        assert!(plan.current(&state, &credentials));
        // A present message with a changed/missing attachment, tombstone,
        // foreign scope, malformed/skipped row are not a latest-page miss.
        let mut changed = history.clone();
        changed["items"][0]["content"]["attachments"] = json!([]);
        let mut foreign = latest.clone();
        foreign["account_id"] = json!("foreign-workspace");
        let mut foreign_row = latest.clone();
        foreign_row["items"][0]["account_id"] = json!("foreign-workspace");
        let mut skipped = latest.clone();
        skipped["items"][0]["content"]["text"] = json!("");
        let dead = json!({"items":[{"id":"generic-msg","room_id":"fixture-room","deleted_at":"2026-01-02T00:00:00Z"}]});
        for bad in [changed, foreign, foreign_row, skipped, dead] {
            let (root, worker) = server_with_workspace(
                vec![(PROFILE, p.clone()), (ROOM, r.clone()), (HISTORY, bad)],
                Some(ACCOUNT_FILE_WS),
            );
            let http = DotHttp {
                adapter: &adapter,
                account: &a,
                secret: Some(ACCOUNT_FILE_TOKEN),
                root,
            };
            assert!(matches!(
                http.resolve_account_file(&plan, &cancel),
                Err(AccountFileDownloadError::Other(_))
            ));
            worker.join().unwrap();
        }
        // In-page target reaches the fixed metadata route: its real 404 is
        // an ordinary HTTP error, not a missing history observation.
        let (root, worker) = server_with_workspace_final_status(
            vec![
                (PROFILE, p.clone()),
                (ROOM, r.clone()),
                (HISTORY, history.clone()),
                (ACCOUNT_FILE_META, json!({})),
            ],
            Some(ACCOUNT_FILE_WS),
            "404 Not Found",
        );
        let http = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some(ACCOUNT_FILE_TOKEN),
            root,
        };
        assert!(matches!(
            http.download_account_file(&plan, &cancel),
            Err(AccountFileDownloadError::Other(Error::Http(404)))
        ));
        worker.join().unwrap();
        // Same in-page target with valid metadata still resolves; the
        // independent existing positive full-body fixture proves actual save.
        let (root, worker) = server_with_workspace(
            vec![
                (PROFILE, p),
                (ROOM, r),
                (HISTORY, history),
                (ACCOUNT_FILE_META, account_file_metadata()),
            ],
            Some(ACCOUNT_FILE_WS),
        );
        let http = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some(ACCOUNT_FILE_TOKEN),
            root,
        };
        assert!(
            !http
                .resolve_account_file(&plan, &cancel)
                .unwrap()
                .send_bearer
        );
        worker.join().unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn account_file_alternative_refuses_missing_foreign_duplicate_tombstone_or_changed_scope_before_metadata()
     {
        let (state, credentials, a, p, r, history) = account_file_fixture();
        let plan = account_file_plan(&state, &credentials, &a);
        let adapter = Adapter::for_account(&a).unwrap();
        let mut cases = Vec::new();
        let mut wrong = history.clone();
        wrong["items"][0]["id"] = json!("other-message");
        cases.push(wrong);
        let mut wrong = history.clone();
        wrong["items"][0]["message_id"] = json!("other-message");
        cases.push(wrong);
        let mut wrong = history.clone();
        let mut hidden_alias = history["items"][0].clone();
        hidden_alias["id"] = json!("other-message");
        hidden_alias["message_id"] = json!("generic-msg");
        wrong["items"].as_array_mut().unwrap().push(hidden_alias);
        cases.push(wrong);
        let mut wrong = history.clone();
        wrong["items"].as_array_mut().unwrap().push(json!({
            "id":"other-message","message_id":"generic-msg","room_id":"fixture-room","deleted_at":"2026-01-02T00:00:00Z"
        }));
        cases.push(wrong);

        let mut wrong = history.clone();
        wrong["items"][0]["room_id"] = json!("other-room");
        cases.push(wrong);
        let mut wrong = history.clone();
        wrong["items"][0]["account_user_id"] = json!("foreign-actor");
        cases.push(wrong);
        let mut wrong = history.clone();
        wrong["items"][0]["account_user_id"] = json!("human-member");
        cases.push(wrong);
        let mut wrong = history.clone();
        wrong["account_id"] = json!("foreign-workspace");
        cases.push(wrong);
        let mut wrong = history.clone();
        wrong["items"][0]["workspace_id"] = json!("foreign-workspace");
        cases.push(wrong);
        let mut wrong = history.clone();
        wrong["items"][0]["content"]["attachments"][0]["account_id"] = json!("foreign-workspace");
        cases.push(wrong);
        let mut wrong = history.clone();
        wrong["items"][0]["content"]["attachments"][0]["file"]["account_id"] =
            json!("foreign-workspace");
        cases.push(wrong);

        let mut wrong = history.clone();
        wrong["items"]
            .as_array_mut()
            .unwrap()
            .push(history["items"][0].clone());
        cases.push(wrong);
        let mut wrong = history.clone();
        wrong["items"][0]["content"]["attachments"]
            .as_array_mut()
            .unwrap()
            .push(history["items"][0]["content"]["attachments"][0].clone());
        cases.push(wrong);
        let mut wrong = history.clone();
        wrong["items"][0]["content"]["files"] =
            history["items"][0]["content"]["attachments"].clone();
        cases.push(wrong);
        let mut wrong = history.clone();
        wrong["items"][0]["content"]["attachments"][0]["file"]["id"] = json!("file_foreign");
        cases.push(wrong);
        let mut wrong = history.clone();
        wrong["items"][0]["content"]["attachments"][0]["file"]["name"] = json!("changed.txt");
        cases.push(wrong);
        let mut wrong = history.clone();
        wrong["items"][0]["content"]["attachments"][0]["type"] = json!("widget");
        cases.push(wrong);
        let mut wrong = history.clone();
        wrong["data"] = wrong["items"].clone();
        cases.push(wrong);
        cases.push(json!({"items":[{"id":"generic-msg","room_id":"fixture-room","deleted_at":"2026-01-02T00:00:00Z"}]}));
        cases.push(json!({"items":[],"has_more":true}));
        for bad in cases {
            let (root, worker) = server_with_workspace(
                vec![(PROFILE, p.clone()), (ROOM, r.clone()), (HISTORY, bad)],
                Some(ACCOUNT_FILE_WS),
            );
            let http = DotHttp {
                adapter: &adapter,
                account: &a,
                secret: Some(ACCOUNT_FILE_TOKEN),
                root,
            };
            assert!(
                http.resolve_account_file(&plan, &AtomicBool::new(false))
                    .is_err()
            );
            worker.join().unwrap();
        }
        let mut foreign = r.clone();
        foreign["aeon_id"] = json!("foreign");
        let (root, worker) =
            server_with_workspace(vec![(PROFILE, p), (ROOM, foreign)], Some(ACCOUNT_FILE_WS));
        let http = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some(ACCOUNT_FILE_TOKEN),
            root,
        };
        assert!(
            http.resolve_account_file(&plan, &AtomicBool::new(false))
                .is_err()
        );
        worker.join().unwrap();
    }
    #[test]
    fn account_file_alternative_default_workspace_omission_only_no_inference() {
        let (source, credentials, mut a, p, r, mut history) = account_file_fixture();
        a.dot_account_id = None;
        let mut state = Snapshot::default();
        state.add_account(a.clone()).unwrap();
        state
            .append(a.id, source.messages(a.id)[0].clone())
            .unwrap();
        let plan = account_file_plan(&state, &credentials, &a);
        let adapter = Adapter::for_account(&a).unwrap();
        let cancel = AtomicBool::new(false);
        // A newly seen explicit workspace does not authorize switching the
        // credential-default route or making a header inference.
        let (root, worker) = server(vec![
            (PROFILE, p.clone()),
            (ROOM, r.clone()),
            (HISTORY, history.clone()),
        ]);
        let http = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some(ACCOUNT_FILE_TOKEN),
            root,
        };
        assert!(http.resolve_account_file(&plan, &cancel).is_err());
        worker.join().unwrap();
        history.as_object_mut().unwrap().remove("account_id");
        let mut metadata = account_file_metadata();
        let (root, worker) = server(vec![
            (PROFILE, p.clone()),
            (ROOM, r.clone()),
            (HISTORY, history.clone()),
            (ACCOUNT_FILE_META, metadata.clone()),
        ]);
        let http = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some(ACCOUNT_FILE_TOKEN),
            root,
        };
        assert!(http.resolve_account_file(&plan, &cancel).is_err());
        worker.join().unwrap();
        metadata.as_object_mut().unwrap().remove("account_id");
        // Same opaque credential, exact DM proof and both scopes omitted:
        // default remains default, with no fallback or actual storage fetch.
        let (root, worker) = server(vec![
            (PROFILE, p),
            (ROOM, r),
            (HISTORY, history),
            (ACCOUNT_FILE_META, metadata),
        ]);
        let http = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some(ACCOUNT_FILE_TOKEN),
            root,
        };
        assert!(
            !http
                .resolve_account_file(&plan, &cancel)
                .unwrap()
                .send_bearer
        );
        worker.join().unwrap();
        assert!(state.account(a.id).unwrap().dot_account_id.is_none());
    }

    #[test]
    fn account_file_alternative_metadata_host_and_local_review_fences() {
        let (mut state, mut credentials, a, p, r, history) = account_file_fixture();
        let plan = account_file_plan(&state, &credentials, &a);
        let adapter = Adapter::for_account(&a).unwrap();
        for (key, value) in [
            ("id", json!("foreign")),
            ("file_id", json!("file_other")),
            ("room_id", json!("foreign-room")),
            ("message_id", json!("wrong-message")),
            ("profile_id", json!("foreign-profile")),
            ("attachment_id", json!("foreign-part")),
            ("account_id", json!("foreign-workspace")),
            ("workspace_id", json!("foreign-workspace")),
            (
                "download_url",
                json!("https://files.oaiusercontent.com.attacker.invalid/file"),
            ),
            (
                "download_url",
                json!("https://chatgpt.com/backend-api/files/file_fixture"),
            ),
            (
                "download_url",
                json!("https://chatgpt.com/backend-api/estuary/content?id=file_fixture"),
            ),
            (
                "download_url",
                json!("http://files.oaiusercontent.com/file_fixture"),
            ),
        ] {
            let mut metadata = account_file_metadata();
            metadata[key] = value;
            let (root, worker) = server_with_workspace(
                vec![
                    (PROFILE, p.clone()),
                    (ROOM, r.clone()),
                    (HISTORY, history.clone()),
                    (ACCOUNT_FILE_META, metadata),
                ],
                Some(ACCOUNT_FILE_WS),
            );
            let http = DotHttp {
                adapter: &adapter,
                account: &a,
                secret: Some(ACCOUNT_FILE_TOKEN),
                root,
            };
            assert!(
                http.resolve_account_file(&plan, &AtomicBool::new(false))
                    .is_err(),
                "{key}"
            );
            worker.join().unwrap();
        }
        // Prefix is eligibility only; exact local nondeleted observation,
        // single owner, credentials and generation are mandatory.
        assert!(!account_file_id("CalpicoFile_fixture"));
        assert!(!account_file_id("file_"));
        assert!(account_file_id("file-abc"));
        assert!(
            AccountFileDownloadPlan::prepare(
                &state,
                &credentials,
                a.id,
                "generic-msg",
                "file_foreign"
            )
            .is_err()
        );
        credentials.set(a.id, "changed-token".into()).unwrap();
        assert!(!plan.current(&state, &credentials));
        credentials.set(a.id, ACCOUNT_FILE_TOKEN.into()).unwrap();
        assert!(!plan.current(&state, &credentials));
        let renewed = account_file_plan(&state, &credentials, &a);
        let (root, worker) = server_with_workspace(vec![], Some(ACCOUNT_FILE_WS));
        let http = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some("wrong-token"),
            root,
        };
        assert!(
            http.resolve_account_file(&renewed, &AtomicBool::new(false))
                .is_err()
        );
        worker.join().unwrap();
        let mut alias = Account::new(
            "local alias",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        alias.remote_profile = a.remote_profile.clone();
        alias.remote_room = a.remote_room.clone();
        let mut ambiguous = state.clone();
        ambiguous.add_account(alias).unwrap();
        assert!(!renewed.current(&ambiguous, &credentials));
        let tombstone=parse_page(&a,None,32,&json!({"items":[{"id":"generic-msg","room_id":"fixture-room","deleted_at":"2026-01-02T00:00:00Z"}]})).unwrap();
        state.merge_dot_page(a.id, tombstone).unwrap();
        assert!(!renewed.current(&state, &credentials));
    }

    #[test]
    fn room_attachment_metadata_exact_opaque_id_and_room_proof_loopback() {
        let (a, p, r) = fixture();
        let mut state = Snapshot::default();
        state.add_account(a.clone()).unwrap();
        let raw = json!({"items":[{"id":"media-msg","room_id":"fixture-room","role":"assistant",
            "content":{"attachments":[{"type":"file","file_id":"CalpicoFile_fixture","file":{"id":"CalpicoFile_fixture","name":"fixture.png","mime_type":"image/png","download_url":"https://secret.invalid?sig=never-store"}}]}}]});
        let page = parse_page(&a, None, 32, &raw).unwrap();
        state.merge_dot_page(a.id, page).unwrap();
        assert!(
            !serde_json::to_string(&state)
                .unwrap()
                .contains("never-store")
        );
        assert!(
            state
                .dot_download_target(a.id, "media-msg", "../CalpicoFile_fixture")
                .is_err()
        );
        assert!(
            state
                .dot_download_target(a.id, "media-msg", "CalpicoFile_other")
                .is_err()
        );
        let target = state
            .dot_download_target(a.id, "media-msg", "CalpicoFile_fixture")
            .unwrap();
        let adapter = Adapter::for_account(&a).unwrap();
        const META: &str =
            "GET /backend-api/messaging/rooms/fixture-room/files/CalpicoFile_fixture HTTP/1.1";
        let cases = [
            (
                json!({"id":"CalpicoFile_fixture","mime_type":"IMAGE/PNG; fixture=discard","download_url":"https://files.oaiusercontent.com/attachment?sig=synthetic"}),
                Some(false),
            ),
            (
                json!({"file_id":"CalpicoFile_fixture","room_id":"fixture-room","download_url":"https://chatgpt.com/backend-api/estuary/content?id=synthetic"}),
                Some(true),
            ),
            (
                json!({"id":"CalpicoFile_fixture","file_id":"CalpicoFile_fixture","download_url":"/backend-api/estuary/content/?id=synthetic"}),
                Some(true),
            ),
            (
                json!({"id":"different","file_id":"CalpicoFile_fixture","download_url":"https://files.oaiusercontent.com/attachment"}),
                None,
            ),
            (
                json!({"id":"CalpicoFile_fixture","file_id":"different","download_url":"https://files.oaiusercontent.com/attachment"}),
                None,
            ),
            (
                json!({"id":"CalpicoFile_fixture","room_id":"wrong-room","download_url":"https://files.oaiusercontent.com/attachment"}),
                None,
            ),
            (
                json!({"download_url":"https://files.oaiusercontent.com/attachment"}),
                None,
            ),
            (
                json!({"id":"CalpicoFile_fixture","download_url":"/backend-api/estuary/elsewhere"}),
                None,
            ),
            (
                json!({"id":"CalpicoFile_fixture","download_url":"https://chatgpt.com/backend-api/files/file-unrelated"}),
                None,
            ),
            (
                json!({"id":"CalpicoFile_fixture","download_url":"https://chatgpt.com/backend-api/estuary/content/extra"}),
                None,
            ),
            (
                json!({"id":"CalpicoFile_fixture","download_url":"https://files.oaiusercontent.com.attacker.invalid/attachment"}),
                None,
            ),
            (
                json!({"id":"CalpicoFile_fixture","download_url":"//attacker.invalid/backend-api/estuary/content"}),
                None,
            ),
        ];
        for (index, (metadata, expected)) in cases.into_iter().enumerate() {
            let (root, h) = server(vec![
                (PROFILE, p.clone()),
                (ROOM, r.clone()),
                (META, metadata),
            ]);
            let http = DotHttp {
                adapter: &adapter,
                account: &a,
                secret: Some("synthetic-proof-token"),
                root,
            };
            let actual = http.resolve_download(&target, &AtomicBool::new(false));
            match expected {
                Some(auth) => {
                    let resolved = actual.unwrap();
                    assert_eq!(resolved.send_bearer, auth);
                    assert_eq!(
                        resolved.room_declared_mime.as_deref(),
                        if index == 0 { Some("image/png") } else { None }
                    );
                }
                None => assert!(actual.is_err()),
            }
            h.join().unwrap();
        }
        // Failed proof must never reach any file metadata request.
        let mut stale = r.clone();
        stale["aeon_id"] = json!("foreign-aeon");
        let (root, h) = server(vec![(PROFILE, p), (ROOM, stale)]);
        let http = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some("synthetic-proof-token"),
            root,
        };
        assert!(
            http.resolve_download(&target, &AtomicBool::new(false))
                .is_err()
        );
        h.join().unwrap();
        // Historical source stays stored but never creates a new download
        // target after exact tombstone evidence is observed.
        let before = state.messages(a.id).to_vec();
        let tombstone=parse_page(&a,None,32,&json!({"items":[{"id":"media-msg","room_id":"fixture-room","deleted_at":"2026-01-01T00:00:00Z"}]})).unwrap();
        state.merge_dot_page(a.id, tombstone).unwrap();
        assert_eq!(state.messages(a.id), before);
        assert!(
            state
                .dot_download_target(a.id, "media-msg", "CalpicoFile_fixture")
                .is_err()
        );
        // Library keeps its distinct existing route and same-origin allowlist.
        assert!(resolve_download_metadata(&json!({"file_id":"file-1","download_url":"https://chatgpt.com/backend-api/files/file-1"}),"file-1",None).unwrap().send_bearer);
        assert!(resolve_download_metadata(&json!({"file_id":"file-1","download_url":"https://chatgpt.com/backend-api/estuary/content?id=synthetic"}),"file-1",None).is_err());
    }

    #[test]
    fn library_attachment_metadata_remains_separate_loopback() {
        let (a, _, _) = fixture();
        let roster = json!({"nodes":[{"node_id":"libfile_1","file_id":"file-library","title":"fixture","node_type":"file"}],"has_more":false});
        let target = parse_library(&a, 25, &roster)
            .unwrap()
            .download_target(&a, "libfile_1", "file-library")
            .unwrap();
        let adapter = Adapter::for_account(&a).unwrap();
        let (root, h) = server(vec![
            (
                "GET /backend-api/files/library/nodes?limit=25&include_pages=true HTTP/1.1",
                roster,
            ),
            (
                "GET /backend-api/files/download/file-library HTTP/1.1",
                json!({"file_id":"file-library","download_url":"https://files.oaiusercontent.com/library?sig=fixture"}),
            ),
        ]);
        let http = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some("synthetic-proof-token"),
            root,
        };
        assert!(
            !http
                .resolve_download(&target, &AtomicBool::new(false))
                .unwrap()
                .send_bearer
        );
        h.join().unwrap();
    }
    #[test]
    fn fresh_proof_strict_participant_history_real_loopback() {
        let (a, p, r) = fixture();
        let page = json!({"items":[
            {"id":"bot-message","account_user_id":"opaque-dot-member","role":"user","content":{"text":"Bot reply"}},
            {"id":"human-message","account_user_id":"human-member","role":"assistant","content":{"text":"Human message"}}
        ]});
        let (root, h) = server(vec![(PROFILE, p), (ROOM, r), (HISTORY, page)]);
        let adapter = Adapter::for_account(&a).unwrap();
        let client = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some("synthetic-proof-token"),
            root,
        };
        let verified = client
            .verified_history_page(None, 32, &AtomicBool::new(false))
            .unwrap();
        assert_eq!(
            verified.proof().subject_hint(),
            crate::dot_room_proof::SubjectHint::Unavailable
        );
        assert_eq!(verified.page().messages().len(), 2);
        assert_eq!(verified.page().messages()[0].role, Role::User);
        assert_eq!(verified.page().messages()[1].role, Role::Assistant);
        h.join().unwrap();
        // Same raw actor would be classified as User by the legacy
        // nonempty actor heuristic, not by the new exact member mapping.
        assert_eq!(
            normalize_message(
                &json!({"id":"legacy","account_user_id":"opaque-dot-member","text":"text"}),
                "fixture-room"
            )
            .unwrap()
            .role,
            Role::User
        );
    }
    #[test]
    fn default_send_stale_or_foreign_room_stops_before_post() {
        let (a, p, r) = fixture();
        let adapter = Adapter::for_account(&a).unwrap();
        let msg = Message::new(Role::User, "explicit".into(), None, Delivery::Sending).unwrap();
        let mut wrong = r.clone();
        wrong["members"][1]["aeon_id"] = json!("another-bot");
        let (root, h) = server(vec![(PROFILE, p.clone()), (ROOM, wrong)]);
        let client = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some("synthetic-proof-token"),
            root,
        };
        assert!(
            client
                .send_text(&msg, msg.id, &AtomicBool::new(false))
                .is_err()
        );
        h.join().unwrap();
        let proof = crate::dot_room_proof::DotRoomProof::from_observed(
            &a,
            "synthetic-proof-token",
            parse_profile(&p).unwrap(),
            &r,
        )
        .unwrap();
        for (actor, accepted) in [
            (None, true),
            (Some("human-member"), true),
            (Some("opaque-dot-member"), false),
            (Some("alien"), false),
        ] {
            let mut ack =
                json!({"id":"remote","request_id":msg.id.to_string(),"room_id":"fixture-room"});
            if let Some(actor) = actor {
                ack["account_user_id"] = json!(actor);
            }
            assert_eq!(
                accepted_verified_message(&ack, &proof, msg.id).is_ok(),
                accepted
            );
            ack.as_object_mut().unwrap().remove("request_id");
            assert!(accepted_verified_message(&ack, &proof, msg.id).is_err());
        }
    }

    #[test]
    fn default_catch_up_unknown_member_on_second_page_fails_entire_scan() {
        let (a, p, r) = fixture();
        let adapter = Adapter::for_account(&a).unwrap();
        let (root, h) = server(vec![
            (PROFILE, p),
            (ROOM, r),
            (
                HISTORY,
                json!({"items":[{"id":"first","account_user_id":"opaque-dot-member","text":"first"}],"next_cursor":"explicit-token"}),
            ),
            (
                "GET /backend-api/messaging/rooms/fixture-room/messages?limit=32&after=explicit-token HTTP/1.1",
                json!({"items":[{"id":"second","account_user_id":"unknown","text":"second","role":"assistant"}]}),
            ),
        ]);
        let client = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some("synthetic-proof-token"),
            root,
        };
        assert!(
            client
                .history_catch_up(None, Id::new_v4(), &AtomicBool::new(false))
                .is_err()
        );
        h.join().unwrap();
    }

    #[test]
    fn verified_http_history_rejects_contradictory_message_aliases_atomically() {
        let (a, p, r) = fixture();
        let mut state = Snapshot::default();
        state.add_account(a.clone()).unwrap();
        let mut credentials = crate::Credentials::default();
        credentials
            .set(a.id, "synthetic-proof-token".into())
            .unwrap();
        let adapter = Adapter::for_account(&a).unwrap();
        let cancel = AtomicBool::new(false);
        let first = json!({"id":"first","account_user_id":"opaque-dot-member","text":"first"});
        let conflict = |alias: Value| {
            json!({
                "id":"second","message_id":alias,"account_user_id":"opaque-dot-member","text":"second"
            })
        };
        let before = serde_json::to_vec(&state).unwrap();
        for alias in [json!("wrong"), json!(null), json!(42)] {
            let (root, h) = server(vec![
                (PROFILE, p.clone()),
                (ROOM, r.clone()),
                (HISTORY, json!({"items":[first.clone(), conflict(alias)]})),
            ]);
            let client = DotHttp {
                adapter: &adapter,
                account: &a,
                secret: Some("synthetic-proof-token"),
                root,
            };
            let result = client
                .verified_history_page(None, 32, &cancel)
                .and_then(|page| page.merge_direct(&mut state, &credentials));
            h.join().unwrap();
            assert!(matches!(result, Err(Error::Conflict)));
            assert_eq!(serde_json::to_vec(&state).unwrap(), before);
        }
        // A valid first page (including deletion evidence) must not publish
        // any local changes when a later cursor page has an ambiguous row.
        let (root, h) = server(vec![
            (PROFILE, p.clone()),
            (ROOM, r.clone()),
            (
                HISTORY,
                json!({
                    "items":[first.clone(),{"id":"gone","deleted_at":"2026-01-01T00:00:05Z"}],
                    "next_cursor":"explicit-token"
                }),
            ),
            (
                "GET /backend-api/messaging/rooms/fixture-room/messages?limit=32&after=explicit-token HTTP/1.1",
                json!({"items":[conflict(json!("wrong"))]}),
            ),
        ]);
        let client = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some("synthetic-proof-token"),
            root,
        };
        let result = client
            .history_catch_up(None, credentials.generation(a.id).unwrap(), &cancel)
            .and_then(|scan| scan.merge_direct(&mut state, &credentials));
        h.join().unwrap();
        assert!(matches!(result, Err(Error::Conflict)));
        assert_eq!(serde_json::to_vec(&state).unwrap(), before);

        // Compatibility is unchanged for either single alias and a pair
        // that agrees exactly, including when the room is implicit in GET.
        let (root, h) = server(vec![
            (PROFILE, p),
            (ROOM, r),
            (
                HISTORY,
                json!({"items":[first,
                    {"message_id":"alias-only","account_user_id":"opaque-dot-member","text":"alias"},
                    {"id":"equal","message_id":"equal","account_user_id":"human-member","text":"equal"}
                ]}),
            ),
        ]);
        let client = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some("synthetic-proof-token"),
            root,
        };
        let merged = client
            .verified_history_page(None, 32, &cancel)
            .unwrap()
            .merge_direct(&mut state, &credentials)
            .unwrap();
        h.join().unwrap();
        assert_eq!(merged.added, 3);
        assert_eq!(state.messages(a.id).len(), 3);
    }

    #[test]
    fn verified_tombstone_only_page_retains_explicit_cursor_metadata() {
        let (a, p, r) = fixture();
        let adapter = Adapter::for_account(&a).unwrap();
        let dead = json!({"id":"gone","room_id":"fixture-room","deleted_at":"2026-01-01T00:00:05Z","content":{"text":"not imported"}});
        let (root, h) = server(vec![
            (PROFILE, p.clone()),
            (ROOM, r.clone()),
            (
                HISTORY,
                json!({"items":[dead.clone()],"next_cursor":"opaque/+cursor","prev_cursor":"other","has_more":true}),
            ),
        ]);
        let client = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some("synthetic-proof-token"),
            root,
        };
        let result = client
            .verified_history_page(None, 32, &AtomicBool::new(false))
            .unwrap();
        assert!(result.page().messages().is_empty());
        assert_eq!(result.page().tombstones().len(), 1);
        assert_eq!(result.page().tombstones()[0].remote_id(), "gone");
        assert!(result.page().has_next_cursor());
        assert!(result.page().has_previous_cursor());
        assert!(result.page().has_more());
        assert_eq!(result.page().skipped(), 0);
        let mut snap = Snapshot::default();
        snap.add_account(a.clone()).unwrap();
        assert_eq!(
            snap.merge_dot_page(a.id, result.into_parts().1)
                .unwrap()
                .updated,
            1
        );
        assert!(snap.messages(a.id).is_empty());
        assert!(snap.dot_message_deleted_at(a.id, "gone").is_some());
        h.join().unwrap();
        for invalid in [
            json!({"id":"gone","room_id":"foreign","deleted_at":"2026-01-01T00:00:05Z"}),
            json!({"id":"gone","message_id":"other","room_id":"fixture-room","deleted_at":"2026-01-01T00:00:05Z"}),
            json!({"id":"gone","room_id":"fixture-room","deleted_at":"bad"}),
            json!({"id":"gone","room_id":"fixture-room","deleted_at":null}),
        ] {
            let (root, h) = server(vec![
                (PROFILE, p.clone()),
                (ROOM, r.clone()),
                (HISTORY, json!({"items":[invalid]})),
            ]);
            let client = DotHttp {
                adapter: &adapter,
                account: &a,
                secret: Some("synthetic-proof-token"),
                root,
            };
            assert!(
                client
                    .verified_history_page(None, 32, &AtomicBool::new(false))
                    .is_err()
            );
            h.join().unwrap();
        }
    }

    #[test]
    fn stale_profile_room_or_unexpected_actor_never_falls_back() {
        let (a, p, r) = fixture();
        let adapter = Adapter::for_account(&a).unwrap();
        let mut wrong_room = r.clone();
        wrong_room["aeon_id"] = json!("wrong");
        let mut wrong_profile = p.clone();
        wrong_profile["messaging_room_id"] = json!("other-room");
        for steps in [
            vec![(PROFILE, wrong_profile)],
            vec![(PROFILE, p.clone()), (ROOM, wrong_room)],
            vec![
                (PROFILE, p.clone()),
                (ROOM, r.clone()),
                (
                    HISTORY,
                    json!({"items":[{"id":"known","account_user_id":"human-member","text":"known"},{"id":"unknown","account_user_id":"calpico-member-imposter","role":"assistant","text":"unexpected"}]}),
                ),
            ],
            vec![
                (PROFILE, p.clone()),
                (ROOM, r.clone()),
                (
                    HISTORY,
                    json!({"items":[{"id":"missing","role":"user","text":"missing actor"}]}),
                ),
            ],
        ] {
            let (root, h) = server(steps);
            let client = DotHttp {
                adapter: &adapter,
                account: &a,
                secret: Some("synthetic-proof-token"),
                root,
            };
            assert!(
                client
                    .verified_history_page(None, 32, &AtomicBool::new(false))
                    .is_err()
            );
            h.join().unwrap();
        }
    }
    #[test]
    fn verified_read_preserves_conflicting_legacy_local_role() {
        let (a, p, r) = fixture();
        let mut state = Snapshot::default();
        state.add_account(a.clone()).unwrap();
        let mut legacy = Message::new(
            Role::User,
            "Old legacy attribution".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        legacy.remote_id = Some("same-id".into());
        state.append(a.id, legacy).unwrap();
        let baseline = serde_json::to_vec(&state).unwrap();
        let proof = crate::dot_room_proof::DotRoomProof::from_observed(
            &a,
            "synthetic-proof-token",
            parse_profile(&p).unwrap(),
            &r,
        )
        .unwrap();
        let page=parse_page_with_proof(&a,None,32,&json!({"items":[{"id":"same-id","account_user_id":"opaque-dot-member","text":"Exact bot attribution"}]}),Some(&proof)).unwrap();
        assert_eq!(page.messages()[0].role, Role::Assistant);
        assert!(state.merge_dot_page(a.id, page).is_err());
        assert_eq!(serde_json::to_vec(&state).unwrap(), baseline);
    }
}

#[cfg(test)]
mod reply_send_tests {
    use super::*;
    use crate::dot_reply_send::ReplyDraft;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        thread,
        time::{Duration, Instant},
    };
    fn fixture() -> (
        tempfile::TempDir,
        crate::Store,
        Snapshot,
        crate::Credentials,
        Account,
        Id,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let store = crate::Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut a = Account::new(
            "reply fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        a.remote_profile = Some("reply-profile".into());
        a.remote_room = Some("reply-room".into());
        let mut state = Snapshot::default();
        state.add_account(a.clone()).unwrap();
        let mut target = Message::new(
            Role::Assistant,
            "Exact existing text".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        target.remote_id = Some("reply-target".into());
        target.dot_observation = crate::dot_observation::parse(
            &json!({"updated_at":"2026-01-01T00:00:02.000000003Z"}),
            None,
            None,
            None,
        )
        .unwrap();
        let id = target.id;
        state.append(a.id, target).unwrap();
        store.save(&state).unwrap();
        let mut credentials = crate::Credentials::default();
        credentials.set(a.id, "fixture-reply-token".into()).unwrap();
        (dir, store, state, credentials, a, id)
    }
    const PROFILE: &str = "GET /backend-api/tbo/reply-profile HTTP/1.1";
    const ROOM: &str = "GET /backend-api/messaging/rooms/reply-room HTTP/1.1";
    fn verified_memory_fixture() -> (
        tempfile::TempDir,
        crate::Store,
        Snapshot,
        crate::Credentials,
        Account,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let store = crate::Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut a = Account::new(
            "verified memory fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        // Select workspace *before* any local profile, room or history.
        a.set_dot_account_id("team-fixture").unwrap();
        a.remote_profile = Some("reply-profile".into());
        a.remote_room = Some("reply-room".into());
        let mut state = Snapshot::default();
        state.add_account(a.clone()).unwrap();
        let mut m = Message::new(
            Role::Assistant,
            "Exact existing text".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        m.remote_id = Some("reply-target".into());
        state.append(a.id, m).unwrap();
        store.save(&state).unwrap();
        let mut credentials = crate::Credentials::default();
        credentials.set(a.id, "fixture-reply-token".into()).unwrap();
        (dir, store, state, credentials, a)
    }
    #[test]
    fn verified_recent_memory_snapshot_loopback_text_only_and_exact_output() {
        use crate::dot_memory_snapshot::{VerifiedFastMemoryPlan, VerifiedMemoryObserved};
        let (_dir, store, mut state, mut credentials, a) = verified_memory_fixture();
        let durable_deleted = parse_page(&a,None,32,&json!({"items":[{"id":"locally-deleted","room_id":"reply-room","deleted_at":"2026-01-01T00:00:05Z"}]})).unwrap();
        state.merge_dot_page(a.id, durable_deleted).unwrap();
        store.save(&state).unwrap();
        let original = serde_json::to_vec(&state).unwrap();
        let saved = std::fs::read(store.path()).unwrap();
        let dest = tempfile::tempdir().unwrap();
        let path = dest.path().join("verified.md");
        let plan = VerifiedFastMemoryPlan::prepare(&state, &credentials, a.id, &path).unwrap();
        let (root, server) = fixture_server(vec![
            (
                "GET /backend-api/memories HTTP/1.1",
                json!({"memories":[{"content":"global memory fixture","download_url":"https://invalid.invalid/private-field"}]}),
                None,
            ),
            (PROFILE, profile(), None),
            (ROOM, room(), None),
            (
                "GET /backend-api/messaging/rooms/reply-room/messages?limit=32 HTTP/1.1",
                json!({"items":[
                {"id":"newer","room_id":"reply-room","account_user_id":"fixture-dot","text":"verified newer fixture","created_at":"2026-01-01T00:00:03.000000001Z"},
                {"id":"reply-target","room_id":"reply-room","deleted_at":"2026-01-01T00:00:04Z"},
                {"id":"locally-deleted","room_id":"reply-room","account_user_id":"fixture-dot","text":"NEVER EXPORT LOCALLY DELETED"},
                {"id":"media","room_id":"reply-room","account_user_id":"fixture-dot","content":{"attachments":[{"type":"file","file_id":"NEVER_EXPORT_FILE_ID","name":"NEVER_EXPORT_NAME.pdf"}]}},
                {"id":"empty","room_id":"reply-room","account_user_id":"fixture-human","text":""},
                {"id":"older","room_id":"reply-room","account_user_id":"fixture-human","text":"verified older fixture"}
            ],"has_more":true}),
                None,
            ),
        ]);
        let adapter = Adapter::for_account(&a).unwrap();
        let http = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some("fixture-reply-token"),
            root,
        };
        let cancel = AtomicBool::new(false);
        let global = http.account_memories(&cancel).unwrap();
        let page = http.verified_history_page(None, 32, &cancel).unwrap();
        server.join().unwrap();
        let doc = plan
            .finish(
                VerifiedMemoryObserved::fixture(global, page),
                &state,
                &credentials,
            )
            .unwrap();
        assert_eq!(doc.summary().included, 2);
        assert_eq!(doc.summary().skipped_by_parser, 1);
        assert_eq!(doc.summary().deleted, 2);
        assert_eq!(doc.summary().nontext_or_ambiguous, 1);
        assert!(doc.summary().has_more);
        let preview = doc.preview().to_owned();
        assert!(preview.contains("global memory fixture"));
        assert!(preview.contains("Verified recent selected room text"));
        assert!(preview.contains("native created-at unavailable"));
        assert!(preview.contains("native created-at Unix nanoseconds 1767225603000000001"));
        assert!(
            preview.find("verified older fixture").unwrap()
                < preview.find("verified newer fixture").unwrap()
        );
        assert!(preview.contains(crate::export::REMOTE_DELETED_NOTICE));
        for secret in [
            "Exact existing text",
            "NEVER EXPORT LOCALLY DELETED",
            "NEVER_EXPORT_FILE_ID",
            "NEVER_EXPORT_NAME.pdf",
            "private-field",
            "fixture-reply-token",
            "[Attachment only]",
        ] {
            assert!(!preview.contains(secret), "{secret}");
        }
        assert!(!path.exists());
        assert!(doc.matches(&state, &credentials, a.id));
        // A local deletion observed after rendering invalidates the preview.
        let mut changed = state.clone();
        let deletion=parse_page(&a,None,32,&json!({"items":[{"id":"newer","room_id":"reply-room","deleted_at":"2026-01-01T00:00:06Z"}]})).unwrap();
        changed.merge_dot_page(a.id, deletion).unwrap();
        assert!(!doc.matches(&changed, &credentials, a.id));
        credentials.set(a.id, "rotated".into()).unwrap();
        assert!(!doc.matches(&state, &credentials, a.id));
        // The original generation's document may not be saved after A-B-A.
        credentials.set(a.id, "fixture-reply-token".into()).unwrap();
        assert!(doc.save(&state, &credentials, true).is_err());
        assert!(!path.exists());
        assert_eq!(serde_json::to_vec(&state).unwrap(), original);
        assert_eq!(std::fs::read(store.path()).unwrap(), saved);
    }

    #[test]
    fn verified_recent_memory_snapshot_budget_and_save_one_exact_file() {
        use crate::dot_memory_snapshot::{VerifiedFastMemoryPlan, VerifiedMemoryObserved};
        let (_dir, _store, mut state, credentials, a) = verified_memory_fixture();
        let dest = tempfile::tempdir().unwrap();
        let path = dest.path().join("verified.md");
        let plan = VerifiedFastMemoryPlan::prepare(&state, &credentials, a.id, &path).unwrap();
        let newer = format!("NEWER BOUNDED {}", "N".repeat(70 * 1024));
        let older = format!("OLDER OMITTED {}", "O".repeat(70 * 1024));
        let (root, server) = fixture_server(vec![
            (
                "GET /backend-api/memories HTTP/1.1",
                json!({"memories":[]}),
                None,
            ),
            (PROFILE, profile(), None),
            (ROOM, room(), None),
            (
                "GET /backend-api/messaging/rooms/reply-room/messages?limit=32 HTTP/1.1",
                json!({"items":[
                {"id":"newer","account_user_id":"fixture-dot","text":newer},
                {"id":"older","account_user_id":"fixture-human","text":older}
            ],"has_more":false}),
                None,
            ),
        ]);
        let adapter = Adapter::for_account(&a).unwrap();
        let http = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some("fixture-reply-token"),
            root,
        };
        let cancel = AtomicBool::new(false);
        let global = http.account_memories(&cancel).unwrap();
        let page = http.verified_history_page(None, 32, &cancel).unwrap();
        server.join().unwrap();
        let doc = plan
            .finish(
                VerifiedMemoryObserved::fixture(global, page),
                &state,
                &credentials,
            )
            .unwrap();
        assert_eq!(doc.summary().included, 1);
        assert_eq!(doc.summary().omitted_by_budget, 1);
        assert!(doc.preview().contains("NEWER BOUNDED"));
        assert!(!doc.preview().contains("OLDER OMITTED"));
        let expected = doc.preview().to_owned();
        assert_eq!(doc.output_path(), path.as_path());
        doc.save(&state, &credentials, true).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), expected);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        assert!(VerifiedFastMemoryPlan::prepare(&state, &credentials, a.id, &path).is_err());
        state
            .create_owned_room("Fixture group", vec![a.id], crate::RoomMode::Manual)
            .unwrap();
        assert!(
            VerifiedFastMemoryPlan::prepare(
                &state,
                &credentials,
                a.id,
                &dest.path().join("blocked.md")
            )
            .is_err()
        );
    }

    const AROUND: &str = "GET /backend-api/messaging/rooms/reply-room/messages?limit=32&around=reply-target HTTP/1.1";
    const SEND: &str = "POST /backend-api/messaging/rooms/reply-room/messages HTTP/1.1";
    fn profile() -> Value {
        json!({"id":"reply-profile","display_name":"Fixture","messaging_room_id":"reply-room","status":"active"})
    }
    fn room() -> Value {
        json!({"type":"DM","app_source":"chatgpt:messaging","id":"reply-room","aeon_id":"reply-profile","members":[{"account_user_id":"fixture-dot","aeon_id":"reply-profile"},{"account_user_id":"fixture-human"}]})
    }
    fn target() -> Value {
        json!({"id":"reply-target","room_id":"reply-room","account_user_id":"fixture-dot","text":"Exact existing text"})
    }
    fn fixture_server(
        steps: Vec<(&'static str, Value, Option<Value>)>,
    ) -> (url::Url, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let root = url::Url::parse(&format!(
            "http://{}/backend-api",
            listener.local_addr().unwrap()
        ))
        .unwrap();
        let worker = thread::spawn(move || {
            for (expected, doc, body) in steps {
                let since = Instant::now();
                let mut tcp = loop {
                    match listener.accept() {
                        Ok((s, _)) => break s,
                        Err(e)
                            if e.kind() == std::io::ErrorKind::WouldBlock
                                && since.elapsed() < Duration::from_secs(8) =>
                        {
                            thread::sleep(Duration::from_millis(5))
                        }
                        Err(e) => panic!("{e}"),
                    }
                };
                tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut reader = BufReader::new(&mut tcp);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                assert_eq!(line.trim(), expected);
                let (mut auth, mut len) = (false, 0usize);
                loop {
                    line.clear();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" {
                        break;
                    }
                    assert!(!line.is_empty());
                    auth |=
                        line.eq_ignore_ascii_case("authorization: Bearer fixture-reply-token\r\n");
                    if let Some(raw) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        len = raw.trim().parse().unwrap();
                    }
                }
                assert!(auth);
                assert!(len <= MAX_TEXT + 2048);
                let mut bytes = vec![0; len];
                reader.read_exact(&mut bytes).unwrap();
                if let Some(expected) = body {
                    assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), expected);
                } else {
                    assert!(bytes.is_empty());
                }
                let body = doc.to_string();
                write!(tcp,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
            }
            let end = Instant::now() + Duration::from_millis(100);
            while Instant::now() < end {
                assert!(
                    listener.accept().is_err(),
                    "unexpected retry/fallback request"
                );
                thread::sleep(Duration::from_millis(5));
            }
        });
        (root, worker)
    }
    fn reply_challenge_server(marker: bool) -> (url::Url, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let root = url::Url::parse(&format!(
            "http://{}/backend-api",
            listener.local_addr().unwrap()
        ))
        .unwrap();
        let worker = thread::spawn(move || {
            let start = Instant::now();
            let mut tcp = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && start.elapsed() < Duration::from_secs(8) =>
                    {
                        thread::sleep(Duration::from_millis(5))
                    }
                    Err(e) => panic!("{e}"),
                }
            };
            tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut reader = BufReader::new(&mut tcp);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert_eq!(line.trim(), PROFILE);
            let mut auth = false;
            loop {
                line.clear();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" {
                    break;
                }
                assert!(!line.is_empty());
                auth |= line.trim() == "authorization: Bearer fixture-reply-token"
                    || line.trim() == "Authorization: Bearer fixture-reply-token";
            }
            assert!(auth);
            let header = if marker {
                "cf-mitigated: challenge\r\n"
            } else {
                ""
            };
            write!(
                tcp,
                "HTTP/1.1 403 Forbidden\r\n{header}Content-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
            drop(tcp);
            let until = Instant::now() + Duration::from_millis(100);
            while Instant::now() < until {
                assert!(listener.accept().is_err(), "unexpected retry/fallback");
                thread::sleep(Duration::from_millis(5));
            }
        });
        (root, worker)
    }

    #[test]
    fn atomic_plain_reply_challenge_exact_current_or_no_write() {
        use crate::active_route::{RouteUse, WorkerRoutePin};
        for mode in [
            "current",
            "generic403",
            "stale-target",
            "stale-row",
            "credential",
            "foreign-lease",
            "cancelled",
            "stale-disk",
        ] {
            let (_dir, store, mut state, mut creds, a, target) = fixture();
            let mut other = a.clone();
            other.id = Id::new_v4();
            other.remote_room = Some("other-fixture-room".into());
            state.add_account(other.clone()).unwrap();
            let first = state
                .add_schedule(
                    crate::schedule::Schedule::new(a.clone(), "first", "prompt", 0, 1, Some(10))
                        .unwrap(),
                )
                .unwrap();
            let second = state
                .add_schedule(
                    crate::schedule::Schedule::new(other, "other", "prompt", 0, 1, Some(10))
                        .unwrap(),
                )
                .unwrap();
            store.save(&state).unwrap();
            let pin = WorkerRoutePin::capture(&state, &creds, a.id, RouteUse::Direct).unwrap();
            let lease = pin.cancellation();
            let draft = ReplyDraft::prepare(&state, &creds, a.id, target).unwrap();
            let claim = store
                .claim_dot_reply(&mut state, &creds, draft, "Literal reply".into(), false)
                .unwrap();
            let expected = claim.message().clone();
            let (root, witness) = reply_challenge_server(mode != "generic403");
            let adapter = Adapter::for_account(&a).unwrap();
            let http = DotHttp {
                adapter: &adapter,
                account: &a,
                secret: Some("fixture-reply-token"),
                root,
            };
            let result = http.send_reply(&claim, &lease);
            witness.join().unwrap();
            if mode == "generic403" {
                assert!(matches!(&result, Err(Error::Http(403))));
            } else {
                assert!(matches!(&result, Err(Error::DotChallenge)));
            }
            let completion = claim.complete_fixture(result);
            if mode == "credential" {
                creds.set(a.id, "replacement-token".into()).unwrap();
            }
            if mode == "cancelled" {
                lease.store(true, std::sync::atomic::Ordering::Release);
            }
            if mode == "stale-target" {
                state.conversations.get_mut(&a.id).unwrap().messages[0]
                    .text
                    .push('!');
            }
            if mode == "stale-row" {
                state
                    .conversations
                    .get_mut(&a.id)
                    .unwrap()
                    .messages
                    .last_mut()
                    .unwrap()
                    .text
                    .push('!');
            }
            if mode == "stale-disk" {
                let mut disk: Snapshot =
                    serde_json::from_slice(&std::fs::read(store.path()).unwrap()).unwrap();
                disk.schedules
                    .iter_mut()
                    .find(|s| s.id == first)
                    .unwrap()
                    .name = "external fixture".into();
                std::fs::write(store.path(), serde_json::to_vec(&disk).unwrap()).unwrap();
            }
            let foreign = std::sync::Arc::new(AtomicBool::new(false));
            let current_lease = if mode == "foreign-lease" {
                &foreign
            } else {
                &lease
            };
            let before = std::fs::read(store.path()).unwrap();
            let finish = |state: &mut Snapshot| {
                store.finish_dot_reply_challenge(
                    state,
                    &creds,
                    &pin,
                    Some(current_lease),
                    &completion,
                )
            };
            let result = finish(&mut state);
            if mode == "current" {
                assert_eq!(result.unwrap(), 1);
                let mut unknown = expected.clone();
                unknown.delivery = Delivery::Unknown;
                assert_eq!(state.messages(a.id).last(), Some(&unknown));
                assert!(
                    state
                        .schedules
                        .iter()
                        .find(|s| s.id == first)
                        .unwrap()
                        .next_at_ms
                        .is_none()
                );
                let committed = std::fs::read(store.path()).unwrap();
                let disk: Snapshot = serde_json::from_slice(&committed).unwrap();
                assert_eq!(disk.messages(a.id), state.messages(a.id));
                assert_eq!(disk.schedules, state.schedules);
                assert!(finish(&mut state).is_err());
                assert_eq!(std::fs::read(store.path()).unwrap(), committed);
            } else {
                assert!(result.is_err(), "{mode}");
                assert_eq!(std::fs::read(store.path()).unwrap(), before);
                assert!(
                    state
                        .schedules
                        .iter()
                        .find(|s| s.id == first)
                        .unwrap()
                        .next_at_ms
                        .is_some()
                );
            }
            assert!(
                state
                    .schedules
                    .iter()
                    .find(|s| s.id == second)
                    .unwrap()
                    .next_at_ms
                    .is_some()
            );
        }
    }

    #[test]
    fn exact_reply_send_one_post_and_missing_or_wrong_echo_unknown() {
        for mode in ["exact", "missing", "wrong"] {
            let (_dir, store, mut state, credentials, a, target_id) = fixture();
            let draft = ReplyDraft::prepare(&state, &credentials, a.id, target_id).unwrap();
            let claim = store
                .claim_dot_reply(
                    &mut state,
                    &credentials,
                    draft,
                    "Literal reply".into(),
                    false,
                )
                .unwrap();
            let durable: Snapshot =
                serde_json::from_slice(&std::fs::read(store.path()).unwrap()).unwrap();
            assert_eq!(durable.messages(a.id).last(), Some(claim.message()));
            assert_eq!(claim.message().delivery, Delivery::Sending);
            assert!(claim.message().dot_reply_send.is_some());
            let rid = claim.message().id.to_string();
            let body = json!({"content":{"text":"Literal reply","attachments":[]},"request_id":rid,"idempotency_token":rid,"reply_to":{"message_id":"reply-target"}});
            let mut ack = json!({"id":"sent-reply","request_id":rid,"room_id":"reply-room","account_user_id":"fixture-human"});
            if mode != "missing" {
                ack["reply_to"] =
                    json!({"message_id":if mode=="exact"{"reply-target"}else{"other"}});
            }
            let (root, h) = fixture_server(vec![
                (PROFILE, profile(), None),
                (ROOM, room(), None),
                (AROUND, json!({"items":[target()]}), None),
                (SEND, ack, Some(body)),
            ]);
            let adapter = Adapter::for_account(&a).unwrap();
            let http = DotHttp {
                adapter: &adapter,
                account: &a,
                secret: Some("fixture-reply-token"),
                root,
            };
            // Ordinary send cannot reinterpret marked row.
            assert!(
                http.send_text(claim.message(), claim.message().id, &AtomicBool::new(false))
                    .is_err()
            );
            assert!(
                adapter
                    .send(
                        &a,
                        Some("fixture-reply-token"),
                        state.messages(a.id),
                        claim.message().id,
                        &AtomicBool::new(false)
                    )
                    .is_err()
            );
            let result = http.send_reply(&claim, &AtomicBool::new(false));
            assert_eq!(result.is_ok(), mode == "exact");
            h.join().unwrap();
            let delivery = store
                .finish_dot_reply(&mut state, &credentials, claim.complete_fixture(result))
                .unwrap();
            assert_eq!(
                delivery,
                if mode == "exact" {
                    Delivery::Accepted
                } else {
                    Delivery::Unknown
                }
            );
            assert_eq!(
                state.messages(a.id).last().unwrap().remote_id.as_deref(),
                (mode == "exact").then_some("sent-reply")
            );
        }
    }
    #[test]
    fn stale_reply_target_readback_refuses_post_and_never_retries() {
        let mut deleted = target();
        deleted["deleted_at"] = json!("2026-01-01T00:00:01Z");
        let mut alien = target();
        alien["account_user_id"] = json!("unknown");
        let mut changed = target();
        changed["text"] = json!("Different text");
        let mut foreign = target();
        foreign["room_id"] = json!("other-room");
        // Same text/role/attachment list is insufficient when the explicit
        // around-read revision is older than the approved local target.
        let mut older = target();
        older["updated_at"] = json!("2026-01-01T00:00:02.000000002Z");
        let mut malformed = target();
        malformed["updated_at"] = json!("not-a-revision");
        for page in [
            json!({"items":[]}),
            json!({"items":[deleted]}),
            json!({"items":[alien]}),
            json!({"items":[changed]}),
            json!({"items":[foreign]}),
            json!({"items":[older]}),
            json!({"items":[malformed]}),
            json!({"items":[target(),target()]}),
        ] {
            let (_dir, store, mut state, credentials, a, target_id) = fixture();
            let draft = ReplyDraft::prepare(&state, &credentials, a.id, target_id).unwrap();
            let claim = store
                .claim_dot_reply(&mut state, &credentials, draft, "Reply".into(), false)
                .unwrap();
            let (root, h) = fixture_server(vec![
                (PROFILE, profile(), None),
                (ROOM, room(), None),
                (AROUND, page, None),
            ]);
            let adapter = Adapter::for_account(&a).unwrap();
            let http = DotHttp {
                adapter: &adapter,
                account: &a,
                secret: Some("fixture-reply-token"),
                root,
            };
            let result = http.send_reply(&claim, &AtomicBool::new(false));
            assert!(result.is_err());
            h.join().unwrap();
            assert_eq!(
                store
                    .finish_dot_reply(&mut state, &credentials, claim.complete_fixture(result))
                    .unwrap(),
                Delivery::Unknown
            );
        }
    }
    #[test]
    fn stale_local_reply_review_never_claims_and_restart_is_unknown() {
        let (_dir, store, mut state, mut credentials, a, target_id) = fixture();
        let draft = ReplyDraft::prepare(&state, &credentials, a.id, target_id).unwrap();
        credentials.set(a.id, "replacement-token".into()).unwrap();
        let bytes = std::fs::read(store.path()).unwrap();
        assert!(
            store
                .claim_dot_reply(&mut state, &credentials, draft, "Reply".into(), false)
                .is_err()
        );
        assert_eq!(std::fs::read(store.path()).unwrap(), bytes);
        let draft = ReplyDraft::prepare(&state, &credentials, a.id, target_id).unwrap();
        state.conversations.get_mut(&a.id).unwrap().messages[0].text = "Changed".into();
        assert!(
            store
                .claim_dot_reply(&mut state, &credentials, draft, "Reply".into(), false)
                .is_err()
        );
        let draft = ReplyDraft::prepare(&state, &credentials, a.id, target_id).unwrap();
        let claim = store
            .claim_dot_reply(&mut state, &credentials, draft, "Reply".into(), false)
            .unwrap();
        let recovered = store.load().unwrap();
        assert_eq!(
            recovered.messages(a.id).last().unwrap().delivery,
            Delivery::Unknown
        );
        assert!(
            recovered
                .messages(a.id)
                .last()
                .unwrap()
                .dot_reply_send
                .is_some()
        );
        assert_eq!(
            recovered.messages(a.id).last().unwrap().id,
            claim.message().id
        );
    }
    fn unknown_claim(
        store: &crate::Store,
        state: &mut Snapshot,
        credentials: &crate::Credentials,
        a: &Account,
        target: Id,
    ) -> Id {
        let draft = ReplyDraft::prepare(state, credentials, a.id, target).unwrap();
        let claim = store
            .claim_dot_reply(state, credentials, draft, "Literal reply".into(), false)
            .unwrap();
        let id = claim.message().id;
        assert_eq!(
            store
                .finish_dot_reply(
                    state,
                    credentials,
                    claim.complete_fixture(Err(Error::Transport))
                )
                .unwrap(),
            Delivery::Unknown
        );
        id
    }
    fn observed_reply(id: Id) -> Value {
        json!({"id":"remote-reply","room_id":"reply-room","account_user_id":"fixture-human","request_id":id.to_string(),
            "content":{"text":"Literal reply","attachments":[]},"reply_to":{"message_id":"reply-target"},
            "created_at":"2026-01-01T00:00:03Z"})
    }
    const HISTORY: &str = "GET /backend-api/messaging/rooms/reply-room/messages?limit=32 HTTP/1.1";
    const HISTORY_NEXT: &str =
        "GET /backend-api/messaging/rooms/reply-room/messages?limit=32&after=next-page HTTP/1.1";
    #[test]
    fn verified_http_history_reconciles_only_exact_unknown_reply_durably() {
        let (_dir, store, mut state, credentials, a, target_id) = fixture();
        let id = unknown_claim(&store, &mut state, &credentials, &a, target_id);
        state = store.load().unwrap();
        let prior = state
            .messages(a.id)
            .iter()
            .find(|m| m.id == id)
            .unwrap()
            .clone();
        let (root, h) = fixture_server(vec![
            (PROFILE, profile(), None),
            (ROOM, room(), None),
            (
                HISTORY,
                json!({"items":[observed_reply(id)],"has_more":false}),
                None,
            ),
        ]);
        let adapter = Adapter::for_account(&a).unwrap();
        let http = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some("fixture-reply-token"),
            root,
        };
        let scan = http
            .history_catch_up(
                None,
                credentials.generation(a.id).unwrap(),
                &AtomicBool::new(false),
            )
            .unwrap();
        h.join().unwrap();
        assert_eq!(
            scan.merge_direct(&mut state, &credentials).unwrap(),
            Merge {
                added: 0,
                updated: 1
            }
        );
        let row = state.messages(a.id).iter().find(|m| m.id == id).unwrap();
        assert_eq!(row.delivery, Delivery::Accepted);
        assert_eq!(row.remote_id.as_deref(), Some("remote-reply"));
        assert_eq!(row.dot_reply_send, prior.dot_reply_send);
        assert_eq!(row.text, prior.text);
        assert!(row.dot_observation.as_ref().unwrap().reply.is_some());
        assert_eq!(state.messages(a.id).len(), 2);
        store.save(&state).unwrap();
        assert_eq!(
            store
                .load()
                .unwrap()
                .messages(a.id)
                .iter()
                .find(|m| m.id == id),
            Some(row)
        );
        // Subsequent observations merge by the already-bound remote ID and cannot create a duplicate.
        let (root, h) = fixture_server(vec![
            (PROFILE, profile(), None),
            (ROOM, room(), None),
            (
                HISTORY,
                json!({"items":[observed_reply(id)],"has_more":false}),
                None,
            ),
        ]);
        let http = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some("fixture-reply-token"),
            root,
        };
        let verified = http
            .verified_history_page(None, 32, &AtomicBool::new(false))
            .unwrap();
        h.join().unwrap();
        assert_eq!(
            verified.merge_direct(&mut state, &credentials).unwrap(),
            Merge::default()
        );
        assert_eq!(state.messages(a.id).len(), 2);
    }
    #[test]
    fn passive_reply_reconciliation_refuses_incomplete_conflicting_or_unproven_evidence() {
        // Every case uses a separate durable Unknown claim.
        for mode in [
            "wrong-request",
            "wrong-target",
            "wrong-text",
            "missing-attachments",
            "missing-room",
            "assistant",
            "no-relation",
            "duplicate-request",
            "deleted-target-later",
            "duplicate-request-later",
            "incomplete",
            "legacy",
            "verified-generic",
            "group-owner",
            "stale-credential",
            "known-remote",
            "changed-target",
            "sending",
        ] {
            let (_dir, store, mut state, mut credentials, a, target_id) = fixture();
            let id = if mode == "sending" {
                let draft = ReplyDraft::prepare(&state, &credentials, a.id, target_id).unwrap();
                store
                    .claim_dot_reply(
                        &mut state,
                        &credentials,
                        draft,
                        "Literal reply".into(),
                        false,
                    )
                    .unwrap()
                    .message()
                    .id
            } else {
                unknown_claim(&store, &mut state, &credentials, &a, target_id)
            };
            let mut raw = observed_reply(id);
            let mut extra = None;
            match mode {
                "wrong-request" => raw["request_id"] = json!(Id::new_v4().to_string()),
                "wrong-target" => raw["reply_to"]["message_id"] = json!("other-target"),
                "wrong-text" => raw["content"]["text"] = json!("Other text"),
                "missing-attachments" => {
                    raw["content"]
                        .as_object_mut()
                        .unwrap()
                        .remove("attachments");
                }
                "missing-room" => {
                    raw.as_object_mut().unwrap().remove("room_id");
                }
                "assistant" => raw["account_user_id"] = json!("fixture-dot"),
                "no-relation" => {
                    raw.as_object_mut().unwrap().remove("reply_to");
                }
                "duplicate-request" | "duplicate-request-later" => {
                    let mut second = raw.clone();
                    second["id"] = json!("competing-reply");
                    extra = Some(second);
                }
                "deleted-target-later" => {
                    extra = Some(
                        json!({"id":"reply-target","room_id":"reply-room","deleted_at":"2026-01-01T00:00:04Z"}),
                    )
                }
                "known-remote" => {
                    let mut row =
                        Message::new(Role::User, "Prior copy".into(), None, Delivery::Accepted)
                            .unwrap();
                    row.remote_id = Some("remote-reply".into());
                    state.append(a.id, row).unwrap();
                }
                "changed-target" => {
                    state
                        .conversations
                        .get_mut(&a.id)
                        .unwrap()
                        .messages
                        .iter_mut()
                        .find(|m| m.id == target_id)
                        .unwrap()
                        .text = "Changed local target".into();
                }
                _ => {}
            }
            if mode == "legacy" {
                let page = parse_page(&a, None, 32, &json!({"items":[raw]})).unwrap();
                state.merge_dot_page(a.id, page).unwrap();
            } else {
                let mut items = vec![raw];
                if mode == "duplicate-request" {
                    items.push(extra.take().unwrap());
                }
                let mut response = json!({"items":items,"has_more":false});
                if extra.is_some() {
                    response["has_more"] = json!(true);
                    response["next_cursor"] = json!("next-page");
                }
                if mode == "incomplete" {
                    response["has_more"] = json!(true);
                }
                let mut steps = vec![
                    (PROFILE, profile(), None),
                    (ROOM, room(), None),
                    (HISTORY, response, None),
                ];
                if let Some(extra) = extra {
                    steps.push((
                        HISTORY_NEXT,
                        json!({"items":[extra],"has_more":false}),
                        None,
                    ));
                }
                let (root, h) = fixture_server(steps);
                let adapter = Adapter::for_account(&a).unwrap();
                let http = DotHttp {
                    adapter: &adapter,
                    account: &a,
                    secret: Some("fixture-reply-token"),
                    root,
                };
                if mode == "verified-generic" {
                    let (_, page) = http
                        .verified_history_page(None, 32, &AtomicBool::new(false))
                        .unwrap()
                        .into_parts();
                    h.join().unwrap();
                    state.merge_dot_page(a.id, page).unwrap();
                    assert_eq!(
                        state
                            .messages(a.id)
                            .iter()
                            .find(|m| m.id == id)
                            .unwrap()
                            .delivery,
                        Delivery::Unknown
                    );
                    continue;
                }
                let scan = http
                    .history_catch_up(
                        None,
                        credentials.generation(a.id).unwrap(),
                        &AtomicBool::new(false),
                    )
                    .unwrap();
                h.join().unwrap();
                if mode == "group-owner" {
                    state
                        .create_owned_room("group", vec![a.id], crate::RoomMode::Manual)
                        .unwrap();
                }
                if mode == "stale-credential" {
                    credentials.remove(a.id);
                    credentials.set(a.id, "fixture-reply-token".into()).unwrap();
                }
                let result = scan.merge_direct(&mut state, &credentials);
                if matches!(mode, "stale-credential" | "group-owner") {
                    assert!(result.is_err());
                } else {
                    result.unwrap();
                }
            }
            let local = state.messages(a.id).iter().find(|m| m.id == id).unwrap();
            assert_eq!(
                local.delivery,
                if mode == "sending" {
                    Delivery::Sending
                } else {
                    Delivery::Unknown
                },
                "{mode}"
            );
            assert!(local.remote_id.is_none(), "{mode}");
        }
    }
    #[test]
    fn explicit_verified_page_reconciles_unknown_but_changed_credential_does_not() {
        for changed in [false, true] {
            let (_dir, store, mut state, mut credentials, a, target_id) = fixture();
            let id = unknown_claim(&store, &mut state, &credentials, &a, target_id);
            let (root, h) = fixture_server(vec![
                (PROFILE, profile(), None),
                (ROOM, room(), None),
                (
                    HISTORY,
                    json!({"items":[observed_reply(id)],"has_more":false}),
                    None,
                ),
            ]);
            let adapter = Adapter::for_account(&a).unwrap();
            let http = DotHttp {
                adapter: &adapter,
                account: &a,
                secret: Some("fixture-reply-token"),
                root,
            };
            let verified = http
                .verified_history_page(None, 32, &AtomicBool::new(false))
                .unwrap();
            h.join().unwrap();
            if changed {
                credentials.set(a.id, "replacement-fixture".into()).unwrap();
            }
            let result = verified.merge_direct(&mut state, &credentials);
            assert_eq!(result.is_ok(), !changed);
            let row = state.messages(a.id).iter().find(|m| m.id == id).unwrap();
            assert_eq!(
                row.delivery,
                if changed {
                    Delivery::Unknown
                } else {
                    Delivery::Accepted
                }
            );
        }
    }
    /// Real loopback read only; exact profile, DM proof, one history GET.
    fn read_reply_window(
        a: &Account,
        credentials: &crate::Credentials,
        body: Value,
    ) -> crate::dot_history_cursor::HistoryCatchUp {
        let (root, h) = fixture_server(vec![
            (PROFILE, profile(), None),
            (ROOM, room(), None),
            (HISTORY, body, None),
        ]);
        let adapter = Adapter::for_account(a).unwrap();
        let http = DotHttp {
            adapter: &adapter,
            account: a,
            secret: Some("fixture-reply-token"),
            root,
        };
        let scan = http
            .history_catch_up(
                None,
                credentials.generation(a.id).unwrap(),
                &AtomicBool::new(false),
            )
            .unwrap();
        h.join().unwrap();
        scan
    }
    fn outbox_match(
        state: &Snapshot,
        account: Id,
        message: Id,
    ) -> Option<crate::dot_reply_send::ExistingHistoryMatchDisplay> {
        state
            .dot_outbox(account, 0, 100, true)
            .unwrap()
            .records
            .into_iter()
            .find(|r| r.id == message)
            .unwrap()
            .existing_reply_history
    }
    #[test]
    fn later_exact_existing_history_annotates_unknown_without_rewriting_either_record() {
        use crate::dot_reply_send::ExistingHistoryMatchDisplay::{
            HistoricalMatchUnavailable, MatchingRowVisible,
        };
        let (_dir, store, mut state, credentials, a, target_id) = fixture();
        let id = unknown_claim(&store, &mut state, &credentials, &a, target_id);
        let raw = observed_reply(id);
        // Initial incomplete GET keeps both distinct records.
        assert_eq!(
            read_reply_window(
                &a,
                &credentials,
                json!({"items":[raw.clone()],"has_more":true})
            )
            .merge_direct(&mut state, &credentials)
            .unwrap(),
            Merge {
                added: 1,
                updated: 0
            }
        );
        store.save(&state).unwrap();
        state = store.load().unwrap();
        let canonical = state
            .messages(a.id)
            .iter()
            .find(|m| m.remote_id.as_deref() == Some("remote-reply"))
            .unwrap()
            .clone();
        let unknown = state
            .messages(a.id)
            .iter()
            .find(|m| m.id == id)
            .unwrap()
            .clone();
        assert_ne!(canonical.id, unknown.id);
        assert_eq!(outbox_match(&state, a.id, id), None);
        // Later complete verified GET provides exact correlation, but not
        // a direct POST ACK or proof of the earlier local row's origin.
        assert_eq!(
            read_reply_window(
                &a,
                &credentials,
                json!({"items":[raw.clone()],"has_more":false})
            )
            .merge_direct(&mut state, &credentials)
            .unwrap(),
            Merge {
                added: 0,
                updated: 1
            }
        );
        assert_eq!(state.messages(a.id).len(), 3);
        assert_eq!(
            state.messages(a.id).iter().find(|m| m.id == canonical.id),
            Some(&canonical)
        );
        let local = state.messages(a.id).iter().find(|m| m.id == id).unwrap();
        assert_eq!(local.delivery, Delivery::Unknown);
        assert!(local.remote_id.is_none());
        let mut restored = local.clone();
        restored.dot_reply_send = unknown.dot_reply_send.clone();
        assert_eq!(restored, unknown);
        assert_eq!(outbox_match(&state, a.id, id), Some(MatchingRowVisible));
        let record = state
            .dot_outbox(a.id, 0, 100, true)
            .unwrap()
            .records
            .into_iter()
            .find(|r| r.id == id)
            .unwrap();
        assert_eq!(record.state, crate::dot_outbox::OutboxState::Unknown);
        assert!(record.remote_id.is_none());
        assert_eq!(
            crate::workspace_status::summarize(&state, []).attention_records,
            1
        );
        store.save(&state).unwrap();
        state = store.load().unwrap();
        assert_eq!(outbox_match(&state, a.id, id), Some(MatchingRowVisible));
        let saved = serde_json::to_vec(&state).unwrap();
        assert_eq!(
            read_reply_window(&a, &credentials, json!({"items":[raw],"has_more":false}))
                .merge_direct(&mut state, &credentials)
                .unwrap(),
            Merge::default()
        );
        assert_eq!(serde_json::to_vec(&state).unwrap(), saved);
        // Later deletion retains historical annotation but not a live match.
        read_reply_window(&a,&credentials,json!({"items":[{"id":"remote-reply","room_id":"reply-room","deleted_at":"2026-01-01T00:00:05Z"}],"has_more":false})).merge_direct(&mut state,&credentials).unwrap();
        assert_eq!(
            outbox_match(&state, a.id, id),
            Some(HistoricalMatchUnavailable)
        );
        assert_eq!(state.messages(a.id).len(), 3);
        assert_eq!(
            state
                .messages(a.id)
                .iter()
                .find(|m| m.id == id)
                .unwrap()
                .delivery,
            Delivery::Unknown
        );
        // Tampering with the new local receipt is rejected, not a send authorization.
        let mut encoded = serde_json::to_value(&state).unwrap();
        let rows = encoded["conversations"][a.id.to_string()]["messages"]
            .as_array_mut()
            .unwrap();
        let local = rows.iter_mut().find(|m| m["id"] == id.to_string()).unwrap();
        local["dot_reply_send"]["existing_history_match"]["canonical_local_id"] =
            json!(Id::new_v4());
        let tampered: Snapshot = serde_json::from_value(encoded).unwrap();
        assert!(tampered.validate().is_err());
    }
    #[test]
    fn competing_or_stale_existing_history_match_stays_unannotated() {
        for mode in [
            "different-text",
            "different-relation",
            "older-revision",
            "missing-revision",
            "prior-reviewed",
            "group-owned",
            "duplicate-request",
            "incomplete",
            "competing-journal",
            "legacy-merge",
            "target-deleted",
            "older-creation",
            "canonical-attachment",
        ] {
            let (_dir, store, mut state, credentials, a, target_id) = fixture();
            let id = unknown_claim(&store, &mut state, &credentials, &a, target_id);
            let mut raw = observed_reply(id);
            // Ordinary incomplete history row is not a proof of send origin.
            let mut previous = raw.clone();
            match mode {
                "different-text" => previous["content"]["text"] = json!("Other text"),
                "different-relation" => previous["reply_to"]["message_id"] = json!("other-target"),
                "older-revision" | "missing-revision" => {
                    previous["updated_at"] = json!("2026-01-01T00:00:06Z")
                }
                "older-creation" => previous["created_at"] = json!("2026-01-01T00:00:04Z"),
                "canonical-attachment" => {
                    previous["content"]["attachments"] = json!([{"file_id":"file-one"}])
                }
                _ => {}
            }
            read_reply_window(
                &a,
                &credentials,
                json!({"items":[previous],"has_more":true}),
            )
            .merge_direct(&mut state, &credentials)
            .unwrap();
            if mode == "older-revision" {
                raw["updated_at"] = json!("2026-01-01T00:00:05Z");
            }
            let mut other = None;
            if mode == "competing-journal" {
                read_reply_window(
                    &a,
                    &credentials,
                    json!({"items":[raw.clone()],"has_more":false}),
                )
                .merge_direct(&mut state, &credentials)
                .unwrap();
                assert!(outbox_match(&state, a.id, id).is_some());
                let competing = unknown_claim(&store, &mut state, &credentials, &a, target_id);
                raw["request_id"] = json!(competing.to_string());
                other = Some(competing);
            }
            if mode == "prior-reviewed" {
                store
                    .archive_dot_unknown(&mut state, a.id, id, true)
                    .unwrap();
            }
            if mode == "target-deleted" {
                read_reply_window(&a,&credentials,json!({"items":[{"id":"reply-target","room_id":"reply-room","deleted_at":"2026-01-01T00:00:05Z"}],"has_more":false})).merge_direct(&mut state,&credentials).unwrap();
            }
            let mut items = vec![raw.clone()];
            if mode == "duplicate-request" {
                let mut duplicate = raw.clone();
                duplicate["id"] = json!("duplicate-reply");
                items.push(duplicate);
            }
            let body = json!({"items":items,"has_more":mode=="incomplete"});
            let scan = read_reply_window(&a, &credentials, body.clone());
            if mode == "group-owned" {
                state
                    .create_owned_room("fixture-group", vec![a.id], crate::RoomMode::Manual)
                    .unwrap();
                assert!(scan.merge_direct(&mut state, &credentials).is_err());
                let local = state.messages(a.id).iter().find(|m| m.id == id).unwrap();
                assert!(
                    local
                        .dot_reply_send
                        .as_ref()
                        .unwrap()
                        .existing_history_match_key()
                        .is_none()
                );
                continue;
            }
            if mode == "legacy-merge" {
                let page = parse_page(&a, None, 32, &body).unwrap();
                state.merge_dot_page(a.id, page).unwrap();
            } else if mode == "older-creation" {
                // A contradictory verified creation time now rejects the
                // entire observation, not just the correlation annotation.
                let before = serde_json::to_vec(&state).unwrap();
                assert!(matches!(
                    scan.merge_direct(&mut state, &credentials),
                    Err(Error::Conflict)
                ));
                assert_eq!(serde_json::to_vec(&state).unwrap(), before);
            } else {
                scan.merge_direct(&mut state, &credentials).unwrap();
            }
            let check = other.unwrap_or(id);
            assert_eq!(outbox_match(&state, a.id, check), None, "{mode}");
            assert_eq!(
                state
                    .messages(a.id)
                    .iter()
                    .find(|m| m.id == check)
                    .unwrap()
                    .delivery,
                Delivery::Unknown,
                "{mode}"
            );
        }
    }
    mod older_history_tests {
        use super::*;
        use crate::dot_history_older::{OlderHistoryScope, oldest_direct_history_anchor};
        const BEFORE_ANCHOR: &str = "GET /backend-api/messaging/rooms/reply-room/messages?limit=32&before=reply-target HTTP/1.1";
        const BEFORE_OLDER: &str = "GET /backend-api/messaging/rooms/reply-room/messages?limit=32&before=older-row HTTP/1.1";
        const ANCHOR_DATE: &str = "2026-01-02T00:00:10Z";
        const OLDER_DATE: &str = "2026-01-02T00:00:01Z";
        const LATER_DATE: &str = "2026-01-02T00:00:20Z";
        fn ms(s: &str) -> u64 {
            u64::try_from(
                OffsetDateTime::parse(s, &Rfc3339)
                    .unwrap()
                    .unix_timestamp_nanos()
                    / 1_000_000,
            )
            .unwrap()
        }
        fn dated_row(a: &Account, remote: &str, text: &str, role: Role, date: &str) -> Message {
            let proof = crate::dot_room_proof::DotRoomProof::from_observed(
                a,
                "fixture-reply-token",
                parse_profile(&profile()).unwrap(),
                &room(),
            )
            .unwrap();
            let raw = json!({"id":remote,"room_id":a.remote_room,"account_user_id":if role==Role::User{"fixture-human"}else{"fixture-dot"},"text":text,"created_at":date});
            verified_live_message(&proof, &raw).unwrap()
        }
        fn date_anchor(state: &mut Snapshot, a: &Account, id: Id) {
            let existing = state
                .messages(a.id)
                .iter()
                .find(|m| m.id == id)
                .unwrap()
                .clone();
            let observed = dated_row(
                a,
                existing.remote_id.as_deref().unwrap(),
                &existing.text,
                existing.role,
                ANCHOR_DATE,
            );
            let row = state
                .conversations
                .get_mut(&a.id)
                .unwrap()
                .messages
                .iter_mut()
                .find(|m| m.id == id)
                .unwrap();
            // Test-only transfer of the actual verified parser's date into
            // the original synthetic local UUID, preserving revision metadata.
            row.created_at_ms = observed.created_at_ms;
            row.dot_observation
                .get_or_insert_with(Default::default)
                .verified_created_at = observed.dot_observation.unwrap().verified_created_at;
        }
        fn older_row() -> Value {
            json!({"id":"older-row","room_id":"reply-room","account_user_id":"fixture-dot","content":{"text":"Earlier verified row","attachments":[]},"created_at":OLDER_DATE})
        }
        fn read_window(
            a: &Account,
            scope: OlderHistoryScope,
            credentials: &crate::Credentials,
            request: &'static str,
            doc: Value,
        ) -> Result<crate::dot_history_older::OlderHistoryPage> {
            let (root, h) = fixture_server(vec![
                (PROFILE, profile(), None),
                (ROOM, room(), None),
                (request, doc, None),
            ]);
            let adapter = Adapter::for_account(a).unwrap();
            let http = DotHttp {
                adapter: &adapter,
                account: a,
                secret: Some("fixture-reply-token"),
                root,
            };
            let result = http.older_history_page(
                scope,
                credentials.generation(a.id).unwrap(),
                &AtomicBool::new(false),
            );
            h.join().unwrap();
            result
        }
        #[test]
        fn older_verified_page_reads_exact_before_once_preserves_unknown_and_advances_anchor() {
            let (_dir, store, mut state, credentials, a, anchor_id) = fixture();
            date_anchor(&mut state, &a, anchor_id);
            let later = dated_row(
                &a,
                "known-later",
                "Later existing local row",
                Role::User,
                LATER_DATE,
            );
            let later_id = later.id;
            state.append(a.id, later).unwrap();
            // A cached older deleted row cannot serve as the anchor.
            let mut deleted = Message::new(
                Role::Assistant,
                "Prior deleted cache".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap();
            deleted.created_at_ms = ms(OLDER_DATE) - 1000;
            deleted.remote_id = Some("known-deleted".into());
            state.append(a.id, deleted).unwrap();
            let tombstone=parse_page(&a,None,32,&json!({"items":[{"id":"known-deleted","room_id":"reply-room","deleted_at":LATER_DATE}]})).unwrap();
            state.merge_dot_page(a.id, tombstone).unwrap();
            let claim = unknown_claim(&store, &mut state, &credentials, &a, anchor_id);
            let unknown = state
                .messages(a.id)
                .iter()
                .find(|m| m.id == claim)
                .unwrap()
                .clone();
            let before_anchor = state
                .messages(a.id)
                .iter()
                .find(|m| m.id == anchor_id)
                .unwrap()
                .clone();
            assert_eq!(
                oldest_direct_history_anchor(&state, a.id).unwrap(),
                anchor_id
            );
            let (scope, _credential) =
                OlderHistoryScope::capture(&state, &credentials, a.id).unwrap();
            let mut equal_reply = observed_reply(claim);
            equal_reply["created_at"] = json!(ANCHOR_DATE);
            // An equal-timestamp exact correlation row remains observation
            // only in a backward window; never reconcile the Unknown claim.
            let doc = json!({"items":[equal_reply,older_row(),{"id":"older-deleted","room_id":"reply-room","deleted_at":LATER_DATE}],"prev_cursor":"OPAQUE-PREV-NOT-PERSISTED","has_more":true});
            let result = read_window(&a, scope, &credentials, BEFORE_ANCHOR, doc).unwrap();
            let report = result.merge_direct(&mut state, &credentials).unwrap();
            assert_eq!(
                report.merged,
                Merge {
                    added: 2,
                    updated: 1
                }
            );
            assert_eq!(report.returned_rows, 3);
            assert!(report.previous_cursor_present && report.oldest_anchor_advanced);
            assert_eq!(
                state.messages(a.id).iter().find(|m| m.id == claim),
                Some(&unknown)
            );
            assert_eq!(
                state.messages(a.id).iter().find(|m| m.id == anchor_id),
                Some(&before_anchor)
            );
            assert!(state.messages(a.id).iter().any(|m| m.id == later_id));
            let older = state
                .messages(a.id)
                .iter()
                .find(|m| m.remote_id.as_deref() == Some("older-row"))
                .unwrap();
            assert_eq!(older.role, Role::Assistant);
            assert_eq!(
                oldest_direct_history_anchor(&state, a.id).unwrap(),
                older.id
            );
            assert!(
                state
                    .dot_message_deleted_at(a.id, "older-deleted")
                    .is_some()
            );
            store.save(&state).unwrap();
            let durable = std::fs::read(store.path()).unwrap();
            assert!(!String::from_utf8_lossy(&durable).contains("OPAQUE-PREV-NOT-PERSISTED"));
            let (scope, _) = OlderHistoryScope::capture(&state, &credentials, a.id).unwrap();
            let second = read_window(
                &a,
                scope,
                &credentials,
                BEFORE_OLDER,
                json!({"items":[],"has_more":false}),
            )
            .unwrap()
            .merge_direct(&mut state, &credentials)
            .unwrap();
            assert_eq!(second.merged, Merge::default());
            assert!(!second.previous_cursor_present && !second.oldest_anchor_advanced);
        }
        #[test]
        fn older_page_refuses_wrong_actor_room_date_anchor_alias_or_bounds_atomically() {
            for mode in [
                "missing-date",
                "invalid-date",
                "newer-date",
                "anchor-id",
                "anchor-deleted",
                "foreign-room",
                "missing-room",
                "unknown-actor",
                "conflicting-id",
                "duplicate-id",
                "too-many",
                "missing-body",
                "invalid-prev",
            ] {
                let (_dir, _store, mut state, credentials, a, anchor_id) = fixture();
                date_anchor(&mut state, &a, anchor_id);
                let (scope, _) = OlderHistoryScope::capture(&state, &credentials, a.id).unwrap();
                let before = serde_json::to_vec(&state).unwrap();
                let mut row = older_row();
                match mode {
                    "missing-date" => {
                        row.as_object_mut().unwrap().remove("created_at");
                    }
                    "invalid-date" => row["created_at"] = json!("invalid"),
                    "newer-date" => row["created_at"] = json!(LATER_DATE),
                    "anchor-id" => row["id"] = json!("reply-target"),
                    "anchor-deleted" => {
                        row = json!({"id":"reply-target","room_id":"reply-room","deleted_at":LATER_DATE})
                    }
                    "foreign-room" => row["room_id"] = json!("foreign"),
                    "missing-room" => {
                        row.as_object_mut().unwrap().remove("room_id");
                    }
                    "unknown-actor" => row["account_user_id"] = json!("alien"),
                    "conflicting-id" => row["message_id"] = json!("different"),
                    "missing-body" => row["content"] = json!({}),
                    _ => {}
                }
                let mut doc = json!({"items":[row.clone()],"has_more":false});
                if mode == "duplicate-id" {
                    doc["items"] = json!([row.clone(), row.clone()]);
                }
                if mode == "too-many" {
                    doc["items"] = json!(vec![row; MAX_PAGE + 1]);
                }
                if mode == "invalid-prev" {
                    doc["prev_cursor"] = json!("invalid\nvalue");
                }
                assert!(
                    read_window(&a, scope, &credentials, BEFORE_ANCHOR, doc).is_err(),
                    "{mode}"
                );
                assert_eq!(serde_json::to_vec(&state).unwrap(), before, "{mode}");
            }
        }
        #[test]
        fn older_page_rejects_stale_scope_and_undated_or_duplicate_local_anchor() {
            for mode in [
                "credential",
                "group",
                "changed-anchor",
                "new-older",
                "deleted-anchor",
                "route",
                "contradictory-known-later",
            ] {
                let (_dir, _store, mut state, mut credentials, a, anchor_id) = fixture();
                date_anchor(&mut state, &a, anchor_id);
                if mode == "contradictory-known-later" {
                    let later =
                        dated_row(&a, "older-row", "Later cache", Role::Assistant, LATER_DATE);
                    state.append(a.id, later).unwrap();
                }
                let (scope, _) = OlderHistoryScope::capture(&state, &credentials, a.id).unwrap();
                let result = read_window(
                    &a,
                    scope,
                    &credentials,
                    BEFORE_ANCHOR,
                    json!({"items":[older_row()],"has_more":false}),
                )
                .unwrap();
                match mode {
                    "credential" => {
                        credentials.remove(a.id);
                        credentials.set(a.id, "fixture-reply-token".into()).unwrap();
                    }
                    "group" => {
                        state
                            .create_owned_room("Group", vec![a.id], crate::RoomMode::Manual)
                            .unwrap();
                    }
                    "changed-anchor" => {
                        state.conversations.get_mut(&a.id).unwrap().messages[0].text =
                            "Changed local anchor".into();
                    }
                    "new-older" => {
                        let row = dated_row(
                            &a,
                            "new-local-older",
                            "New prior",
                            Role::Assistant,
                            OLDER_DATE,
                        );
                        state.append(a.id, row).unwrap();
                    }
                    "deleted-anchor" => {
                        let page=parse_page(&a,None,32,&json!({"items":[{"id":"reply-target","room_id":"reply-room","deleted_at":LATER_DATE}]})).unwrap();
                        state.merge_dot_page(a.id, page).unwrap();
                    }
                    "route" => state.account_mut(a.id).unwrap().name = "Renamed route".into(),
                    _ => {}
                }
                let before = serde_json::to_vec(&state).unwrap();
                assert!(
                    result.merge_direct(&mut state, &credentials).is_err(),
                    "{mode}"
                );
                assert_eq!(serde_json::to_vec(&state).unwrap(), before, "{mode}");
            }
            let (_dir, _store, mut state, credentials, a, anchor_id) = fixture();
            state.conversations.get_mut(&a.id).unwrap().messages[0].created_at_ms = 0;
            assert!(OlderHistoryScope::capture(&state, &credentials, a.id).is_err());
            date_anchor(&mut state, &a, anchor_id);
            let mut duplicate = Message::new(
                Role::Assistant,
                "Duplicate remote identity".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap();
            duplicate.remote_id = Some("reply-target".into());
            state.append(a.id, duplicate).unwrap();
            assert!(OlderHistoryScope::capture(&state, &credentials, a.id).is_err());
        }
        const BEFORE_OPAQUE: &str = "GET /backend-api/messaging/rooms/reply-room/messages?limit=32&before=opaque%2B%2F%3D%3F+space HTTP/1.1";
        const BEFORE_TWO: &str = "GET /backend-api/messaging/rooms/reply-room/messages?limit=32&before=opaque-two HTTP/1.1";
        const BEFORE_THREE: &str = "GET /backend-api/messaging/rooms/reply-room/messages?limit=32&before=opaque-three HTTP/1.1";
        fn equal_row() -> Value {
            let mut row = older_row();
            row["id"] = json!("same-time");
            row["created_at"] = json!(ANCHOR_DATE);
            row
        }
        #[test]
        fn older_progress_consumes_observed_opaque_prev_only_on_click_and_bounds_empty_pages() {
            use crate::dot_history_older::{MAX_OLDER_PAGES, OlderHistoryStop};
            let (_dir, store, mut state, credentials, a, anchor_id) = fixture();
            date_anchor(&mut state, &a, anchor_id);
            let (scope, _) = OlderHistoryScope::capture(&state, &credentials, a.id).unwrap();
            let request_id = Id::new_v4();
            let pending = scope.pending_progress(request_id);
            assert!(pending.matches(&state, &credentials, a.id));
            assert_eq!(pending.pending_id(), Some(request_id));
            assert!(!pending.can_continue());
            assert_eq!(
                pending.stop_reason(),
                Some(OlderHistoryStop::ReadInterrupted)
            );
            assert!(pending.claim(&state, &credentials).is_err());
            let (r, progress) = read_window(
                &a,
                scope,
                &credentials,
                BEFORE_ANCHOR,
                json!({"items":[equal_row()],"prev_cursor":"opaque+/=? space","has_more":false}),
            )
            .unwrap()
            .merge_direct_with_progress(&mut state, &credentials)
            .unwrap();
            assert_eq!(r.pages_read, 1);
            assert_eq!(r.merged.added, 1);
            assert!(!r.oldest_anchor_advanced);
            assert_eq!(
                oldest_direct_history_anchor(&state, a.id).unwrap(),
                anchor_id
            );
            assert_eq!(r.stop, None);
            assert!(progress.can_continue());
            // No fallback to the same anchor; explicitly follow the encoded
            // server token after a fresh profile + room proof.
            let (scope, _) = progress.claim(&state, &credentials).unwrap();
            let (r, progress) = read_window(
                &a,
                scope,
                &credentials,
                BEFORE_OPAQUE,
                json!({"items":[],"prev_cursor":"opaque-two"}),
            )
            .unwrap()
            .merge_direct_with_progress(&mut state, &credentials)
            .unwrap();
            assert_eq!(r.pages_read, 2);
            assert_eq!(r.returned_rows, 0);
            assert!(!r.oldest_anchor_advanced);
            assert!(progress.can_continue());
            let (scope, _) = progress.claim(&state, &credentials).unwrap();
            let (r, progress) = read_window(
                &a,
                scope,
                &credentials,
                BEFORE_TWO,
                json!({"items":[older_row()],"prev_cursor":"opaque-three"}),
            )
            .unwrap()
            .merge_direct_with_progress(&mut state, &credentials)
            .unwrap();
            assert_eq!(r.pages_read, 3);
            assert!(r.oldest_anchor_advanced);
            assert!(progress.can_continue());
            let older_id = state
                .messages(a.id)
                .iter()
                .find(|m| m.remote_id.as_deref() == Some("older-row"))
                .unwrap()
                .id;
            assert_eq!(
                oldest_direct_history_anchor(&state, a.id).unwrap(),
                older_id
            );
            // Even when the local anchor advanced, continuation is the prior
            // server-observed token, not a newly guessed message ID.
            let (scope, _) = progress.claim(&state, &credentials).unwrap();
            let (r, progress) = read_window(
                &a,
                scope,
                &credentials,
                BEFORE_THREE,
                json!({"items":[],"prev_cursor":"NEVER_PERSIST_NEXT"}),
            )
            .unwrap()
            .merge_direct_with_progress(&mut state, &credentials)
            .unwrap();
            assert_eq!(r.pages_read, MAX_OLDER_PAGES);
            assert_eq!(r.stop, Some(OlderHistoryStop::PageLimit));
            assert!(!progress.can_continue());
            assert!(progress.claim(&state, &credentials).is_err());
            store.save(&state).unwrap();
            let durable = String::from_utf8(std::fs::read(store.path()).unwrap()).unwrap();
            let report = serde_json::to_string(&r).unwrap();
            for token in [
                "opaque+/=? space",
                "opaque-two",
                "opaque-three",
                "NEVER_PERSIST_NEXT",
            ] {
                assert!(!durable.contains(token) && !report.contains(token));
            }
        }
        #[test]
        fn older_progress_stops_repeated_cursor_page_or_missing_prev_without_fallback() {
            use crate::dot_history_older::OlderHistoryStop;
            for mode in [
                "same-initial",
                "same-cursor",
                "repeated-page",
                "missing-prev",
            ] {
                let (_dir, _store, mut state, credentials, a, anchor_id) = fixture();
                date_anchor(&mut state, &a, anchor_id);
                let (scope, _) = OlderHistoryScope::capture(&state, &credentials, a.id).unwrap();
                let body = match mode {
                    "same-initial" => json!({"items":[],"prev_cursor":"reply-target"}),
                    "missing-prev" => json!({"items":[],"has_more":true}),
                    "repeated-page" => json!({"items":[equal_row()],"prev_cursor":"opaque-two"}),
                    _ => json!({"items":[],"prev_cursor":"opaque-two"}),
                };
                let (r, progress) = read_window(&a, scope, &credentials, BEFORE_ANCHOR, body)
                    .unwrap()
                    .merge_direct_with_progress(&mut state, &credentials)
                    .unwrap();
                let (r, progress) = if matches!(mode, "same-cursor" | "repeated-page") {
                    assert!(progress.can_continue());
                    let (scope, _) = progress.claim(&state, &credentials).unwrap();
                    let second = if mode == "repeated-page" {
                        json!({"items":[equal_row()],"prev_cursor":"opaque-three"})
                    } else {
                        json!({"items":[],"prev_cursor":"opaque-two"})
                    };
                    read_window(&a, scope, &credentials, BEFORE_TWO, second)
                        .unwrap()
                        .merge_direct_with_progress(&mut state, &credentials)
                        .unwrap()
                } else {
                    (r, progress)
                };
                let expected = match mode {
                    "missing-prev" => OlderHistoryStop::NoPreviousCursor,
                    "repeated-page" => OlderHistoryStop::RepeatedPage,
                    _ => OlderHistoryStop::RepeatedCursor,
                };
                assert_eq!(r.stop, Some(expected), "{mode}");
                assert_eq!(progress.stop_reason(), Some(expected));
                assert!(!progress.can_continue());
                assert!(progress.claim(&state, &credentials).is_err());
            }
        }
        #[test]
        fn older_progress_refuses_stale_account_credential_anchor_owner_without_network() {
            for mode in [
                "credential",
                "route",
                "anchor",
                "new-oldest",
                "group",
                "tombstone",
            ] {
                let (_dir, _store, mut state, mut credentials, a, anchor_id) = fixture();
                date_anchor(&mut state, &a, anchor_id);
                let (scope, _) = OlderHistoryScope::capture(&state, &credentials, a.id).unwrap();
                let (_, progress) = read_window(
                    &a,
                    scope,
                    &credentials,
                    BEFORE_ANCHOR,
                    json!({"items":[],"prev_cursor":"opaque-two"}),
                )
                .unwrap()
                .merge_direct_with_progress(&mut state, &credentials)
                .unwrap();
                assert!(progress.matches(&state, &credentials, a.id));
                match mode {
                    "credential" => {
                        credentials.remove(a.id);
                        credentials.set(a.id, "fixture-reply-token".into()).unwrap();
                    }
                    "route" => state.account_mut(a.id).unwrap().name = "Renamed route".into(),
                    "anchor" => {
                        state.conversations.get_mut(&a.id).unwrap().messages[0].text =
                            "Changed anchor".into()
                    }
                    "new-oldest" => {
                        let m = dated_row(
                            &a,
                            "local-prior",
                            "Earlier observed local row",
                            Role::Assistant,
                            OLDER_DATE,
                        );
                        state.append(a.id, m).unwrap();
                    }
                    "group" => {
                        state
                            .create_owned_room("Group", vec![a.id], crate::RoomMode::Manual)
                            .unwrap();
                    }
                    "tombstone" => {
                        let page=parse_page(&a,None,32,&json!({"items":[{"id":"reply-target","room_id":"reply-room","deleted_at":LATER_DATE}]})).unwrap();
                        state.merge_dot_page(a.id, page).unwrap();
                    }
                    _ => {}
                }
                let durable = serde_json::to_vec(&state).unwrap();
                assert!(!progress.matches(&state, &credentials, a.id), "{mode}");
                assert!(progress.claim(&state, &credentials).is_err(), "{mode}");
                assert_eq!(serde_json::to_vec(&state).unwrap(), durable);
            }
        }
        fn verified_recent(a: &Account, doc: Value) -> VerifiedHistoryPage {
            let (root, h) = fixture_server(vec![
                (PROFILE, profile(), None),
                (ROOM, room(), None),
                (HISTORY, doc, None),
            ]);
            let adapter = Adapter::for_account(a).unwrap();
            let http = DotHttp {
                adapter: &adapter,
                account: a,
                secret: Some("fixture-reply-token"),
                root,
            };
            let page = http
                .verified_history_page(None, 32, &AtomicBool::new(false))
                .unwrap();
            h.join().unwrap();
            page
        }
        #[test]
        fn actual_ack_local_date_is_not_native_older_anchor_until_verified_history() {
            use crate::dot_history_cursor::check_direct_after_anchor;
            use crate::dot_observation::{has_verified_created_at, verified_created_at_ns};
            let (_dir, store, mut state, credentials, a, _target_id) = fixture();
            state.conversations.remove(&a.id);
            let local = Message::new(
                Role::User,
                "Actual one-shot text".into(),
                None,
                Delivery::Sending,
            )
            .unwrap();
            let id = local.id;
            assert!(local.created_at_ms > 0);
            state.append(a.id, local.clone()).unwrap();
            store.save(&state).unwrap();
            let body = json!({"content":{"text":"Actual one-shot text","attachments":[]},"request_id":id.to_string(),"idempotency_token":id.to_string()});
            let ack = json!({"id":"accepted-local","request_id":id.to_string(),"room_id":"reply-room","account_user_id":"fixture-human"});
            let (root, h) = fixture_server(vec![
                (PROFILE, profile(), None),
                (ROOM, room(), None),
                (SEND, ack, Some(body)),
            ]);
            let adapter = Adapter::for_account(&a).unwrap();
            let http = DotHttp {
                adapter: &adapter,
                account: &a,
                secret: Some("fixture-reply-token"),
                root,
            };
            let result = http.send_text(&local, id, &AtomicBool::new(false)).unwrap();
            h.join().unwrap();
            let crate::SendOutcome::Accepted {
                remote_id: Some(remote),
            } = result
            else {
                panic!("expected exact synthetic ACK");
            };
            state.transition(a.id, id, Delivery::Accepted).unwrap();
            state.conversations.get_mut(&a.id).unwrap().messages[0].remote_id = Some(remote);
            store.save(&state).unwrap();
            state = store.load().unwrap();
            assert_eq!(state.messages(a.id)[0].created_at_ms, local.created_at_ms);
            assert!(!has_verified_created_at(&state.messages(a.id)[0]));
            assert!(OlderHistoryScope::capture(&state, &credentials, a.id).is_err());
            assert!(check_direct_after_anchor(&state, a.id, "accepted-local").is_ok());
            // Both omitted/invalid dates and a legacy explicit date remain
            // unproven; legacy data may retain its display timestamp.
            let raw = json!({"id":"accepted-local","room_id":"reply-room","account_user_id":"fixture-human","content":{"text":"Actual one-shot text","attachments":[]}});
            for date in [None, Some("not-a-date")] {
                let mut row = raw.clone();
                if let Some(date) = date {
                    row["created_at"] = json!(date);
                }
                verified_recent(&a, json!({"items":[row]}))
                    .merge_direct(&mut state, &credentials)
                    .unwrap();
                assert!(!has_verified_created_at(&state.messages(a.id)[0]));
                assert!(OlderHistoryScope::capture(&state, &credentials, a.id).is_err());
            }
            let mut legacy = raw.clone();
            legacy["created_at"] = json!(ANCHOR_DATE);
            let page = parse_page(&a, None, 32, &json!({"items":[legacy]})).unwrap();
            state.merge_dot_page(a.id, page).unwrap();
            assert_eq!(state.messages(a.id)[0].created_at_ms, ms(ANCHOR_DATE));
            assert!(!has_verified_created_at(&state.messages(a.id)[0]));
            assert!(OlderHistoryScope::capture(&state, &credentials, a.id).is_err());
            // An actual verified history read stamps the identity even if
            // the numeric display ms already equals the legacy/local value.
            let mut dated = raw.clone();
            dated["created_at"] = json!("2026-01-02T00:00:10.000000001Z");
            assert_eq!(
                verified_recent(&a, json!({"items":[dated.clone()]}))
                    .merge_direct(&mut state, &credentials)
                    .unwrap(),
                Merge {
                    added: 0,
                    updated: 1
                }
            );
            let saved = state.messages(a.id)[0].clone();
            assert_eq!(saved.id, id);
            assert_eq!(saved.delivery, Delivery::Accepted);
            assert_eq!(saved.created_at_ms, ms(ANCHOR_DATE));
            let native = verified_created_at_ns(&saved, "reply-room").unwrap();
            assert_eq!(native, ms(ANCHOR_DATE) * 1_000_000 + 1);
            assert!(OlderHistoryScope::capture(&state, &credentials, a.id).is_ok());
            store.save(&state).unwrap();
            state = store.load().unwrap();
            assert_eq!(state.messages(a.id)[0], saved);
            // Sparse and legacy reads cannot silently replace the witness.
            verified_recent(&a, json!({"items":[raw.clone()]}))
                .merge_direct(&mut state, &credentials)
                .unwrap();
            let mut legacy_mismatch = raw.clone();
            legacy_mismatch["created_at"] = json!(LATER_DATE);
            state
                .merge_dot_page(
                    a.id,
                    parse_page(&a, None, 32, &json!({"items":[legacy_mismatch]})).unwrap(),
                )
                .unwrap();
            assert_eq!(
                verified_created_at_ns(&state.messages(a.id)[0], "reply-room"),
                Some(native)
            );
            assert_eq!(state.messages(a.id)[0].created_at_ms, ms(ANCHOR_DATE));
            // Contradictory explicit creation date, even within the same ms,
            // rejects the whole page rather than changing the chronology.
            let before = serde_json::to_vec(&state).unwrap();
            dated["created_at"] = json!("2026-01-02T00:00:10.000000002Z");
            assert!(
                verified_recent(&a, json!({"items":[dated]}))
                    .merge_direct(&mut state, &credentials)
                    .is_err()
            );
            assert_eq!(serde_json::to_vec(&state).unwrap(), before);
        }
        #[test]
        fn older_creation_witness_is_exact_remote_role_room_and_saved_session_bound() {
            use crate::dot_observation::verified_created_at_ns;
            let (_dir, store, mut state, credentials, a, anchor_id) = fixture();
            date_anchor(&mut state, &a, anchor_id);
            let original = state.messages(a.id)[0].clone();
            assert!(verified_created_at_ns(&original, "reply-room").is_some());
            for mode in [
                "remote",
                "role",
                "display-date",
                "wrong-room",
                "copied-marker",
            ] {
                let mut bad = state.clone();
                let row = &mut bad.conversations.get_mut(&a.id).unwrap().messages[0];
                match mode {
                    "remote" => row.remote_id = Some("different-row".into()),
                    "role" => row.role = Role::User,
                    "display-date" => row.created_at_ms += 1,
                    "wrong-room" => {
                        bad.account_mut(a.id).unwrap().remote_room = Some("different-room".into());
                    }
                    "copied-marker" => {
                        let mut copy = original.clone();
                        copy.id = Id::new_v4();
                        copy.remote_id = Some("copied-row".into());
                        bad.append(a.id, copy).unwrap();
                    }
                    _ => {}
                }
                assert!(bad.validate().is_err(), "{mode}");
            }
            // Profile switching preserves exact old history and marker in the
            // saved remote session, without destructive legacy migration.
            state.choose_dot(a.id,&parse_profile(&json!({"id":"second-profile","messaging_room_id":"second-room","display_name":"Second","status":"active"})).unwrap()).unwrap();
            assert!(state.messages(a.id).is_empty());
            assert!(OlderHistoryScope::capture(&state, &credentials, a.id).is_err());
            store.save(&state).unwrap();
            state = store.load().unwrap();
            let saved_key = format!("{}:remote:reply-room", a.id);
            assert_eq!(state.saved_sessions[&saved_key].messages[0], original);
            state
                .choose_dot(a.id, &parse_profile(&profile()).unwrap())
                .unwrap();
            assert_eq!(state.messages(a.id)[0], original);
            assert!(OlderHistoryScope::capture(&state, &credentials, a.id).is_ok());
        }
        #[test]
        fn older_page_rejects_newer_native_fraction_with_same_display_millisecond() {
            let (_dir, _store, mut state, credentials, a, anchor_id) = fixture();
            let proof = crate::dot_room_proof::DotRoomProof::from_observed(
                &a,
                "fixture-reply-token",
                parse_profile(&profile()).unwrap(),
                &room(),
            )
            .unwrap();
            let raw = json!({"id":"reply-target","room_id":"reply-room","account_user_id":"fixture-dot","text":"Exact existing text","created_at":"2026-01-02T00:00:10.000000001Z"});
            let page =
                parse_page_with_proof(&a, None, 32, &json!({"items":[raw]}), Some(&proof)).unwrap();
            state.merge_dot_page(a.id, page).unwrap();
            assert_eq!(
                oldest_direct_history_anchor(&state, a.id).unwrap(),
                anchor_id
            );
            let (scope, _) = OlderHistoryScope::capture(&state, &credentials, a.id).unwrap();
            let before = serde_json::to_vec(&state).unwrap();
            let mut newer = older_row();
            newer["created_at"] = json!("2026-01-02T00:00:10.000000002Z");
            assert!(
                read_window(
                    &a,
                    scope,
                    &credentials,
                    BEFORE_ANCHOR,
                    json!({"items":[newer]})
                )
                .is_err()
            );
            assert_eq!(serde_json::to_vec(&state).unwrap(), before);
        }
    }
}

#[cfg(test)]
mod library_url_only_tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        thread,
        time::{Duration, Instant},
    };
    const NODE: &str = "libfile_fixture";
    const SECRET: &str = "local-synthetic-library-key";
    const WORKSPACE: &str = "fixture-workspace";
    const OLD: &str = "https://files.oaiusercontent.com/object?sig=old-synthetic";
    const FRESH: &str = "https://sdmnt-fixture.oaiusercontent.com/object?sig=fresh-synthetic";
    fn account() -> Account {
        let mut a = Account::new(
            "URL-only fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        a.set_dot_account_id(WORKSPACE).unwrap();
        a
    }
    fn row(url: &str) -> Value {
        json!({"id":NODE,"node_id":NODE,"title":"Report","node_type":"file","type":"file","account_id":WORKSPACE,"file_id":null,"download_url":url})
    }
    fn roster(url: &str) -> Value {
        json!({"account_id":WORKSPACE,"items":[row(url)],"has_more":false})
    }
    fn server(replies: Vec<(bool, String, String, String)>) -> (url::Url, thread::JoinHandle<()>) {
        server_with_workspace(replies, Some(WORKSPACE))
    }
    fn server_with_workspace(
        replies: Vec<(bool, String, String, String)>,
        workspace: Option<&'static str>,
    ) -> (url::Url, thread::JoinHandle<()>) {
        server_with_storage_mime(replies, workspace, "text/plain")
    }
    fn server_with_storage_mime(
        replies: Vec<(bool, String, String, String)>,
        workspace: Option<&'static str>,
        storage_mime: &'static str,
    ) -> (url::Url, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let base = url::Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
        let worker = thread::spawn(move || {
            for (authenticated, expected, status, body) in replies {
                let deadline = Instant::now() + Duration::from_secs(8);
                let mut tcp = loop {
                    match listener.accept() {
                        Ok((tcp, _)) => break tcp,
                        Err(e)
                            if e.kind() == std::io::ErrorKind::WouldBlock
                                && Instant::now() < deadline =>
                        {
                            thread::sleep(Duration::from_millis(5))
                        }
                        Err(e) => panic!("{e}"),
                    }
                };
                tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut reader = BufReader::new(&mut tcp);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                assert_eq!(line.trim(), expected);
                let mut headers = BTreeMap::new();
                loop {
                    line.clear();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" {
                        break;
                    }
                    assert!(!line.is_empty());
                    let (k, v) = line.split_once(':').unwrap();
                    headers.insert(k.to_ascii_lowercase(), v.trim().to_owned());
                }
                if authenticated {
                    assert_eq!(
                        headers.get("authorization"),
                        Some(&format!("Bearer {SECRET}"))
                    );
                    assert_eq!(
                        headers.get("chatgpt-account-id").map(String::as_str),
                        workspace
                    );
                    assert_eq!(
                        headers
                            .get("x-openai-expected-account-id")
                            .map(String::as_str),
                        workspace
                    );
                } else {
                    for name in [
                        "authorization",
                        "chatgpt-account-id",
                        "x-openai-expected-account-id",
                        "origin",
                        "referer",
                        "cookie",
                    ] {
                        assert!(
                            !headers.contains_key(name),
                            "unexpected storage header: {name}"
                        );
                    }
                    assert!(!headers.contains_key("range"));
                }
                let mime = if authenticated {
                    "application/json"
                } else {
                    storage_mime
                };
                write!(tcp,"HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
            }
            let deadline = Instant::now() + Duration::from_millis(100);
            while Instant::now() < deadline {
                match listener.accept() {
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5))
                    }
                    _ => panic!("unexpected fallback request"),
                }
            }
        });
        (base, worker)
    }
    fn library_route() -> String {
        "GET /backend-api/files/library/nodes?limit=25&include_pages=true HTTP/1.1".into()
    }
    fn json_reply(value: &Value) -> (bool, String, String, String) {
        (true, library_route(), "200 OK".into(), value.to_string())
    }
    #[test]
    fn exact_url_only_identity_scope_collisions_and_storage_hosts() {
        let a = account();
        let value = roster(OLD);
        let metadata = parse_library(&a, 25, &value).unwrap();
        assert!(metadata.items[0].url_only_downloadable && metadata.items[0].file_id.is_none());
        // A parser result alone is not proof of an authenticated read.
        assert!(metadata.url_only_target(&a, NODE).is_err());
        assert!(!serde_json::to_string(&metadata).unwrap().contains("sig="));
        assert!(!format!("{metadata:?}").contains("old-synthetic"));
        let url = resolve_library_node_url(&a, &value, NODE).unwrap();
        assert!(!url.download.send_bearer);
        assert_eq!(url.download.url.as_str(), OLD);
        for (key, field) in [
            ("id", json!("other")),
            ("node_id", json!("other")),
            ("page_id", json!(NODE)),
            ("file_id", json!("file-x")),
            ("file_id", json!("bad-file")),
            ("node_type", json!("document")),
            ("type", json!("page")),
            ("layout", json!("document")),
            ("account_id", json!("foreign")),
        ] {
            let mut bad = value.clone();
            bad["items"][0][key] = field;
            assert!(resolve_library_node_url(&a, &bad, NODE).is_err(), "{key}");
            if let Ok(parsed) = parse_library(&a, 25, &bad) {
                assert!(!parsed.items.iter().any(|n| n.url_only_downloadable));
            }
        }
        let mut duplicate = value.clone();
        duplicate["items"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"other","node_id":NODE,"type":"file","download_url":OLD}));
        assert!(resolve_library_node_url(&a, &duplicate, NODE).is_err());
        assert!(!parse_library(&a, 25, &duplicate).unwrap().items[0].url_only_downloadable);
        let mut dual = value.clone();
        dual["nodes"] = dual["items"].clone();
        assert!(resolve_library_node_url(&a, &dual, NODE).is_err());
        let mut no_kind = value.clone();
        no_kind["items"][0]
            .as_object_mut()
            .unwrap()
            .remove("node_type");
        no_kind["items"][0].as_object_mut().unwrap().remove("type");
        assert!(resolve_library_node_url(&a, &no_kind, NODE).is_err());
        let mut foreign = value.clone();
        foreign["account_id"] = json!("different");
        assert!(resolve_library_node_url(&a, &foreign, NODE).is_err());
        let mut default = a.clone();
        default.dot_account_id = None;
        assert!(resolve_library_node_url(&default, &foreign, NODE).is_err());
        assert!(resolve_library_node_url(&a, &value, "libfile_").is_err());
        assert!(resolve_library_node_url(&a, &value, "Report").is_err());
        for unsafe_url in [
            "http://files.oaiusercontent.com/object",
            "https://user:pass@files.oaiusercontent.com/object",
            "https://files.oaiusercontent.com:444/object",
            "https://files.oaiusercontent.com/object#fragment",
            "https://files.oaiusercontent.com.attacker.invalid/object",
            "https://chatgpt.com/backend-api/files/file-unknown",
            "https://chatgpt.com/backend-api/estuary/content?id=unknown",
            "https://attacker.invalid/?sig=secret",
        ] {
            assert!(resolve_library_node_url(&a, &roster(unsafe_url), NODE).is_err());
            assert!(
                !parse_library(&a, 25, &roster(unsafe_url)).unwrap().items[0].url_only_downloadable
            );
        }
    }
    #[test]
    fn exact_url_only_library_transient_preview_and_current_scope() {
        use crate::download_preview::SavedPreview;
        for (mime, body, expect_text) in [
            ("text/plain", "exact text from the observed node", true),
            ("text/html", "<script>not executable</script>", false),
            ("image/png", "not an image", false),
            ("application/pdf", "%PDF-1.7", false),
            (
                "application/octet-stream",
                "text without a proven display MIME",
                false,
            ),
        ] {
            let mut a = account();
            a.remote_profile = Some("fixture-profile".into());
            a.remote_room = Some("fixture-room".into());
            let mut state = Snapshot::default();
            state.add_account(a.clone()).unwrap();
            let mut credentials = crate::Credentials::default();
            credentials.set(a.id, SECRET.into()).unwrap();
            let baseline = serde_json::to_vec(&state).unwrap();
            let adapter = Adapter::for_account(&a).unwrap();
            let (base, witness) = server_with_storage_mime(
                vec![
                    json_reply(&roster(OLD)),
                    json_reply(&roster(FRESH)),
                    (
                        false,
                        "GET /object HTTP/1.1".into(),
                        "200 OK".into(),
                        body.into(),
                    ),
                    // A genuine independent roster observation, same metadata:
                    // it cannot reauthorize the old review/held bytes.
                    json_reply(&roster(FRESH)),
                ],
                Some(WORKSPACE),
                mime,
            );
            let http = DotHttp {
                adapter: &adapter,
                account: &a,
                secret: Some(SECRET),
                root: base.join("backend-api").unwrap(),
            };
            let observed = http.library(25).unwrap();
            let plan =
                LibraryUrlOnlyPreviewPlan::prepare(&state, &credentials, &observed, a.id, NODE)
                    .unwrap();
            let other =
                LibraryUrlOnlyPreviewPlan::prepare(&state, &credentials, &observed, a.id, NODE)
                    .unwrap();
            assert_eq!(plan.account(), &a);
            assert_eq!(plan.observation_id(), observed.observation_id());
            assert!(plan.node().file_id.is_none() && plan.current(&state, &credentials, &observed));
            // No network or newer roster accepted by this cancelled attempt.
            assert!(
                http.preview_library_url_only(&plan, &AtomicBool::new(true))
                    .is_err()
            );
            let mut resolved = http
                .resolve_library_url_only(&plan.target, &AtomicBool::new(false))
                .unwrap();
            assert!(!resolved.send_bearer && resolved.url.as_str() == FRESH);
            // Existing test-only loopback substitution after the real exact
            // scope and allowlist proof; real bare storage GET below.
            resolved.url = base.join("object").unwrap();
            let downloaded = finish_library_url_only_fetch(
                &http,
                &plan.target,
                resolved,
                &AtomicBool::new(false),
                Some(plan.nonce),
            )
            .unwrap();
            assert_eq!(downloaded.receipt.library_node_id, NODE);
            assert!(
                serde_json::to_value(&downloaded.receipt)
                    .unwrap()
                    .get("file_id")
                    .is_none()
            );
            assert!(
                !serde_json::to_string(&downloaded.receipt)
                    .unwrap()
                    .contains("sig=")
            );
            let refreshed = http.library(25).unwrap();
            witness.join().unwrap();
            assert_ne!(observed.observation_id(), refreshed.observation_id());
            assert!(!plan.current(&state, &credentials, &refreshed));

            // Test-only copies of the exact authenticated body allow multiple
            // stale completions. Production downloaded/preview types aren't Clone.
            let copy = |nonce| LibraryUrlOnlyDownloaded {
                receipt: LibraryUrlOnlyReceipt {
                    library_node_id: downloaded.receipt.library_node_id.clone(),
                    bytes: downloaded.receipt.bytes,
                    sha256: downloaded.receipt.sha256.clone(),
                    mime_type: downloaded.receipt.mime_type.clone(),
                    transport_mime_type: downloaded.receipt.transport_mime_type.clone(),
                },
                bytes: downloaded.bytes.clone(),
                preview_nonce: nonce,
            };
            // Ordinary Save result can't be promoted into a preview.
            assert!(plan.sanitize(copy(None)).is_err());
            assert!(other.sanitize(copy(Some(plan.nonce))).is_err());
            let exact = || plan.sanitize(copy(Some(plan.nonce))).unwrap();
            assert!(
                exact()
                    .into_current(&other, &state, &credentials, &observed)
                    .is_err()
            );
            assert!(
                exact()
                    .into_current(&plan, &state, &credentials, &refreshed)
                    .is_err()
            );
            let mut changed = credentials.clone();
            changed.set(a.id, "replacement-synthetic".into()).unwrap();
            assert!(
                exact()
                    .into_current(&plan, &state, &changed, &observed)
                    .is_err()
            );
            changed.set(a.id, SECRET.into()).unwrap();
            assert!(
                exact()
                    .into_current(&plan, &state, &changed, &observed)
                    .is_err()
            );
            let mut grouped = state.clone();
            grouped
                .create_owned_room("Other owner", vec![a.id], crate::RoomMode::Manual)
                .unwrap();
            assert!(
                LibraryUrlOnlyPreviewPlan::prepare(&grouped, &credentials, &observed, a.id, NODE)
                    .is_err()
            );
            assert!(
                exact()
                    .into_current(&plan, &grouped, &credentials, &observed)
                    .is_err()
            );
            let mut aliased = state.clone();
            let mut alias = a.clone();
            alias.id = Id::new_v4();
            alias.name = "alias".into();
            aliased.accounts.push(alias);
            assert!(
                exact()
                    .into_current(&plan, &aliased, &credentials, &observed)
                    .is_err()
            );
            let mut forged = observed.clone();
            forged.items[0].title = "unobserved title".into();
            assert!(
                exact()
                    .into_current(&plan, &state, &credentials, &forged)
                    .is_err()
            );
            let sha = downloaded.receipt.sha256.clone();
            let preview = plan
                .sanitize(downloaded)
                .unwrap()
                .into_current(&plan, &state, &credentials, &observed)
                .unwrap();
            match (expect_text, preview) {
                (true, Some(SavedPreview::Text(text))) => {
                    assert!(text.path().is_none());
                    assert_eq!(text.text(), body);
                    assert_eq!(text.sha256(), sha);
                }
                (false, None) => {}
                _ => panic!("unexpected URL-only preview for {mime}"),
            }
            assert_eq!(serde_json::to_vec(&state).unwrap(), baseline);
        }
    }
    #[test]
    fn exact_url_only_library_preview_refuses_unobserved_or_changed_host_before_storage() {
        let mut a = account();
        a.remote_profile = Some("fixture-profile".into());
        a.remote_room = Some("fixture-room".into());
        let mut state = Snapshot::default();
        state.add_account(a.clone()).unwrap();
        let mut credentials = crate::Credentials::default();
        credentials.set(a.id, SECRET.into()).unwrap();
        let adapter = Adapter::for_account(&a).unwrap();
        let unsafe_roster = roster("https://attacker.invalid/object?sig=synthetic");
        let (base, witness) = server(vec![
            json_reply(&unsafe_roster),
            json_reply(&roster(OLD)),
            json_reply(&unsafe_roster),
        ]);
        let http = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some(SECRET),
            root: base.join("backend-api").unwrap(),
        };
        let wrong = http.library(25).unwrap();
        assert!(
            LibraryUrlOnlyPreviewPlan::prepare(&state, &credentials, &wrong, a.id, NODE).is_err()
        );
        let observed = http.library(25).unwrap();
        let plan = LibraryUrlOnlyPreviewPlan::prepare(&state, &credentials, &observed, a.id, NODE)
            .unwrap();
        assert!(
            http.preview_library_url_only(&plan, &AtomicBool::new(false))
                .is_err()
        );
        // Exact server fixture rejects any extra fallback or storage request.
        witness.join().unwrap();
    }
    #[test]
    fn authenticated_fresh_url_only_resolution_and_shared_storage_save() {
        let a = account();
        let adapter = Adapter::for_account(&a).unwrap();
        let (base, handle) = server(vec![
            json_reply(&roster(OLD)),
            json_reply(&roster(FRESH)),
            (
                false,
                "GET /object HTTP/1.1".into(),
                "200 OK".into(),
                "fixture bytes".into(),
            ),
            (
                false,
                "GET /partial HTTP/1.1".into(),
                "206 Partial Content".into(),
                "part".into(),
            ),
        ]);
        let root = base.join("backend-api").unwrap();
        let http = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some(SECRET),
            root: root.clone(),
        };
        let roster = http.library(25).unwrap();
        let target = roster.url_only_target(&a, NODE).unwrap();
        assert_eq!(target.node_id(), NODE);
        assert_eq!(target.title(), "Report");
        assert!(!serde_json::to_string(&roster).unwrap().contains("sig="));
        assert!(!format!("{roster:?}").contains(SECRET));
        let mut forged = roster.clone();
        forged.items[0].id = "libfile_unobserved".into();
        assert!(forged.url_only_target(&a, "libfile_unobserved").is_err());
        let changed = DotHttp {
            adapter: &adapter,
            account: &a,
            secret: Some("replacement synthetic key"),
            root: root.clone(),
        };
        assert!(
            changed
                .resolve_library_url_only(&target, &AtomicBool::new(false))
                .is_err()
        );
        let mut moved = a.clone();
        moved.set_dot_account_id("another-workspace").unwrap();
        let changed = DotHttp {
            adapter: &adapter,
            account: &moved,
            secret: Some(SECRET),
            root,
        };
        assert!(
            changed
                .resolve_library_url_only(&target, &AtomicBool::new(false))
                .is_err()
        );
        assert!(
            http.resolve_library_url_only(&target, &AtomicBool::new(true))
                .is_err()
        );
        let mut resolved = http
            .resolve_library_url_only(&target, &AtomicBool::new(false))
            .unwrap();
        assert!(!resolved.send_bearer);
        assert_eq!(resolved.url.as_str(), FRESH);
        // Test-only substitution AFTER exact HTTPS URL validation; no network
        // to a provider or storage domain. Exercise the real shared body GET.
        resolved.url = base.join("object").unwrap();
        let downloaded =
            finish_library_url_only(&http, &target, resolved, &AtomicBool::new(false)).unwrap();
        let receipt = downloaded.receipt();
        assert_eq!(receipt.library_node_id, NODE);
        assert_eq!(receipt.bytes, b"fixture bytes".len());
        assert_eq!(receipt.mime_type.as_deref(), Some("text/plain"));
        let hash: String = ring::digest::digest(&ring::digest::SHA256, b"fixture bytes")
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(receipt.sha256, hash);
        let serialized = serde_json::to_value(receipt).unwrap();
        assert!(serialized.get("file_id").is_none());
        assert!(!serialized.to_string().contains("sig="));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("explicit-file");
        let output = crate::export::PinnedOutput::prepare(&path).unwrap();
        downloaded.save_pinned(&output).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"fixture bytes");
        assert!(downloaded.save_pinned(&output).is_err());
        let mut partial = download_url(FRESH).unwrap();
        partial.url = base.join("partial").unwrap();
        assert!(finish_library_url_only(&http, &target, partial, &AtomicBool::new(false)).is_err());
        handle.join().unwrap();
    }
    #[test]
    fn fresh_node_change_fails_without_file_history_or_name_fallback() {
        let a = account();
        let adapter = Adapter::for_account(&a).unwrap();
        let mut changed_title = roster(FRESH);
        changed_title["items"][0]["title"] = json!("Changed");
        let mut became_file = roster(FRESH);
        became_file["items"][0]["file_id"] = json!("file-new");
        let mut duplicate = roster(FRESH);
        duplicate["items"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"other","node_id":NODE,"node_type":"file","download_url":FRESH}));
        for fresh in [
            json!({"items":[]}),
            changed_title,
            became_file,
            duplicate,
            roster("https://attacker.invalid/object"),
        ] {
            let (base, worker) = server(vec![json_reply(&roster(OLD)), json_reply(&fresh)]);
            let http = DotHttp {
                adapter: &adapter,
                account: &a,
                secret: Some(SECRET),
                root: base.join("backend-api").unwrap(),
            };
            let target = http.library(25).unwrap().url_only_target(&a, NODE).unwrap();
            // Even on a hypothetical regression, this negative metadata
            // fixture must never contact the resolved external URL.
            assert!(
                http.resolve_library_url_only(&target, &AtomicBool::new(false))
                    .is_err()
            );
            worker.join().unwrap();
        }
    }
    #[test]
    fn default_workspace_reported_scope_change_requires_new_observation() {
        let mut a = account();
        a.dot_account_id = None;
        let adapter = Adapter::for_account(&a).unwrap();
        let mut changed = roster(FRESH);
        changed["account_id"] = json!("different-default-workspace");
        changed["items"][0]["account_id"] = json!("different-default-workspace");
        let mut missing = roster(FRESH);
        missing.as_object_mut().unwrap().remove("account_id");
        missing["items"][0]
            .as_object_mut()
            .unwrap()
            .remove("account_id");
        for fresh in [changed, missing] {
            let (base, worker) =
                server_with_workspace(vec![json_reply(&roster(OLD)), json_reply(&fresh)], None);
            let http = DotHttp {
                adapter: &adapter,
                account: &a,
                secret: Some(SECRET),
                root: base.join("backend-api").unwrap(),
            };
            let target = http.library(25).unwrap().url_only_target(&a, NODE).unwrap();
            // Even on a hypothetical regression, this negative metadata
            // fixture must never contact the resolved external URL.
            assert!(
                http.resolve_library_url_only(&target, &AtomicBool::new(false))
                    .is_err()
            );
            worker.join().unwrap();
        }
    }
}

#[path = "dot_history_part.rs"]
mod history_part;
pub use history_part::{
    DirectHistoryPartPreview, GroupHistoryPreview, HistoryFileDownloadPlan, HistoryFileDownloaded,
    HistoryFileReceipt, HistoryPartDownloadError, HistoryPartDownloadPlan,
    HistoryPartDownloadResult, HistoryPartDownloaded, HistoryPartReceipt,
};

#[cfg(feature = "desktop-smoke")]
#[doc(hidden)]
pub use history_part::{
    direct_history_part_preview_for_desktop_fixture,
    group_history_file_preview_for_desktop_fixture, group_history_part_preview_for_desktop_fixture,
    history_file_downloaded_for_desktop_fixture, history_part_downloaded_for_desktop_fixture,
};
