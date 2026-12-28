//! Standalone local transcript document, inspired by MIT BotArk's
//! ShareConversationDialog buildStandaloneShareHtml. Unlike the upstream
//! formatting helper this renderer never interprets message Markdown/HTML,
//! creates links, embeds media, or loads scripts/resources.
use crate::{Error, Id, Message, Result, Role, Snapshot};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    io::Write,
    path::{Path, PathBuf},
};

pub const MAX_HTML_BYTES: usize = 20 * 1024 * 1024;
const HEADER: &str = r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; script-src 'none'; connect-src 'none'; img-src 'none'; media-src 'none'; font-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>"#;
const STYLE: &str = r#"</title><style>
:root{color-scheme:light dark;--bg:#f5f2eb;--card:#fff;--ink:#252522;--dim:#666;--line:#ddd9d2;--bot:#f2efe9;--user:#23463c;--userink:#fff}
@media(prefers-color-scheme:dark){:root{--bg:#161817;--card:#202321;--ink:#eee;--dim:#b5b8b2;--line:#414441;--bot:#30342f;--user:#b8d6c9;--userink:#14211c}}
*{box-sizing:border-box}
body{margin:0;padding:24px;background:var(--bg);color:var(--ink);font:15px/1.6 system-ui,sans-serif}
.sheet{max-width:880px;margin:auto;background:var(--card);border:1px solid var(--line);border-radius:16px;overflow:hidden}
header,footer{padding:20px;border-bottom:1px solid var(--line)}
footer{border-bottom:none;border-top:1px solid var(--line)}
h1{font-size:22px;margin:0;overflow-wrap:anywhere}
main{display:flex;flex-direction:column;gap:16px;padding:20px}
article{display:flex;flex-direction:column;align-items:flex-start;gap:4px;min-width:0}
article.user{align-items:flex-end}
.meta,.note,footer{font-size:12px;color:var(--dim);overflow-wrap:anywhere}
.bubble{max-width:88%;min-width:0;background:var(--bot);padding:12px 16px;border-radius:12px;overflow-wrap:anywhere}
.user .bubble{background:var(--user);color:var(--userink)}
.text{white-space:pre-wrap;overflow-wrap:anywhere;unicode-bidi:plaintext}
.attachments{font-size:12px;overflow-wrap:anywhere;margin:8px 0 0;padding-left:20px}
</style></head><body><div class="sheet"><header><h1>"#;
const FOOTER: &str = "</main><footer>Local transcript export. No live resources, remote upload or share link.</footer></div></body></html>\n";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum TranscriptTarget {
    DirectAccount(Id),
    Group(Id),
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HtmlExportSummary {
    pub target: TranscriptTarget,
    pub title: String,
    pub message_count: usize,
    pub bytes: usize,
    pub destination: PathBuf,
    pub approval_sha256: String,
}
/// The exact rendered bytes and output destination are pinned by the review.
/// Saving requires the reviewed SHA, then regenerates against current state
/// and the destination's current pinned parent identity.
pub struct HtmlExportReview {
    summary: HtmlExportSummary,
    html: String,
    deleted_rows: Vec<Id>,
}
impl HtmlExportReview {
    pub fn prepare(state: &Snapshot, target: TranscriptTarget, destination: &Path) -> Result<Self> {
        validate_destination(destination)?;
        let parent = output_parent(destination)?;
        Self::prepare_pinned(state, target, destination, &parent)
    }
    fn prepare_pinned(
        state: &Snapshot,
        target: TranscriptTarget,
        destination: &Path,
        parent: &OutputParent,
    ) -> Result<Self> {
        ensure_absent(parent, destination)?;
        let (title, messages, direct_name, scope) = match target {
            TranscriptTarget::DirectAccount(id) => {
                state.require_direct_owner(id)?;
                let account = state.account(id)?;
                // Bind the selected route/session and not an account's other
                // saved conversations or independent native journal.
                let scope = serde_json::to_vec(account).map_err(|_| Error::Local)?;
                (
                    account.name.clone(),
                    state.messages(id),
                    Some(account.name.as_str()),
                    scope,
                )
            }
            TranscriptTarget::Group(id) => {
                let mut rows = state.rooms.iter().filter(|r| r.id == id);
                let room = rows.next().ok_or(Error::NotFound)?;
                if rows.next().is_some() {
                    return Err(Error::Conflict);
                }
                // Local room transcript only, NOT the account conversations,
                // pending observations, or private group-member archives.
                let scope = serde_json::to_vec(&(&room.members, &room.member_epochs))
                    .map_err(|_| Error::Local)?;
                (room.name.clone(), room.messages.as_slice(), None, scope)
            }
        };
        let names: BTreeMap<_, _> = state
            .accounts
            .iter()
            .map(|a| (a.id, a.name.as_str()))
            .collect();
        let html = render(&title, messages.iter(), direct_name, &names, state, target)?;
        let ids = serde_json::to_vec(&messages.iter().map(|m| m.id).collect::<Vec<_>>())
            .map_err(|_| Error::Local)?;
        let target_bytes = serde_json::to_vec(&target).map_err(|_| Error::Local)?;
        let parent_identity = parent.identity();
        let approval_sha256 = hash_parts(&[
            b"conclave.local-html-export.v1",
            &target_bytes,
            &scope,
            &ids,
            destination
                .to_str()
                .ok_or(Error::Invalid("UTF-8 export path"))?
                .as_bytes(),
            &parent_identity,
            html.as_bytes(),
        ]);
        let summary = HtmlExportSummary {
            target,
            title,
            message_count: messages.len(),
            bytes: html.len(),
            destination: destination.to_owned(),
            approval_sha256,
        };
        Ok(Self {
            summary,
            html,
            deleted_rows: crate::export::deleted_row_ids(state, target),
        })
    }
    pub fn matches_deletion_state(&self, state: &Snapshot) -> bool {
        self.deleted_rows == crate::export::deleted_row_ids(state, self.summary.target)
    }
    pub fn summary(&self) -> &HtmlExportSummary {
        &self.summary
    }
    /// Plain self-contained HTML bytes for a local reviewed preview. Never
    /// pass them as a remote request, executable script or rich chat message.
    pub fn html(&self) -> &str {
        &self.html
    }
    /// User explicitly confirmed the exact preview SHA, target and path.
    /// Recheck all of it before opening an output writer.
    pub fn save(&self, state: &Snapshot, approved_sha256: &str) -> Result<()> {
        if approved_sha256 != self.summary.approval_sha256 {
            return Err(Error::Conflict);
        }
        let parent = output_parent(&self.summary.destination)?;
        let current = Self::prepare_pinned(
            state,
            self.summary.target,
            &self.summary.destination,
            &parent,
        )?;
        if current.summary != self.summary || current.html != self.html {
            return Err(Error::Conflict);
        }
        // The identical verified directory descriptor is used for the
        // digest comparison and O_EXCL write; no path re-resolution.
        write_exclusive(&parent, &self.summary.destination, &self.html)
    }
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
fn bounded_push(out: &mut String, value: &str) -> Result<()> {
    if out.len().checked_add(value.len()).ok_or(Error::Limit)? > MAX_HTML_BYTES {
        return Err(Error::Limit);
    }
    out.push_str(value);
    Ok(())
}
fn escaped(out: &mut String, raw: &str) -> Result<()> {
    for c in raw.chars() {
        match c {
            '&' => bounded_push(out, "&amp;")?,
            '<' => bounded_push(out, "&lt;")?,
            '>' => bounded_push(out, "&gt;")?,
            '"' => bounded_push(out, "&quot;")?,
            '\'' => bounded_push(out, "&#39;")?,
            // HTML parser ignores NUL, so display an explicit replacement.
            // Other controls except whitespace are displayed as inert markers.
            c if c.is_control() && !matches!(c, '\n' | '\r' | '\t') => {
                bounded_push(out, &format!("[U+{:04X}]", c as u32))?
            }
            c if matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}') => {
                bounded_push(out, &format!("[U+{:04X}]", c as u32))?
            }
            c => bounded_push(out, c.encode_utf8(&mut [0; 4]))?,
        }
    }
    Ok(())
}
fn render<'a>(
    title: &str,
    messages: impl ExactSizeIterator<Item = &'a Message>,
    direct_name: Option<&str>,
    names: &BTreeMap<Id, &str>,
    state: &Snapshot,
    target: TranscriptTarget,
) -> Result<String> {
    if messages.len() > 10_000 {
        return Err(Error::Limit);
    }
    let mut out = String::new();
    bounded_push(&mut out, HEADER)?;
    escaped(&mut out, title)?;
    bounded_push(&mut out, STYLE)?;
    escaped(&mut out, title)?;
    bounded_push(
        &mut out,
        &format!(
            "</h1><div class=\"note\">{} local messages · {}</div></header><main>",
            messages.len(),
            if direct_name.is_some() {
                "Direct transcript"
            } else {
                "Group transcript only"
            }
        ),
    )?;
    for m in messages {
        let m = crate::export::current_transcript_row(state, target, m);
        let (class, sender) = match m.role {
            Role::User => ("user", "You"),
            Role::System => ("system", "System"),
            Role::Assistant => (
                "assistant",
                m.member
                    .and_then(|id| names.get(&id).copied())
                    .or(direct_name)
                    .unwrap_or("Agent"),
            ),
        };
        bounded_push(
            &mut out,
            &format!("<article class=\"{class}\"><div class=\"meta\">"),
        )?;
        escaped(&mut out, sender)?;
        // Delivery labels are fixed enum values, time is the recorded numeric
        // value rather than a generated timestamp. Unknown time stays unknown.
        let time = if m.created_at_ms == 0 {
            "time unavailable".into()
        } else {
            format!("UTC epoch ms {}", m.created_at_ms)
        };
        escaped(
            &mut out,
            &format!(
                " · {:?}{} · {time}",
                m.delivery,
                if m.final_deliverable { " · FINAL" } else { "" }
            ),
        )?;
        bounded_push(&mut out, "</div><div class=\"bubble\"><div class=\"text\">")?;
        escaped(&mut out, &m.text)?;
        bounded_push(&mut out, "</div>")?;
        if !m.dot_attachments.is_empty() || m.image.is_some() || m.dot_file_upload.is_some() {
            bounded_push(&mut out, "<ul class=\"attachments\">")?;
            for a in &m.dot_attachments {
                bounded_push(&mut out, "<li>Attachment: ")?;
                escaped(&mut out, a.name.as_deref().unwrap_or("unnamed"))?;
                if let Some(mime) = &a.mime_type {
                    bounded_push(&mut out, " · ")?;
                    escaped(&mut out, mime)?;
                }
                bounded_push(&mut out, " (metadata only)</li>")?;
            }
            if let Some(image) = &m.image {
                bounded_push(
                    &mut out,
                    &format!(
                        "<li>Image: {}×{} · {} bytes (metadata only)</li>",
                        image.width, image.height, image.bytes
                    ),
                )?;
            }
            if let Some(journal) = &m.dot_file_upload {
                for file in &journal.files {
                    bounded_push(&mut out, "<li>Reviewed file: ")?;
                    escaped(&mut out, &file.name)?;
                    bounded_push(&mut out, " · ")?;
                    escaped(&mut out, &file.mime_type)?;
                    bounded_push(
                        &mut out,
                        &format!(" · {} bytes (metadata only)</li>", file.bytes),
                    )?;
                }
            }
            bounded_push(&mut out, "</ul>")?;
        }
        bounded_push(&mut out, "</div></article>\n")?;
    }
    bounded_push(&mut out, FOOTER)?;
    Ok(out)
}

/// Exact selected rows are already scope-validated by direct_export. Reuse
/// the inert standalone serializer without copying their potentially large bodies.
pub(crate) fn render_selected_direct(
    state: &Snapshot,
    account: &crate::Account,
    rows: &[&Message],
) -> Result<String> {
    let names = BTreeMap::from([(account.id, account.name.as_str())]);
    render(
        &account.name,
        rows.iter().copied(),
        Some(account.name.as_str()),
        &names,
        state,
        TranscriptTarget::DirectAccount(account.id),
    )
}

fn validate_destination(path: &Path) -> Result<()> {
    use std::path::Component;
    let raw = path.to_str().ok_or(Error::Invalid("UTF-8 export path"))?;
    if !path.is_absolute()
        || raw.len() > 4096
        || raw.chars().any(char::is_control)
        || path.extension().and_then(|s| s.to_str()) != Some("html")
        || path.file_name().is_none()
        || path.components().any(|c| {
            matches!(
                c,
                Component::ParentDir | Component::CurDir | Component::Prefix(_)
            )
        })
    {
        return Err(Error::Invalid("new absolute .html path required"));
    }
    Ok(())
}
#[cfg(target_os = "linux")]
pub(crate) struct OutputParent {
    fd: rustix::fd::OwnedFd,
    dev: u64,
    ino: u64,
}
#[cfg(target_os = "linux")]
impl OutputParent {
    pub(crate) fn identity(&self) -> [u8; 16] {
        let mut bytes = [0; 16];
        bytes[..8].copy_from_slice(&self.dev.to_be_bytes());
        bytes[8..].copy_from_slice(&self.ino.to_be_bytes());
        bytes
    }
}
#[cfg(target_os = "linux")]
pub(crate) fn output_parent(path: &Path) -> Result<OutputParent> {
    use rustix::fs::{Mode, OFlags, fstat, open, openat};
    use std::path::Component;
    let parent = path.parent().ok_or(Error::Invalid("export parent"))?;
    let flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut fd = open("/", flags, Mode::empty()).map_err(|_| Error::Local)?;
    for name in parent.components() {
        match name {
            Component::RootDir => {}
            Component::Normal(name) => {
                fd = openat(&fd, name, flags, Mode::empty()).map_err(|_| Error::Local)?
            }
            _ => return Err(Error::Invalid("export parent")),
        }
    }
    let stat = fstat(&fd).map_err(|_| Error::Local)?;
    Ok(OutputParent {
        fd,
        dev: stat.st_dev,
        ino: stat.st_ino,
    })
}
#[cfg(target_os = "linux")]
pub(crate) fn ensure_absent(parent: &OutputParent, path: &Path) -> Result<()> {
    use rustix::{
        fs::{AtFlags, statat},
        io::Errno,
    };
    match statat(
        &parent.fd,
        path.file_name().ok_or(Error::Invalid("export filename"))?,
        AtFlags::SYMLINK_NOFOLLOW,
    ) {
        Ok(_) => Err(Error::Conflict),
        Err(Errno::NOENT) => Ok(()),
        Err(_) => Err(Error::Local),
    }
}
pub(crate) fn write_exclusive(parent: &OutputParent, path: &Path, html: &str) -> Result<()> {
    write_exclusive_bytes(parent, path, html.as_bytes(), MAX_HTML_BYTES)
}
#[cfg(target_os = "linux")]
pub(crate) fn write_exclusive_bytes(
    parent: &OutputParent,
    path: &Path,
    bytes: &[u8],
    max: usize,
) -> Result<()> {
    use rustix::{
        fs::{Mode, OFlags, fchmod, openat},
        io::Errno,
    };
    if bytes.len() > max {
        return Err(Error::Limit);
    }
    let mode = Mode::RUSR | Mode::WUSR;
    let fd = openat(
        &parent.fd,
        path.file_name().ok_or(Error::Invalid("export filename"))?,
        OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        mode,
    )
    .map_err(|e| {
        if e == Errno::EXIST {
            Error::Conflict
        } else {
            Error::Local
        }
    })?;
    fchmod(&fd, mode).map_err(|_| Error::Local)?;
    let mut file = std::fs::File::from(fd);
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|_| Error::Local)
}
#[cfg(not(target_os = "linux"))]
pub(crate) struct OutputParent;
#[cfg(not(target_os = "linux"))]
impl OutputParent {
    pub(crate) fn identity(&self) -> [u8; 16] {
        [0; 16]
    }
}
#[cfg(not(target_os = "linux"))]
pub(crate) fn output_parent(_: &Path) -> Result<OutputParent> {
    Err(Error::Unsupported)
}
#[cfg(not(target_os = "linux"))]
pub(crate) fn ensure_absent(_: &OutputParent, _: &Path) -> Result<()> {
    Err(Error::Unsupported)
}
#[cfg(not(target_os = "linux"))]
pub(crate) fn write_exclusive_bytes(_: &OutputParent, _: &Path, _: &[u8], _: usize) -> Result<()> {
    Err(Error::Unsupported)
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use crate::{Account, Delivery, Provider, RoomMode, dot::RemoteAttachment};
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
    fn fixture() -> (Snapshot, Id, Id, Id) {
        let mut state = Snapshot::default();
        let mut a = Account::new(
            "Direct <script>desk</script>",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        a.remote_profile = Some("direct-profile".into());
        a.remote_room = Some("direct-room".into());
        let direct = a.id;
        state.add_account(a).unwrap();
        let mut b = Account::new(
            "Group bot <img onerror=x>",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        b.remote_profile = Some("group-profile".into());
        b.remote_room = Some("group-room".into());
        let member = b.id;
        state.add_account(b).unwrap();
        let mut m=Message::new(Role::Assistant,"<script>alert('x')</script> <img src=\"https://evil.invalid/pixel\"> [link](https://evil.invalid)\n<&".into(),None,Delivery::Accepted).unwrap();
        m.remote_id = Some("private-remote-secret".into());
        m.created_at_ms = 0;
        m.dot_attachments.push(RemoteAttachment {
            attachment_id: Some("private-attachment-id".into()),
            file_id: Some("file-privateid".into()),
            name: Some("attachment<&.txt".into()),
            mime_type: Some("text/plain".into()),
        });
        state.append(direct, m).unwrap();
        state
            .append(
                member,
                Message::new(
                    Role::Assistant,
                    "SECRET PRIOR GROUP MEMBER DM".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        let owner = state
            .create_owned_room("Group <b>title</b>", vec![member], RoomMode::Manual)
            .unwrap();
        let room = state.rooms.iter_mut().find(|r| r.id == owner).unwrap();
        room.messages.push(
            Message::new(
                Role::Assistant,
                "Actual group local text <iframe>".into(),
                Some(member),
                Delivery::Accepted,
            )
            .unwrap(),
        );
        (state, direct, member, owner)
    }
    #[test]
    fn escaped_local_only_group_scope_and_metadata() {
        let (state, direct, member, owner) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let review = HtmlExportReview::prepare(
            &state,
            TranscriptTarget::DirectAccount(direct),
            &dir.path().join("direct.html"),
        )
        .unwrap();
        let html = review.html();
        assert!(html.contains("default-src 'none'") && html.contains("script-src 'none'"));
        assert!(html.contains("Direct &lt;script&gt;desk&lt;/script&gt;"));
        assert!(html.contains("&lt;script&gt;alert(&#39;x&#39;)&lt;/script&gt;"));
        assert!(html.contains("&lt;img src=&quot;https://evil.invalid/pixel&quot;&gt;"));
        assert!(html.contains("attachment&lt;&amp;.txt") && html.contains("text/plain"));
        assert!(html.contains("time unavailable"));
        for forbidden in [
            "<script",
            "<img",
            "<iframe",
            "<a ",
            "private-remote-secret",
            "private-attachment-id",
            "file-privateid",
            "SECRET PRIOR GROUP MEMBER DM",
            "Actual group local text",
        ] {
            assert!(!html.contains(forbidden), "{forbidden}");
        }
        assert!(
            HtmlExportReview::prepare(
                &state,
                TranscriptTarget::DirectAccount(member),
                &dir.path().join("member.html")
            )
            .is_err()
        );
        let group = HtmlExportReview::prepare(
            &state,
            TranscriptTarget::Group(owner),
            &dir.path().join("group.html"),
        )
        .unwrap();
        assert!(group.html().contains("Group &lt;b&gt;title&lt;/b&gt;"));
        assert!(group.html().contains("Group bot &lt;img onerror=x&gt;"));
        assert!(
            group
                .html()
                .contains("Actual group local text &lt;iframe&gt;")
        );
        assert!(!group.html().contains("SECRET PRIOR GROUP MEMBER DM"));
        assert!(!group.html().contains("Direct &lt;script&gt;"));
        assert_eq!(group.summary().message_count, 1);
    }
    #[test]
    fn review_fingerprint_stale_scope_path_no_overwrite_private_mode() {
        let (mut state, direct, _, _) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("review.html");
        let review =
            HtmlExportReview::prepare(&state, TranscriptTarget::DirectAccount(direct), &path)
                .unwrap();
        assert!(!path.exists());
        let approved = review.summary().approval_sha256.clone();
        assert!(review.save(&state, "fake").is_err());
        assert!(!path.exists());
        state
            .append(
                direct,
                Message::new(Role::User, "new content".into(), None, Delivery::Accepted).unwrap(),
            )
            .unwrap();
        assert!(review.save(&state, &approved).is_err());
        assert!(!path.exists());
        let review =
            HtmlExportReview::prepare(&state, TranscriptTarget::DirectAccount(direct), &path)
                .unwrap();
        let other = HtmlExportReview::prepare(
            &state,
            TranscriptTarget::DirectAccount(direct),
            &dir.path().join("other.html"),
        )
        .unwrap();
        assert_ne!(
            other.summary().approval_sha256,
            review.summary().approval_sha256
        );
        review
            .save(&state, &review.summary().approval_sha256)
            .unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), review.html());
        let metadata = std::fs::metadata(&path).unwrap();
        assert_eq!(metadata.permissions().mode() & 0o777, 0o600);
        assert_eq!(metadata.nlink(), 1);
        assert!(
            review
                .save(&state, &review.summary().approval_sha256)
                .is_err()
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), review.html());
    }
    #[test]
    fn symlinks_parent_replacement_and_bad_extensions_fail_closed() {
        let (state, direct, _, _) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let target = TranscriptTarget::DirectAccount(direct);
        let parent = dir.path().join("parent");
        std::fs::create_dir(&parent).unwrap();
        let alias = dir.path().join("alias");
        symlink(&parent, &alias).unwrap();
        assert!(HtmlExportReview::prepare(&state, target, &alias.join("x.html")).is_err());
        let dangling = parent.join("dangling.html");
        symlink(parent.join("not-present"), &dangling).unwrap();
        assert!(HtmlExportReview::prepare(&state, target, &dangling).is_err());
        let path = parent.join("approved.html");
        let review = HtmlExportReview::prepare(&state, target, &path).unwrap();
        std::fs::rename(&parent, dir.path().join("old-parent")).unwrap();
        std::fs::create_dir(&parent).unwrap();
        assert!(
            review
                .save(&state, &review.summary().approval_sha256)
                .is_err()
        );
        assert!(!path.exists());
        assert!(!dir.path().join("old-parent/approved.html").exists());
        assert!(HtmlExportReview::prepare(&state, target, Path::new("relative.html")).is_err());
        assert!(HtmlExportReview::prepare(&state, target, &parent.join("wrong.md")).is_err());
        assert!(HtmlExportReview::prepare(&state, target, &parent.join("../wrong.html")).is_err());
    }
}
