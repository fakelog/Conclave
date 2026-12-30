//! Private local JSON transcript, adapted from MIT BotArk's
//! buildBotTranscript/buildRoomTranscript and serializeTranscriptJson.
//! v2 public data shape, with a Conclave-only delivery field to preserve
//! local delivery uncertainty. No raw snapshots, provider routes or import.
use crate::{
    Delivery, Error, Id, Message, Provider, Result, Role, Snapshot,
    export_html::{
        OutputParent, TranscriptTarget, ensure_absent, output_parent, write_exclusive_bytes,
    },
};
use serde::Serialize;
use std::{
    collections::BTreeSet,
    io::Write,
    path::{Path, PathBuf},
};

pub const MAX_JSON_BYTES: usize = 20 * 1024 * 1024;
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct JsonExportSummary {
    pub target: TranscriptTarget,
    pub title: String,
    pub message_count: usize,
    pub bytes: usize,
    pub destination: PathBuf,
    pub exported_at_ms: u64,
    pub approval_sha256: String,
}
pub struct JsonExportReview {
    summary: JsonExportSummary,
    json: String,
    deleted_rows: Vec<crate::Id>,
}
impl JsonExportReview {
    pub fn prepare(state: &Snapshot, target: TranscriptTarget, destination: &Path) -> Result<Self> {
        Self::prepare_at(state, target, destination, crate::now_ms())
    }
    /// Explicit preview timestamp allows a separate CLI confirmation to
    /// regenerate identical bytes without relying on wall-clock coincidence.
    pub fn prepare_at(
        state: &Snapshot,
        target: TranscriptTarget,
        destination: &Path,
        exported_at_ms: u64,
    ) -> Result<Self> {
        validate_destination(destination)?;
        let parent = output_parent(destination)?;
        Self::prepare_pinned(state, target, destination, exported_at_ms, &parent)
    }
    fn prepare_pinned(
        state: &Snapshot,
        target: TranscriptTarget,
        destination: &Path,
        exported_at_ms: u64,
        parent: &OutputParent,
    ) -> Result<Self> {
        ensure_absent(parent, destination)?;
        let (title, messages, scope, platform, participants, direct_sender, kind) = match target {
            TranscriptTarget::DirectAccount(id) => {
                state.require_direct_owner(id)?;
                let account = state.account(id)?;
                let platform = platform(account.provider)?;
                let name = clean_inline(&account.name, "Bot");
                let title = format!("{name} ({})", platform.name);
                let participants = vec![
                    Participant::user(),
                    Participant::bot(name.clone(), platform.name.clone()),
                ];
                (
                    title,
                    state.messages(id),
                    serde_json::to_vec(account).map_err(|_| Error::Local)?,
                    Some(platform),
                    participants,
                    Some(name),
                    "bot",
                )
            }
            TranscriptTarget::Group(id) => {
                let mut rows = state.rooms.iter().filter(|r| r.id == id);
                let room = rows.next().ok_or(Error::NotFound)?;
                if rows.next().is_some() {
                    return Err(Error::Conflict);
                }
                let mut participants = vec![Participant::user()];
                for id in &room.members {
                    let account = state.account(*id)?;
                    participants.push(Participant::bot(
                        clean_inline(&account.name, "Bot"),
                        platform(account.provider)?.name,
                    ));
                }
                // Membership epochs bind leave/rejoin even when the member IDs
                // and rendered messages happen to remain identical.
                let scope = serde_json::to_vec(&(&room.members, &room.member_epochs))
                    .map_err(|_| Error::Local)?;
                (
                    clean_inline(&room.name, "Conversation"),
                    room.messages.as_slice(),
                    scope,
                    None,
                    participants,
                    None,
                    "room",
                )
            }
        };
        let json = render_document(
            state,
            target,
            RenderHeader {
                title: &title,
                platform,
                participants,
                direct_sender: direct_sender.as_deref(),
                kind,
            },
            messages.iter(),
            exported_at_ms,
        )?;
        let ids = serde_json::to_vec(&messages.iter().map(|m| m.id).collect::<Vec<Id>>())
            .map_err(|_| Error::Local)?;
        let target_bytes = serde_json::to_vec(&target).map_err(|_| Error::Local)?;
        let approval_sha256 = hash_parts(&[
            b"conclave.local-json-export.v1",
            &target_bytes,
            &scope,
            &ids,
            destination
                .to_str()
                .ok_or(Error::Invalid("UTF-8 export path"))?
                .as_bytes(),
            &parent.identity(),
            json.as_bytes(),
        ]);
        Ok(Self {
            summary: JsonExportSummary {
                target,
                title,
                message_count: messages.len(),
                bytes: json.len(),
                destination: destination.to_owned(),
                exported_at_ms,
                approval_sha256,
            },
            json,
            deleted_rows: crate::export::deleted_row_ids(state, target),
        })
    }
    pub fn matches_deletion_state(&self, state: &Snapshot) -> bool {
        self.deleted_rows == crate::export::deleted_row_ids(state, self.summary.target)
    }
    pub fn summary(&self) -> &JsonExportSummary {
        &self.summary
    }
    pub fn json(&self) -> &str {
        &self.json
    }
    pub fn save(&self, state: &Snapshot, approved_sha256: &str) -> Result<()> {
        if approved_sha256 != self.summary.approval_sha256 {
            return Err(Error::Conflict);
        }
        let parent = output_parent(&self.summary.destination)?;
        let current = Self::prepare_pinned(
            state,
            self.summary.target,
            &self.summary.destination,
            self.summary.exported_at_ms,
            &parent,
        )?;
        if current.summary != self.summary || current.json != self.json {
            return Err(Error::Conflict);
        }
        write_exclusive_bytes(
            &parent,
            &self.summary.destination,
            self.json.as_bytes(),
            MAX_JSON_BYTES,
        )
    }
}

struct RenderHeader<'a> {
    title: &'a str,
    platform: Option<Platform>,
    participants: Vec<Participant>,
    direct_sender: Option<&'a str>,
    kind: &'static str,
}

/// One bounded schema-v2 serializer for whole transcripts and reviewed
/// subsets; the caller provides the exact ordered rows, not a Snapshot dump.
fn render_document<'a>(
    state: &Snapshot,
    target: TranscriptTarget,
    header: RenderHeader<'_>,
    messages: impl ExactSizeIterator<Item = &'a Message>,
    exported_at_ms: u64,
) -> Result<String> {
    let RenderHeader {
        title,
        platform,
        participants,
        direct_sender,
        kind,
    } = header;
    if messages.len() > 10_000 {
        return Err(Error::Limit);
    }
    let mut seen = BTreeSet::new();
    let participants: Vec<_> = participants
        .into_iter()
        .filter(|p| seen.insert((p.role, p.name.clone(), p.platform.clone())))
        .collect();
    let exported_at = iso_timestamp(exported_at_ms).ok_or(Error::Invalid("export timestamp"))?;
    let mut rows = Vec::with_capacity(messages.len());
    let mut size = title.len();
    for message in messages {
        let message = crate::export::current_transcript_row(state, target, message);
        let row = row(state, &message, direct_sender)?;
        // Bound retained allocations before final serialization; the
        // bounded writer below also accounts for escaping and punctuation.
        size = size
            .checked_add(
                row.text.len()
                    + row.sender.len()
                    + row
                        .attachments
                        .iter()
                        .map(|a| a.name.len() + a.mime_type.as_deref().map_or(0, str::len))
                        .sum::<usize>()
                    + 128,
            )
            .ok_or(Error::Limit)?;
        if size > MAX_JSON_BYTES {
            return Err(Error::Limit);
        }
        rows.push(row);
    }
    let doc = Document {
        schema_version: 2,
        kind,
        title,
        exported_at,
        platform,
        participants,
        messages: rows,
    };
    let mut writer = BoundedWriter(Vec::new());
    serde_json::to_writer_pretty(&mut writer, &doc).map_err(|e| {
        if e.is_io() {
            Error::Limit
        } else {
            Error::Local
        }
    })?;
    writer.write_all(b"\n").map_err(|_| Error::Limit)?;
    let json = String::from_utf8(writer.0).map_err(|_| Error::Local)?;
    Ok(json)
}

/// Exact selected rows have already passed direct_export's ownership,
/// eligibility and ordered-selection checks. Never widen to account history.
pub(crate) fn render_selected_direct(
    state: &Snapshot,
    account: &crate::Account,
    rows: &[&Message],
    exported_at_ms: u64,
) -> Result<String> {
    let platform = platform(account.provider)?;
    let name = clean_inline(&account.name, "Bot");
    let title = format!("{name} ({})", platform.name);
    let participants = vec![
        Participant::user(),
        Participant::bot(name.clone(), platform.name.clone()),
    ];
    render_document(
        state,
        TranscriptTarget::DirectAccount(account.id),
        RenderHeader {
            title: &title,
            platform: Some(platform),
            participants,
            direct_sender: Some(&name),
            kind: "bot",
        },
        rows.iter().copied(),
        exported_at_ms,
    )
}

fn validate_destination(path: &Path) -> Result<()> {
    use std::path::Component;
    let raw = path.to_str().ok_or(Error::Invalid("UTF-8 export path"))?;
    if !path.is_absolute()
        || path.extension().and_then(|e| e.to_str()) != Some("json")
        || raw.len() > 4096
        || raw.chars().any(char::is_control)
        || raw.split('/').any(|part| matches!(part, "." | ".."))
        || path.components().any(|c| {
            matches!(
                c,
                Component::ParentDir | Component::CurDir | Component::Prefix(_)
            )
        })
    {
        return Err(Error::Invalid("new absolute JSON output path"));
    }
    Ok(())
}
fn hash_parts(parts: &[&[u8]]) -> String {
    let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
    for part in parts {
        hash.update(&(part.len() as u64).to_be_bytes());
        hash.update(part);
    }
    hash.finish()
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
struct BoundedWriter(Vec<u8>);
impl Write for BoundedWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > MAX_JSON_BYTES.saturating_sub(self.0.len()) {
            return Err(std::io::Error::other("JSON export limit"));
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Document<'a> {
    schema_version: u8,
    kind: &'static str,
    title: &'a str,
    exported_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    platform: Option<Platform>,
    participants: Vec<Participant>,
    messages: Vec<JsonMessage>,
}
#[derive(Serialize)]
struct Platform {
    id: String,
    name: String,
}
fn platform(provider: Provider) -> Result<Platform> {
    let id = serde_json::to_value(provider).map_err(|_| Error::Local)?;
    let id = if provider == Provider::GeminiApi {
        "gemini"
    } else {
        id.as_str().ok_or(Error::Local)?
    };
    let name = if provider == Provider::Dot {
        "Dot"
    } else {
        provider.label()
    };
    Ok(Platform {
        id: id.into(),
        name: name.into(),
    })
}
#[derive(Serialize)]
struct Participant {
    name: String,
    role: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    platform: Option<String>,
}
impl Participant {
    fn user() -> Self {
        Self {
            name: "Me".into(),
            role: "user",
            platform: None,
        }
    }
    fn bot(name: String, platform: String) -> Self {
        Self {
            name,
            role: "bot",
            platform: Some(platform),
        }
    }
}
#[derive(Serialize)]
struct JsonMessage {
    sender: String,
    role: Role,
    #[serde(skip_serializing_if = "Option::is_none")]
    timestamp: Option<String>,
    text: String,
    // Conclave extension. In particular Accepted is not proof of a reply,
    // Unknown must not become Failed or Completed during export.
    delivery: Delivery,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    attachments: Vec<Attachment>,
    #[serde(rename = "final", skip_serializing_if = "is_false")]
    final_deliverable: bool,
}
fn is_false(value: &bool) -> bool {
    !*value
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Attachment {
    kind: &'static str,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    mime_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    size: Option<u64>,
}
fn metadata_attachment(
    name: Option<&str>,
    mime: Option<&str>,
    size: Option<u64>,
    force_image: bool,
) -> Attachment {
    let mime_type = mime
        .filter(|m| {
            m.len() <= 128
                && m.split_once('/')
                    .is_some_and(|(a, b)| !a.is_empty() && !b.is_empty())
                && m.bytes().all(|b| {
                    b.is_ascii_alphanumeric() || matches!(b, b'/' | b'+' | b'-' | b'.' | b'_')
                })
        })
        .map(str::to_owned);
    let kind = if force_image
        || mime_type
            .as_ref()
            .is_some_and(|m| m.to_ascii_lowercase().starts_with("image/"))
    {
        "image"
    } else {
        "file"
    };
    let name = name
        .filter(|n| n.len() <= 256 && !n.contains(['/', '\\', ':']) && !matches!(*n, "." | ".."))
        .map(|n| clean_inline(n, kind))
        .unwrap_or_else(|| {
            if kind == "image" {
                "image".into()
            } else {
                "attachment".into()
            }
        });
    Attachment {
        kind,
        name,
        mime_type,
        size,
    }
}
fn row(state: &Snapshot, message: &Message, direct: Option<&str>) -> Result<JsonMessage> {
    if message.text.len() > crate::MAX_TEXT || message.dot_attachments.len() > 128 {
        return Err(Error::Limit);
    }
    let sender = match message.role {
        Role::User => "Me".into(),
        Role::System => "System".into(),
        Role::Assistant => direct
            .map(str::to_owned)
            .or_else(|| {
                message
                    .member
                    .and_then(|id| state.account(id).ok())
                    .map(|a| clean_inline(&a.name, "Bot"))
            })
            .unwrap_or_else(|| "Agent".into()),
    };
    let mut attachments: Vec<_> = message
        .dot_attachments
        .iter()
        .map(|a| metadata_attachment(a.name.as_deref(), a.mime_type.as_deref(), None, false))
        .collect();
    if let Some(image) = &message.image {
        attachments.push(metadata_attachment(
            None,
            Some("image/png"),
            Some(image.bytes as u64),
            true,
        ));
    }
    if let Some(journal) = &message.dot_file_upload {
        if journal.files.len() > 128 {
            return Err(Error::Limit);
        }
        attachments.extend(
            journal.files.iter().map(|f| {
                metadata_attachment(Some(&f.name), Some(&f.mime_type), Some(f.bytes), false)
            }),
        );
    }
    Ok(JsonMessage {
        sender,
        role: message.role,
        timestamp: (message.created_at_ms != 0)
            .then(|| iso_timestamp(message.created_at_ms))
            .flatten(),
        text: message.text.clone(),
        delivery: message.delivery,
        attachments,
        final_deliverable: message.final_deliverable,
    })
}
fn iso_timestamp(ms: u64) -> Option<String> {
    let date = time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000).ok()?;
    if !(0..=9999).contains(&date.year()) {
        return None;
    }
    Some(format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        date.year(),
        date.month() as u8,
        date.day(),
        date.hour(),
        date.minute(),
        date.second(),
        date.millisecond()
    ))
}
fn clean_inline(text: &str, fallback: &str) -> String {
    // Match display names; preserve visible content rather than silently
    // redacting it. JSON escaping handles all strings as inert data.
    if text.trim().is_empty() {
        fallback.into()
    } else {
        text.to_owned()
    }
}
