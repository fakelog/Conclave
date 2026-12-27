//! Local WorkspaceCanvas artifact lens, adapted from MIT BotArk
//! canvasModel.ts collectArtifacts / scanFences / isSubstantialMarkdown.
//! Only current owner-visible transcripts; no retained DM, archived session,
//! widget HTML, links, attachment download, file IO or provider contact.
use crate::{Id, Message, Role, Snapshot};
use serde::Serialize;
use std::collections::BTreeMap;

pub const MAX_ARTIFACTS: usize = 100;
const MAX_SCAN_BYTES: usize = 16 * 1024 * 1024;
const MAX_SCAN_MESSAGES: usize = 20_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Final,
    Report,
    Code,
    Image,
    File,
}
impl Kind {
    pub const ALL: [Self; 5] = [
        Self::Final,
        Self::Report,
        Self::Code,
        Self::Image,
        Self::File,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Final => "Final",
            Self::Report => "Reports",
            Self::Code => "Code",
            Self::Image => "Images",
            Self::File => "Files",
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    Direct(Id),
    Group(Id),
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    pub source: Source,
    pub message: Id,
    pub kind: Kind,
    route_sha: [u8; 32],
    message_sha: [u8; 32],
}
#[derive(Debug, Clone)]
pub struct Artifact {
    pub key: Key,
    pub title: String,
    pub preview: String,
    pub source_name: String,
    pub author: String,
    pub created_at_ms: u64,
}
#[derive(Debug, Default)]
pub struct Gallery {
    pub items: Vec<Artifact>,
    pub partial: bool,
}

fn sha<T: Serialize>(value: &T) -> Option<[u8; 32]> {
    let bytes = serde_json::to_vec(value).ok()?;
    ring::digest::digest(&ring::digest::SHA256, &bytes)
        .as_ref()
        .try_into()
        .ok()
}
fn route<'a>(data: &'a Snapshot, source: Source) -> Option<(&'a str, &'a [Message], [u8; 32])> {
    match source {
        Source::Direct(id) => {
            data.require_direct_owner(id).ok()?;
            let a = data.account(id).ok()?;
            Some((&a.name, data.messages(id), sha(a)?))
        }
        Source::Group(id) => {
            let r = data.rooms.iter().find(|r| r.id == id)?;
            if r.members
                .iter()
                .any(|member| data.require_group_owner(id, *member).is_err())
            {
                return None;
            }
            Some((
                &r.name,
                &r.messages,
                sha(&(&r.id, &r.name, &r.members, &r.member_epochs))?,
            ))
        }
    }
}
/// Exact current owner, active session/route, member epochs and message bytes.
/// A stale artifact cannot silently resolve a same UUID in another scope.
pub fn resolve<'a>(data: &'a Snapshot, key: &Key) -> Option<&'a Message> {
    let (_, messages, route_sha) = route(data, key.source)?;
    if route_sha != key.route_sha {
        return None;
    }
    let m = messages.iter().find(|m| m.id == key.message)?;
    (sha(m)? == key.message_sha).then_some(m)
}

fn snippet(text: &str, max: usize) -> String {
    let mut result = String::new();
    let mut space = false;
    for c in text.chars().take(max.saturating_mul(4)) {
        if c.is_whitespace() || c.is_control() {
            space = !result.is_empty();
            continue;
        }
        if matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        {
            continue;
        }
        if space {
            result.push(' ');
            space = false;
        }
        result.push(c);
        if result.chars().count() >= max {
            break;
        }
    }
    result
}
fn heading(text: &str, fallback: &str) -> String {
    let first = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or(fallback);
    let first = first
        .trim_start_matches("[FINAL]")
        .trim_start_matches('#')
        .trim();
    let title = snippet(first, 80);
    if title.is_empty() {
        fallback.into()
    } else {
        title
    }
}

/// Source scanner accepts triple backticks or tildes at line start, not
/// inline examples or shorter mismatched closing fences. No code evaluation.
/// One message card per kind (not per block), showing bounded first preview.
fn text_parts(text: &str) -> (String, Option<String>) {
    let mut prose = String::new();
    let mut first_code = None;
    let mut open: Option<(u8, usize)> = None;
    for line in text.lines() {
        let trimmed = line.trim_start_matches([' ', '\t']);
        let bytes = trimmed.as_bytes();
        let marker = bytes.first().copied().filter(|b| matches!(b, b'`' | b'~'));
        let count = marker.map_or(0, |marker| {
            bytes.iter().take_while(|b| **b == marker).count()
        });
        if let Some((expected, min)) = open {
            if marker == Some(expected) && count >= min && trimmed[count..].trim().is_empty() {
                open = None;
                continue;
            }
            if first_code.is_none() && !line.trim().is_empty() {
                first_code = Some(snippet(line, 180));
            }
        } else if count >= 3 && (marker != Some(b'`') || !trimmed[count..].contains('`')) {
            open = marker.map(|marker| (marker, count));
        } else {
            prose.push_str(line);
            prose.push('\n');
        }
    }
    (prose, first_code)
}
fn substantial(prose: &str) -> bool {
    use std::sync::OnceLock;
    static STRUCTURE: OnceLock<regex::Regex> = OnceLock::new();
    prose.trim().encode_utf16().count()>=200&&STRUCTURE.get_or_init(||regex::Regex::new(r"(?m)^(?:#{1,6}[ \t]+\S|[ \t]*\|.+\|[ \t]*$|[ \t]*\|?.+\|[ \t]*:?-{3,}|[ \t]*(?:[-*+]|\d+\.)[ \t]+\S)").expect("constant report structure")).is_match(prose)
}
fn artifact_parts(m: &Message) -> Vec<(Kind, String, String)> {
    // Upstream gallery lists bot artifacts, not ordinary user input or
    // notices. Local prepared attachment receipts are metadata only; no
    // claim of uploaded/generated file content.
    if m.role != Role::Assistant {
        return vec![];
    }
    let (prose, code) = text_parts(&m.text);
    let mut kinds = Vec::new();
    if m.final_deliverable {
        kinds.push((
            Kind::Final,
            heading(&m.text, "Final deliverable"),
            snippet(&m.text, 180),
        ));
    } else if substantial(&prose) {
        kinds.push((
            Kind::Report,
            heading(&prose, "Report"),
            snippet(&prose, 180),
        ));
    }
    if let Some(code) = code {
        kinds.push((Kind::Code, "Fenced code".into(), code));
    }
    let mut images = Vec::new();
    let mut files = Vec::new();
    // Local image/upload receipts belong to user-authored messages, not
    // generated bot artifacts. Only typed assistant attachments count here.
    for a in m
        .dot_attachments
        .iter()
        .take(crate::dot::MAX_ATTACHMENTS)
        .filter(|a| a.validate().is_ok())
    {
        let image = a
            .mime_type
            .as_deref()
            .is_some_and(|mime| mime.starts_with("image/"));
        let name = snippet(
            a.name.as_deref().unwrap_or(if image {
                "Image attachment"
            } else {
                "File attachment"
            }),
            80,
        );
        if image {
            images.push(name);
        } else {
            files.push(name);
        }
    }
    for (kind, items) in [(Kind::Image, images), (Kind::File, files)] {
        if !items.is_empty() {
            let title = if items.len() == 1 {
                items[0].clone()
            } else {
                format!("{} (+{})", items[0], items.len() - 1)
            };
            kinds.push((
                kind,
                title,
                "Recorded attachment metadata only; content not retrieved".into(),
            ));
        }
    }
    kinds
}
pub fn collect(data: &Snapshot) -> Gallery {
    let mut top: BTreeMap<(u64, Source, Id, Kind), Artifact> = BTreeMap::new();
    let mut partial = false;
    let mut bytes = 0usize;
    let mut messages_count = 0usize;
    // Store order is deterministic; newest within each route first. The
    // scan bound is explicit and marked partial if traversed only partly.
    'routes: for source in data
        .rooms
        .iter()
        .map(|r| Source::Group(r.id))
        .chain(data.accounts.iter().map(|a| Source::Direct(a.id)))
    {
        let Some((source_name, messages, route_sha)) = route(data, source) else {
            continue;
        };
        for m in messages.iter().rev() {
            bytes = bytes.saturating_add(m.text.len().saturating_add(64));
            messages_count += 1;
            if bytes > MAX_SCAN_BYTES || messages_count > MAX_SCAN_MESSAGES {
                partial = true;
                break 'routes;
            }
            let parts = artifact_parts(m);
            if parts.is_empty() {
                continue;
            }
            let Some(message_sha) = sha(m) else {
                continue;
            };
            let author = m
                .member
                .and_then(|id| data.account(id).ok())
                .map_or(source_name, |a| a.name.as_str());
            for (kind, title, preview) in parts {
                let key = Key {
                    source,
                    message: m.id,
                    kind,
                    route_sha,
                    message_sha,
                };
                top.insert(
                    (m.created_at_ms, source, m.id, kind),
                    Artifact {
                        key,
                        title,
                        preview,
                        source_name: snippet(source_name, 80),
                        author: snippet(author, 80),
                        created_at_ms: m.created_at_ms,
                    },
                );
                if top.len() > MAX_ARTIFACTS {
                    top.pop_first();
                    partial = true;
                }
            }
        }
    }
    Gallery {
        items: top.into_values().rev().collect(),
        partial,
    }
}
impl Artifact {
    /// Bounded gallery summaries, not full archived content. All search
    /// tokens must match the title/preview/author/owner text.
    pub fn matches(&self, kind: Option<Kind>, query: &str) -> bool {
        if kind.is_some_and(|kind| kind != self.key.kind) || query.len() > 512 {
            return false;
        }
        let hay = format!(
            "{} {} {} {}",
            self.title, self.preview, self.source_name, self.author
        )
        .to_lowercase();
        query
            .split_whitespace()
            .all(|q| hay.contains(&q.to_lowercase()))
    }
}
