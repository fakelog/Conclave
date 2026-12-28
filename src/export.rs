//! Safe text-only Markdown export. No remote fetch or evaluation.
use crate::{Error, Message, Result, Role};
use std::{collections::BTreeMap, fs::OpenOptions, io::Write, path::Path};
/// Caller-approved new local output, pinned before private observation.
pub struct PinnedOutput {
    path: std::path::PathBuf,
    parent: crate::export_html::OutputParent,
}
impl PinnedOutput {
    /// Relative user paths remain supported for downloads; capture the
    /// current working directory now, never after the remote operation.
    pub fn prepare(path: &Path) -> Result<Self> {
        use std::path::Component;
        if path.as_os_str().is_empty() || path.file_name().is_none() {
            return Err(Error::Invalid("new output filename"));
        }
        let path = if path.is_absolute() {
            path.to_owned()
        } else {
            std::env::current_dir()
                .map_err(|_| Error::Local)?
                .join(path)
        };
        let raw = path.to_str().ok_or(Error::Invalid("UTF-8 output path"))?;
        if raw.len() > 4096
            || raw.chars().any(char::is_control)
            || path.components().any(|c| {
                matches!(
                    c,
                    Component::ParentDir | Component::CurDir | Component::Prefix(_)
                )
            })
        {
            return Err(Error::Invalid("output path"));
        }
        let parent = crate::export_html::output_parent(&path)?;
        crate::export_html::ensure_absent(&parent, &path)?;
        Ok(Self { path, parent })
    }
    pub fn markdown(path: &Path) -> Result<Self> {
        if !path.is_absolute() || path.extension().and_then(|s| s.to_str()) != Some("md") {
            return Err(Error::Invalid("new absolute Markdown output path"));
        }
        Self::prepare(path)
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    /// Stable identity of the originally descriptor-pinned output directory.
    /// Review digests can bind it without exposing the descriptor or changing
    /// the existing shared create-new/no-follow write policy.
    pub(crate) fn parent_identity(&self) -> [u8; 16] {
        self.parent.identity()
    }
    /// Reject directory replacement/symlinks before any write. Use the
    /// original pinned descriptor, not the fresh pathname lookup.
    pub(crate) fn write(&self, bytes: &[u8], max: usize) -> Result<()> {
        let current = crate::export_html::output_parent(&self.path)?;
        if current.identity() != self.parent.identity() {
            return Err(Error::Conflict);
        }
        crate::export_html::write_exclusive_bytes(&self.parent, &self.path, bytes, max)
    }
}
/// Current transcript output never exposes text/attachment metadata for an
/// explicitly remote-deleted row. The local stored original remains untouched.
pub const REMOTE_DELETED_NOTICE: &str = "[Remote message deleted; retained local content omitted]";
pub fn is_remote_deleted(
    state: &crate::Snapshot,
    target: crate::export_html::TranscriptTarget,
    message: &Message,
) -> bool {
    match target {
        crate::export_html::TranscriptTarget::DirectAccount(id) => message
            .remote_id
            .as_deref()
            .is_some_and(|remote| state.dot_message_deleted_at(id, remote).is_some()),
        crate::export_html::TranscriptTarget::Group(id) => {
            state.dot_group_message_deleted_at(id, message.id).is_some()
        }
    }
}
pub fn current_transcript_row<'a>(
    state: &crate::Snapshot,
    target: crate::export_html::TranscriptTarget,
    message: &'a Message,
) -> std::borrow::Cow<'a, Message> {
    if !is_remote_deleted(state, target, message) {
        return std::borrow::Cow::Borrowed(message);
    }
    std::borrow::Cow::Owned(redacted_transcript_row(message))
}

/// Project a row using one ephemeral exact direct-route deletion index.
/// Equivalent to current_transcript_row(DirectAccount); avoids per-row
/// tombstone scans in long retained transcripts.
pub fn current_direct_transcript_row<'a>(
    index: &crate::dot_tombstone::DirectDeletionIndex<'_>,
    message: &'a Message,
) -> std::borrow::Cow<'a, Message> {
    if message
        .remote_id
        .as_deref()
        .is_some_and(|remote| index.contains(remote))
    {
        std::borrow::Cow::Owned(redacted_transcript_row(message))
    } else {
        std::borrow::Cow::Borrowed(message)
    }
}

/// Construct the exact redacted projection without first cloning the private
/// deleted text, attachments or journal. Explicit fields ensure a newly
/// added Message field cannot silently bypass the redaction policy.
fn redacted_transcript_row(message: &Message) -> Message {
    Message {
        id: message.id,
        role: message.role,
        text: REMOTE_DELETED_NOTICE.into(),
        created_at_ms: message.created_at_ms,
        delivery: message.delivery,
        member: message.member,
        remote_id: message.remote_id.clone(),
        final_deliverable: false,
        image: None,
        dot_image_approval: None,
        dot_attachments: Vec::new(),
        dot_observation: None,
        dot_file_upload: None,
        dot_reply_send: None,
        outbox_reviewed_at_ms: message.outbox_reviewed_at_ms,
    }
}
/// Exact deleted local row IDs, for invalidating private preview material.
pub(crate) fn deleted_row_ids(
    state: &crate::Snapshot,
    target: crate::export_html::TranscriptTarget,
) -> Vec<crate::Id> {
    let messages = match target {
        crate::export_html::TranscriptTarget::DirectAccount(id) => state.messages(id),
        crate::export_html::TranscriptTarget::Group(id) => state
            .rooms
            .iter()
            .find(|r| r.id == id)
            .map_or(&[][..], |r| r.messages.as_slice()),
    };
    messages
        .iter()
        .filter(|m| is_remote_deleted(state, target, m))
        .map(|m| m.id)
        .collect()
}
/// Markdown export/copy uses the same current-route redaction policy as HTML
/// and JSON. The caller still owns explicit target and destination review.
pub fn markdown_current(
    state: &crate::Snapshot,
    target: crate::export_html::TranscriptTarget,
    title: &str,
    messages: &[Message],
    names: &BTreeMap<crate::Id, String>,
) -> Result<String> {
    markdown_rows(
        title,
        messages
            .iter()
            .map(|m| current_transcript_row(state, target, m)),
        names,
    )
}
/// Same literal text serializer, limited to the independently validated
/// selected direct rows. No adjacent messages or attachment bytes.
pub(crate) fn markdown_selected_direct(
    state: &crate::Snapshot,
    account: &crate::Account,
    rows: &[&Message],
) -> Result<String> {
    let names = BTreeMap::from([(account.id, account.name.clone())]);
    let target = crate::export_html::TranscriptTarget::DirectAccount(account.id);
    markdown_rows(
        &account.name,
        rows.iter()
            .map(|m| current_transcript_row(state, target, m)),
        &names,
    )
}
pub fn markdown(
    title: &str,
    messages: &[Message],
    names: &BTreeMap<crate::Id, String>,
) -> Result<String> {
    markdown_rows(
        title,
        messages.iter().map(std::borrow::Cow::Borrowed),
        names,
    )
}
fn markdown_rows<'a>(
    title: &str,
    messages: impl Iterator<Item = std::borrow::Cow<'a, Message>>,
    names: &BTreeMap<crate::Id, String>,
) -> Result<String> {
    let title = title.replace(['\r', '\n'], " ");
    let mut out = format!("# {title}\n\n");
    for m in messages {
        let sender = match m.role {
            Role::User => "You".to_owned(),
            Role::System => "System".to_owned(),
            Role::Assistant => m
                .member
                .and_then(|id| names.get(&id).cloned())
                .unwrap_or_else(|| "Agent".into()),
        };
        let sender = sender.replace(['\r', '\n'], " ");
        out.push_str(&format!(
            "## {sender} · {:?}{}\n\n{}\n\n",
            m.delivery,
            if m.final_deliverable { " · FINAL" } else { "" },
            m.text
        ));
        if out.len() > 20 * 1024 * 1024 {
            return Err(Error::Limit);
        }
    }
    Ok(out)
}
pub fn write_new(path: &Path, content: &str) -> Result<()> {
    if path.extension().and_then(|s| s.to_str()) != Some("md") || content.len() > 20 * 1024 * 1024 {
        return Err(Error::Invalid("Markdown export"));
    }
    let mut o = OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(path).map_err(|_| Error::Local)?;
    f.write_all(content.as_bytes())
        .and_then(|_| f.sync_all())
        .map_err(|_| Error::Local)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::Delivery;
    #[test]
    fn remote_deletion_redacts_current_exports_and_invalidates_approvals() {
        use crate::{
            Account, Provider, Snapshot,
            export_html::{HtmlExportReview, TranscriptTarget},
            export_json::JsonExportReview,
        };
        let mut a =
            Account::new("fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some("fixture-profile".into());
        a.remote_room = Some("fixture-room".into());
        let mut state = Snapshot::default();
        state.add_account(a.clone()).unwrap();
        let mut m = Message::new(
            Role::Assistant,
            "[FINAL] retained old private content".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        m.remote_id = Some("fixture-row".into());
        state.append(a.id, m.clone()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let html_path = dir.path().join("fixture.html");
        let json_path = dir.path().join("fixture.json");
        let target = TranscriptTarget::DirectAccount(a.id);
        let old_html = HtmlExportReview::prepare(&state, target, &html_path).unwrap();
        let old_json = JsonExportReview::prepare_at(&state, target, &json_path, 1).unwrap();
        assert!(old_html.html().contains("retained old private content"));
        assert!(old_json.json().contains("retained old private content"));
        let gallery = crate::artifact_gallery::collect(&state);
        let key = gallery.items.first().unwrap().key.clone();
        assert!(crate::artifact_gallery::resolve(&state, &key).is_some());
        let old_memory = crate::dot_memory_snapshot::FastMemoryPlan::new(&state, a.id).unwrap();
        assert!(old_memory.matches(&state, a.id));
        let row = crate::dot_tombstone::RemoteTombstone::from_wire(&a, &serde_json::json!({"id":"fixture-row","room_id":"fixture-room","deleted_at":"2026-01-01T00:00:05Z"})).unwrap().unwrap();
        state.dot_tombstones.insert(&a, row).unwrap();
        assert_eq!(state.messages(a.id), &[m]);
        assert!(!old_memory.matches(&state, a.id));
        assert!(
            crate::dot_memory_snapshot::FastMemoryPlan::new(&state, a.id)
                .unwrap()
                .matches(&state, a.id)
        );
        assert!(
            old_html
                .save(&state, &old_html.summary().approval_sha256)
                .is_err()
        );
        assert!(
            old_json
                .save(&state, &old_json.summary().approval_sha256)
                .is_err()
        );
        assert!(!html_path.exists() && !json_path.exists());
        let html = HtmlExportReview::prepare(&state, target, &html_path).unwrap();
        let json = JsonExportReview::prepare_at(&state, target, &json_path, 1).unwrap();
        let markdown = markdown_current(
            &state,
            target,
            "fixture",
            state.messages(a.id),
            &BTreeMap::new(),
        )
        .unwrap();
        for text in [html.html(), json.json(), &markdown] {
            assert!(text.contains(REMOTE_DELETED_NOTICE));
            assert!(!text.contains("retained old private content"));
        }
        assert!(crate::artifact_gallery::resolve(&state, &key).is_none());
        assert!(crate::artifact_gallery::collect(&state).items.is_empty());
    }
    #[test]
    fn export_is_readable_never_overwrites() {
        let m = Message::new(
            Role::Assistant,
            "[FINAL] done".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        let s = markdown("Room", &[m], &BTreeMap::new()).unwrap();
        assert!(s.contains("FINAL") && s.contains("done"));
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("result.md");
        write_new(&p, &s).unwrap();
        assert!(write_new(&p, "replacement").is_err());
        assert_eq!(std::fs::read_to_string(p).unwrap(), s);
    }
}
