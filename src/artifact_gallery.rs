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
    author_id: Option<Id>,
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
fn route(data: &Snapshot, source: Source) -> Option<(&str, &[Message], [u8; 32])> {
    match source {
        Source::Direct(id) => {
            data.require_direct_owner(id).ok()?;
            let a = data.account(id).ok()?;
            Some((&a.name, data.messages(id), sha(a)?))
        }
        Source::Group(id) => {
            let mut rooms = data.rooms.iter().filter(|r| r.id == id);
            let r = rooms.next()?;
            if rooms.next().is_some() {
                return None;
            }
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
fn remote_deleted(data: &Snapshot, source: Source, m: &Message) -> bool {
    let target = match source {
        Source::Direct(id) => crate::export_html::TranscriptTarget::DirectAccount(id),
        Source::Group(id) => crate::export_html::TranscriptTarget::Group(id),
    };
    crate::export::is_remote_deleted(data, target, m)
}
/// Exact current owner, active session/route, member epochs and message bytes.
/// A stale artifact cannot silently resolve a same UUID in another scope.
pub fn resolve<'a>(data: &'a Snapshot, key: &Key) -> Option<&'a Message> {
    let (_, messages, route_sha) = route(data, key.source)?;
    if route_sha != key.route_sha {
        return None;
    }
    let m = messages.iter().find(|m| m.id == key.message)?;
    (!remote_deleted(data, key.source, m) && sha(m)? == key.message_sha).then_some(m)
}

/// A group transcript owns its own reply actions. Capture its exact route
/// once for all displayed rows, without scanning the bounded artifact gallery.
#[derive(Clone, PartialEq, Eq)]
pub struct GroupReplyScope {
    group: Id,
    route_sha: [u8; 32],
}
#[derive(Clone, PartialEq, Eq)]
pub struct GroupReplyPin {
    scope: GroupReplyScope,
    message: Id,
    message_sha: [u8; 32],
}
impl GroupReplyScope {
    pub fn capture(data: &Snapshot, group: Id) -> Option<Self> {
        let (_, _, route_sha) = route(data, Source::Group(group))?;
        Some(Self { group, route_sha })
    }
    /// Render-time pin; always resolve against canonical data before an action.
    pub fn pin(&self, message: &Message) -> Option<GroupReplyPin> {
        if !accepted_group_reply(message) {
            return None;
        }
        Some(GroupReplyPin {
            scope: self.clone(),
            message: message.id,
            message_sha: sha(message)?,
        })
    }
}
/// Render-pass-only index for public group attachment actions. Borrowed
/// canonical sources never escape this index: only an exact source revision
/// digest is returned alongside the public row and pin. The interaction must
/// independently resolve the pinned source from the then-current Snapshot.
pub struct GroupAttachmentPaintIndex<'a> {
    data: &'a Snapshot,
    room: &'a crate::Room,
    scope: GroupReplyScope,
    public: BTreeMap<Id, Option<&'a Message>>,
    canonical: BTreeMap<Id, BTreeMap<Id, Option<&'a Message>>>,
}

fn unique_message_index(messages: &[Message]) -> BTreeMap<Id, Option<&Message>> {
    let mut index = BTreeMap::new();
    for row in messages {
        index
            .entry(row.id)
            .and_modify(|existing| *existing = None)
            .or_insert(Some(row));
    }
    index
}

// Same SHA-256 over serde_json's canonical Message serialization as the
// current exact history-save revalidation, without a temporary text buffer.
fn source_revision(message: &Message) -> Option<[u8; 32]> {
    struct DigestWriter(ring::digest::Context);
    impl std::io::Write for DigestWriter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.update(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut writer = DigestWriter(ring::digest::Context::new(&ring::digest::SHA256));
    serde_json::to_writer(&mut writer, message).ok()?;
    writer.0.finish().as_ref().try_into().ok()
}

impl<'a> GroupAttachmentPaintIndex<'a> {
    pub fn capture(data: &'a Snapshot, group: Id) -> Option<Self> {
        let room = data.rooms.iter().find(|r| r.id == group)?;
        let members: std::collections::BTreeSet<_> = room
            .messages
            .iter()
            .filter(|row| !row.dot_attachments.is_empty())
            .filter_map(|row| {
                let stamp = room.projection_provenance.get(&row.id)?;
                (room.member_epochs.get(&stamp.member) == Some(&stamp.epoch))
                    .then_some(stamp.member)
            })
            .collect();
        if members.is_empty() {
            return None;
        }
        let scope = GroupReplyScope::capture(data, group)?;
        let public = unique_message_index(&room.messages);
        let canonical = members
            .into_iter()
            .map(|member| (member, unique_message_index(data.messages(member))))
            .collect();
        Some(Self {
            data,
            room,
            scope,
            public,
            canonical,
        })
    }

    /// Same paint-time evidence as the full lookup, with duplicate local
    /// IDs fail-closed. No private row or content is returned.
    pub fn resolve(
        &self,
        group: Id,
        public_row: Id,
    ) -> Option<(GroupReplyPin, &'a Message, [u8; 32])> {
        if self.room.id != group {
            return None;
        }
        let row = self.public.get(&public_row)?.as_ref().copied()?;
        if remote_deleted(self.data, Source::Group(group), row) {
            return None;
        }
        let pin = self.scope.pin(row)?;
        let stamp = self.room.projection_provenance.get(&public_row)?;
        let account = self
            .data
            .active_account(stamp.member, crate::active_route::RouteUse::Group(group))
            .ok()?
            .account();
        if !stamp.matches(account, self.room.member_epoch(stamp.member).ok()?) {
            return None;
        }
        let source = self
            .canonical
            .get(&stamp.member)?
            .get(&stamp.source_id)?
            .as_ref()
            .copied()?;
        if !stamp.matches_source(source)
            || source.text != row.text
            || source.created_at_ms != row.created_at_ms
            || source.dot_attachments != row.dot_attachments
        {
            return None;
        }
        Some((pin, row, source_revision(source)?))
    }
}

/// Owned identity coordinates for a future lazy group layout. Contains no
/// private messages, text, attachment values or credentials. The caller must
/// issue a new frame UUID whenever its immutable paint snapshot is rebuilt;
/// this is a display-only hint, not authority to perform an attachment action.
pub struct GroupAttachmentFrameIndex {
    frame: Id,
    scope: GroupReplyScope,
    public: RowCoordinates,
    canonical: BTreeMap<Id, RowCoordinates>,
}

struct RowCoordinates {
    count: usize,
    rows: BTreeMap<Id, Option<usize>>,
}
impl RowCoordinates {
    fn capture(messages: &[Message]) -> Self {
        let mut rows = BTreeMap::new();
        for (position, row) in messages.iter().enumerate() {
            rows.entry(row.id)
                .and_modify(|existing| *existing = None)
                .or_insert(Some(position));
        }
        Self {
            count: messages.len(),
            rows,
        }
    }
    fn resolve<'a>(&self, messages: &'a [Message], id: Id) -> Option<&'a Message> {
        if messages.len() != self.count {
            return None;
        }
        let position = self.rows.get(&id)?.as_ref()?;
        messages.get(*position).filter(|row| row.id == id)
    }
}

impl GroupAttachmentFrameIndex {
    pub fn capture(data: &Snapshot, group: Id, frame: Id) -> Option<Self> {
        if frame.is_nil() {
            return None;
        }
        let room = data.rooms.iter().find(|r| r.id == group)?;
        let members: std::collections::BTreeSet<_> = room
            .messages
            .iter()
            .filter(|row| !row.dot_attachments.is_empty())
            .filter_map(|row| {
                let stamp = room.projection_provenance.get(&row.id)?;
                (room.member_epochs.get(&stamp.member) == Some(&stamp.epoch))
                    .then_some(stamp.member)
            })
            .collect();
        if members.is_empty() {
            return None;
        }
        let scope = GroupReplyScope::capture(data, group)?;
        let public = RowCoordinates::capture(&room.messages);
        let canonical = members
            .into_iter()
            .map(|member| (member, RowCoordinates::capture(data.messages(member))))
            .collect();
        Some(Self {
            frame,
            scope,
            public,
            canonical,
        })
    }

    /// Resolve only during the same exact owner paint frame. The supplied
    /// Snapshot is borrowed afresh, with coordinates, route, epoch, stamp,
    /// source content and deletion checks. Duplicate local IDs in the captured
    /// frame are ambiguous. A changed snapshot MUST get a new frame token;
    /// coordinates alone do not prove the complete transcript unchanged.
    /// Existing click/chooser/worker paths must independently revalidate.
    pub fn resolve<'a>(
        &self,
        data: &'a Snapshot,
        current_frame: Id,
        group: Id,
        public_row: Id,
    ) -> Option<(GroupReplyPin, &'a Message, [u8; 32])> {
        let (row, source) = self.matching_rows(data, current_frame, group, public_row)?;
        if remote_deleted(data, Source::Group(group), row) {
            return None;
        }
        Some((self.scope.pin(row)?, row, source_revision(source)?))
    }

    /// Layout-height hints only, not action or deletion witnesses. The frame
    /// separately computes exact historical tombstone identities. Validate
    /// the whole group scope once over this immutable borrow rather than
    /// reconstruct its ownership maps for every offscreen attachment.
    pub fn matching_source_shapes(
        &self,
        data: &Snapshot,
        frame: Id,
        group: Id,
    ) -> std::collections::BTreeSet<Id> {
        let Some(room) = self.matching_room(data, frame, group) else {
            return Default::default();
        };
        room.messages
            .iter()
            .filter(|row| !row.dot_attachments.is_empty())
            .filter_map(|row| {
                self.matching_rows_in_room(data, room, row.id)
                    .map(|_| row.id)
            })
            .collect()
    }

    fn matching_room<'a>(
        &self,
        data: &'a Snapshot,
        current_frame: Id,
        group: Id,
    ) -> Option<&'a crate::Room> {
        if self.frame != current_frame || self.scope != GroupReplyScope::capture(data, group)? {
            return None;
        }
        data.rooms.iter().find(|r| r.id == group)
    }

    fn matching_rows<'a>(
        &self,
        data: &'a Snapshot,
        current_frame: Id,
        group: Id,
        public_row: Id,
    ) -> Option<(&'a Message, &'a Message)> {
        let room = self.matching_room(data, current_frame, group)?;
        self.matching_rows_in_room(data, room, public_row)
    }

    // Private: caller must hold the same immutable Snapshot borrow and have
    // already verified the frame and group scope with matching_room.
    fn matching_rows_in_room<'a>(
        &self,
        data: &'a Snapshot,
        room: &'a crate::Room,
        public_row: Id,
    ) -> Option<(&'a Message, &'a Message)> {
        let group = room.id;
        let row = self.public.resolve(&room.messages, public_row)?;
        if !accepted_group_reply(row) {
            return None;
        }
        let stamp = room.projection_provenance.get(&public_row)?;
        let account = data
            .active_account(stamp.member, crate::active_route::RouteUse::Group(group))
            .ok()?
            .account();
        if !stamp.matches(account, room.member_epoch(stamp.member).ok()?) {
            return None;
        }
        let source = self
            .canonical
            .get(&stamp.member)?
            .resolve(data.messages(stamp.member), stamp.source_id)?;
        if !stamp.matches_source(source)
            || source.text != row.text
            || source.created_at_ms != row.created_at_ms
            || source.dot_attachments != row.dot_attachments
        {
            return None;
        }
        Some((row, source))
    }
}

fn accepted_group_reply(message: &Message) -> bool {
    message.role == Role::Assistant && message.delivery == crate::Delivery::Accepted
}
/// Only a classified final strips the protocol prefix. An observed Dot reply
/// beginning with [FINAL] is not a correlated final.
pub fn group_reply_text(message: &Message) -> &str {
    if accepted_group_reply(message) && message.final_deliverable {
        final_content(&message.text)
    } else {
        &message.text
    }
}
impl GroupReplyPin {
    pub fn group(&self) -> Id {
        self.scope.group
    }
    pub fn message(&self) -> Id {
        self.message
    }
    pub fn resolve<'a>(&self, data: &'a Snapshot) -> Option<&'a Message> {
        let (_, messages, route_sha) = route(data, Source::Group(self.scope.group))?;
        if route_sha != self.scope.route_sha {
            return None;
        }
        let mut rows = messages.iter().filter(|m| m.id == self.message);
        let m = rows.next()?;
        if rows.next().is_some()
            || !accepted_group_reply(m)
            || remote_deleted(data, Source::Group(self.scope.group), m)
            || sha(m)? != self.message_sha
        {
            return None;
        }
        Some(m)
    }
    /// Cheap display-only hint. The actual click must resolve and verify
    /// the complete row/canonical source; do not rescan all source history
    /// for each rendered transcript row.
    pub fn has_current_dot_projection(&self, data: &Snapshot) -> bool {
        let Some(group) = data.rooms.iter().find(|r| r.id == self.group()) else {
            return false;
        };
        let Some(stamp) = group.projection_provenance.get(&self.message) else {
            return false;
        };
        group.member_epoch(stamp.member).is_ok_and(|epoch| {
            data.account(stamp.member)
                .is_ok_and(|account| stamp.matches(account, epoch))
        })
    }
    /// Resolve the exact current Dot author of a non-final contribution.
    /// Unlike local copy/exports, draft addressing cannot assign an older
    /// or legacy-unproven projection to a later membership.
    pub fn current_dot_author(&self, data: &Snapshot) -> Option<Id> {
        self.current_dot_source(data).map(|(member, _, _)| member)
    }
    fn current_dot_source<'a>(&self, data: &'a Snapshot) -> Option<(Id, &'a Message, &'a Message)> {
        let row = self.resolve(data)?;
        if row.final_deliverable {
            return None;
        }
        let member = row.member?;
        let group = data.rooms.iter().find(|r| r.id == self.group())?;
        let account = data
            .active_account(member, crate::active_route::RouteUse::Group(self.group()))
            .ok()?
            .account();
        let epoch = group.member_epoch(member).ok()?;
        let stamp = group.projection_provenance.get(&row.id)?;
        if !stamp.matches(account, epoch)
            || row.remote_id.as_deref() != Some(stamp.remote_id.as_str())
            || data
                .dot_message_deleted_at(member, &stamp.remote_id)
                .is_some()
        {
            return None;
        }
        let mut canonical = data
            .messages(member)
            .iter()
            .filter(|m| m.remote_id.as_deref() == Some(stamp.remote_id.as_str()));
        let source = canonical.next()?;
        if canonical.next().is_some()
            || !stamp.matches_source(source)
            || source.text != row.text
            || source.created_at_ms != row.created_at_ms
            || source.dot_attachments != row.dot_attachments
        {
            return None;
        }
        Some((member, row, source))
    }
    /// Exact public row and a digest of its current matching canonical source.
    /// Never return the member's retained personal row or its metadata.
    #[cfg(feature = "markdown-source")]
    pub(crate) fn current_dot_public_source_revision<'a>(
        &self,
        data: &'a Snapshot,
    ) -> Option<(Id, &'a Message, [u8; 32])> {
        let (member, public, source) = self.current_dot_source(data)?;
        // The existing remote-identity check also needs a unique local source
        // UUID for this exact copy scope, including malformed staged data.
        if data
            .messages(member)
            .iter()
            .filter(|m| m.id == source.id)
            .count()
            != 1
        {
            return None;
        }
        Some((member, public, source_revision(source)?))
    }
    pub fn final_key(&self, data: &Snapshot) -> Option<Key> {
        let m = self.resolve(data)?;
        if !m.final_deliverable {
            return None;
        }
        Some(Key {
            source: Source::Group(self.scope.group),
            message: self.message,
            kind: Kind::Final,
            route_sha: self.scope.route_sha,
            message_sha: self.message_sha,
        })
    }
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
    // Display-only local author identities. Duplicate account UUIDs are
    // ambiguous even if the old display lookup finds a first account.
    let mut unique_authors = BTreeMap::new();
    for account in &data.accounts {
        unique_authors
            .entry(account.id)
            .and_modify(|unique| *unique = false)
            .or_insert(!account.id.is_nil());
    }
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
        let provenance = match source {
            Source::Group(id) => data
                .rooms
                .iter()
                .find(|r| r.id == id)
                .map(|r| &r.projection_provenance),
            Source::Direct(_) => None,
        };
        for m in messages.iter().rev() {
            bytes = bytes.saturating_add(m.text.len().saturating_add(64));
            messages_count += 1;
            if bytes > MAX_SCAN_BYTES || messages_count > MAX_SCAN_MESSAGES {
                partial = true;
                break 'routes;
            }
            if remote_deleted(data, source, m) {
                continue;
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
            // Match the recorded identity behind the existing displayed
            // author. A direct transcript's owner is the fallback only
            // when no explicit member was recorded. A group title is not
            // an author, and a malformed stamp cannot guess one.
            let author_id = m
                .member
                .or(match source {
                    Source::Direct(id) => Some(id),
                    Source::Group(_) => None,
                })
                .filter(|id| {
                    unique_authors.get(id) == Some(&true)
                        && provenance
                            .and_then(|rows| rows.get(&m.id))
                            .is_none_or(|stamp| Some(stamp.member) == m.member)
                });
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
                        author_id,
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
impl Gallery {
    /// Author choices from the already bounded, unfiltered visible gallery.
    /// Distinct local IDs never collapse even when display names match.
    pub fn authors(&self) -> Vec<(Id, String)> {
        let mut by_id = BTreeMap::new();
        for item in &self.items {
            if let Some(id) = item.author_id {
                by_id.entry(id).or_insert_with(|| item.author.clone());
            }
        }
        let mut names: BTreeMap<String, usize> = BTreeMap::new();
        for name in by_id.values() {
            *names.entry(name.to_lowercase()).or_default() += 1;
        }
        let mut authors: Vec<_> = by_id.into_iter().collect();
        authors.sort_by(|(left_id, left), (right_id, right)| {
            left.to_lowercase()
                .cmp(&right.to_lowercase())
                .then_with(|| left.cmp(right))
                .then_with(|| left_id.cmp(right_id))
        });
        for (id, name) in &mut authors {
            if name.is_empty() {
                *name = format!("Author · local ID {id}");
            } else if names.get(&name.to_lowercase()).copied().unwrap_or(0) > 1 {
                *name = format!("{name} · local ID {id}");
            }
        }
        authors
    }
}
impl Artifact {
    /// Exact local author identity for display filtering only.
    pub fn author_id(&self) -> Option<Id> {
        self.author_id
    }
    pub fn matches_author(&self, selected: Option<Id>) -> bool {
        selected.is_none_or(|id| self.author_id == Some(id))
    }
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

// Exact group final-only Markdown export, adapted from MIT BotArk
// rooms/roomExport.ts finalId and rooms/model.ts roomMarkdown. Unlike the
// upstream fallback on an absent final, this route fails closed.
use crate::{Error, Result, export::PinnedOutput};
use std::path::{Path, PathBuf};

const MAX_FINAL_MARKDOWN_BYTES: usize = crate::model::MAX_TEXT + 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FinalExportSummary {
    pub group: Id,
    pub message: Id,
    pub destination: PathBuf,
    pub bytes: usize,
    /// Binds the current group name, member list and exact membership epochs.
    pub group_scope_sha256: String,
    /// Binds the full immutable reviewed record, including its author.
    pub message_sha256: String,
    pub markdown_sha256: String,
    pub approval_sha256: String,
}
/// Non-clone review: exact local final text and exclusive, pinned new file.
/// It is never interpreted as HTML/Markdown, executed, or sent to a provider.
pub struct FinalExportReview {
    summary: FinalExportSummary,
    key: Key,
    markdown: String,
    output: PinnedOutput,
}

fn hex_digest(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
fn final_content(text: &str) -> &str {
    // Source stripFinalPrefix: /^\s*\[FINAL\]\s*/i
    let trimmed = text.trim_start();
    if trimmed
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("[FINAL]"))
    {
        trimmed[7..].trim_start()
    } else {
        text
    }
}
fn eligible_final(data: &Snapshot, key: &Key) -> Option<Id> {
    let Source::Group(group) = key.source else {
        return None;
    };
    if key.kind != Kind::Final {
        return None;
    }
    let message = resolve(data, key)?;
    (message.role == Role::Assistant
        && message.final_deliverable
        && message.delivery == crate::Delivery::Accepted)
        .then_some(group)
}
pub fn can_export_group_final(data: &Snapshot, key: &Key) -> bool {
    eligible_final(data, key).is_some()
}
fn render_final(data: &Snapshot, key: &Key) -> Result<String> {
    let group = eligible_final(data, key).ok_or(Error::Conflict)?;
    let room = data
        .rooms
        .iter()
        .find(|r| r.id == group)
        .ok_or(Error::NotFound)?;
    let final_message = resolve(data, key).ok_or(Error::Conflict)?;
    // Only the selected final body. No participants, metadata, files, other
    // room messages or account histories are traversed into output. Title
    // is strictly one line, just as the existing Markdown export helper.
    let title = room.name.replace(['\r', '\n'], " ");
    let markdown = format!("# {title}\n\n{}\n", final_content(&final_message.text));
    if markdown.len() > MAX_FINAL_MARKDOWN_BYTES {
        return Err(Error::Limit);
    }
    Ok(markdown)
}
impl FinalExportReview {
    pub fn prepare(data: &Snapshot, key: &Key, destination: &Path) -> Result<Self> {
        let group = eligible_final(data, key).ok_or(Error::Conflict)?;
        let markdown = render_final(data, key)?;
        let output = PinnedOutput::markdown(destination)?;
        let markdown_sha256 =
            hex_digest(ring::digest::digest(&ring::digest::SHA256, markdown.as_bytes()).as_ref());
        let group_scope_sha256 = hex_digest(&key.route_sha);
        let message_sha256 = hex_digest(&key.message_sha);
        let path = destination
            .to_str()
            .ok_or(Error::Invalid("UTF-8 export path"))?;
        let mut digest = ring::digest::Context::new(&ring::digest::SHA256);
        for part in [
            b"conclave.group-final-markdown.v1".as_slice(),
            group.as_bytes(),
            key.message.as_bytes(),
            key.route_sha.as_slice(),
            key.message_sha.as_slice(),
            path.as_bytes(),
            markdown.as_bytes(),
        ] {
            digest.update(&(part.len() as u64).to_be_bytes());
            digest.update(part);
        }
        let approval_sha256 = hex_digest(digest.finish().as_ref());
        Ok(Self {
            summary: FinalExportSummary {
                group,
                message: key.message,
                destination: destination.to_owned(),
                bytes: markdown.len(),
                group_scope_sha256,
                message_sha256,
                markdown_sha256,
                approval_sha256,
            },
            key: key.clone(),
            markdown,
            output,
        })
    }
    pub fn summary(&self) -> &FinalExportSummary {
        &self.summary
    }
    pub fn markdown(&self) -> &str {
        &self.markdown
    }
    /// Requires the still-selected exact gallery key and reviewed SHA, then
    /// recomputes the exact content from the current owner-visible source.
    /// A stale final/source or replaced destination cannot export anything.
    pub fn confirm(self, data: &Snapshot, selected: &Key, approved_sha256: &str) -> Result<()> {
        if selected != &self.key || approved_sha256 != self.summary.approval_sha256 {
            return Err(Error::Conflict);
        }
        if render_final(data, &self.key)? != self.markdown {
            return Err(Error::Conflict);
        }
        self.output
            .write(self.markdown.as_bytes(), MAX_FINAL_MARKDOWN_BYTES)
    }
}

#[cfg(test)]
mod followup_tests {
    use super::*;
    use crate::{Account, Delivery, Provider, RoomMode};

    fn fixture() -> (Snapshot, Id, Id, Id) {
        let mut state = Snapshot::default();
        let mut account =
            Account::new("Same name", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        account.remote_profile = Some("followup-author".into());
        account.remote_room = Some("followup-room".into());
        let author = account.id;
        state.add_account(account.clone()).unwrap();
        let mut other =
            Account::new("Same name", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        other.remote_profile = Some("other-author".into());
        other.remote_room = Some("other-room".into());
        let other_id = other.id;
        state.add_account(other).unwrap();
        let group = state
            .create_owned_room(
                "Follow up fixture",
                vec![author, other_id],
                RoomMode::Manual,
            )
            .unwrap();
        let mut source = Message::new(
            Role::Assistant,
            "[FINAL] observed, not a final".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        source.remote_id = Some("observed-reply".into());
        source.final_deliverable = false;
        state.append(author, source.clone()).unwrap();
        let epoch = state.rooms[0].member_epoch(author).unwrap();
        let stamp =
            crate::room_projected_provenance::ProjectionProvenance::new(&account, epoch, &source)
                .unwrap();
        let mut row = source;
        row.id = Id::new_v4();
        row.member = Some(author);
        let id = row.id;
        state.rooms[0].projection_provenance.insert(id, stamp);
        state.rooms[0].messages.push(row);
        state.validate().unwrap();
        (state, group, author, id)
    }
    fn pin(state: &Snapshot, group: Id, row: Id) -> GroupReplyPin {
        GroupReplyScope::capture(state, group)
            .unwrap()
            .pin(
                state.rooms[0]
                    .messages
                    .iter()
                    .find(|m| m.id == row)
                    .unwrap(),
            )
            .unwrap()
    }
    fn attachment_fixture() -> (Snapshot, Id, Id, Id) {
        let (mut state, group, author, row) = fixture();
        let attachment = crate::dot::RemoteAttachment {
            attachment_id: Some("fixture-part".into()),
            file_id: Some("fixture-file".into()),
            name: Some("fixture.txt".into()),
            mime_type: Some("text/plain".into()),
        };
        state.rooms[0].messages[0]
            .dot_attachments
            .push(attachment.clone());
        state.conversations.get_mut(&author).unwrap().messages[0]
            .dot_attachments
            .push(attachment);
        (state, group, author, row)
    }

    #[test]
    fn group_attachment_coordinates_never_use_a_moved_row_or_ambiguous_id() {
        let (mut state, _, author, _) = attachment_fixture();
        let mut second = state.messages(author)[0].clone();
        second.id = Id::new_v4();
        second.remote_id = Some("coordinate-second".into());
        let messages = &mut state.conversations.get_mut(&author).unwrap().messages;
        messages.push(second);
        let first = messages[0].id;
        let second = messages[1].id;
        let coordinates = RowCoordinates::capture(messages);
        assert_eq!(coordinates.resolve(messages, first).unwrap().id, first);
        assert_eq!(coordinates.resolve(messages, second).unwrap().id, second);
        messages.swap(0, 1);
        assert!(coordinates.resolve(messages, first).is_none());
        assert!(coordinates.resolve(messages, second).is_none());
        messages[1].id = second;
        let ambiguous = RowCoordinates::capture(messages);
        assert!(ambiguous.resolve(messages, second).is_none());
    }

    #[test]
    fn group_attachment_frame_coordinates_exact_same_frame_and_stale_source() {
        let (state, group, author, row) = attachment_fixture();
        let frame = Id::new_v4();
        let index = GroupAttachmentFrameIndex::capture(&state, group, frame).unwrap();
        let borrowed = GroupAttachmentPaintIndex::capture(&state, group).unwrap();
        let (pin, public, revision) = index.resolve(&state, frame, group, row).unwrap();
        let (old_pin, old_public, old_revision) = borrowed.resolve(group, row).unwrap();
        assert!(pin == old_pin && std::ptr::eq(public, old_public));
        assert_eq!(revision, old_revision);
        assert_eq!(index.public.count, 1);
        assert_eq!(index.canonical[&author].count, 1);
        assert!(index.resolve(&state, Id::new_v4(), group, row).is_none());
        assert!(index.resolve(&state, frame, Id::new_v4(), row).is_none());
        let private_id = state.messages(author)[0].id;
        assert!(index.resolve(&state, frame, group, private_id).is_none());
        assert_eq!(
            index.matching_source_shapes(&state, frame, group),
            [row].into_iter().collect()
        );
        assert!(
            index
                .matching_source_shapes(&state, Id::new_v4(), group)
                .is_empty()
        );
        assert!(
            index
                .matching_source_shapes(&state, frame, Id::new_v4())
                .is_empty()
        );
        assert!(GroupAttachmentFrameIndex::capture(&state, group, Id::nil()).is_none());

        let mut changed = state.clone();
        changed.conversations.get_mut(&author).unwrap().messages[0].text =
            "Changed only canonical source".into();
        assert!(index.resolve(&changed, frame, group, row).is_none());
        assert!(
            index
                .matching_source_shapes(&changed, frame, group)
                .is_empty()
        );
        let mut changed = state.clone();
        let duplicate = changed.rooms[0].messages[0].clone();
        changed.rooms[0].messages.push(duplicate);
        assert!(index.resolve(&changed, frame, group, row).is_none());
        assert!(
            index
                .matching_source_shapes(&changed, frame, group)
                .is_empty()
        );
        let fresh = Id::new_v4();
        assert!(
            GroupAttachmentFrameIndex::capture(&changed, group, fresh)
                .unwrap()
                .resolve(&changed, fresh, group, row)
                .is_none()
        );
        assert!(
            GroupAttachmentFrameIndex::capture(&changed, group, fresh)
                .unwrap()
                .matching_source_shapes(&changed, fresh, group)
                .is_empty()
        );
        let mut changed = state.clone();
        let duplicate = changed.messages(author)[0].clone();
        changed
            .conversations
            .get_mut(&author)
            .unwrap()
            .messages
            .push(duplicate);
        assert!(index.resolve(&changed, frame, group, row).is_none());
        assert!(
            index
                .matching_source_shapes(&changed, frame, group)
                .is_empty()
        );
        assert!(
            GroupAttachmentFrameIndex::capture(&changed, group, fresh)
                .unwrap()
                .resolve(&changed, fresh, group, row)
                .is_none()
        );
        assert!(
            GroupAttachmentFrameIndex::capture(&changed, group, fresh)
                .unwrap()
                .matching_source_shapes(&changed, fresh, group)
                .is_empty()
        );

        let mut changed = state.clone();
        let account = changed.account(author).unwrap().clone();
        let marker = crate::dot_tombstone::RemoteTombstone::from_wire(&account,
            &serde_json::json!({"id":"observed-reply","room_id":"followup-room","deleted_at":"2026-01-01T00:00:00Z"}))
            .unwrap().unwrap();
        changed.dot_tombstones.insert(&account, marker).unwrap();
        assert!(index.resolve(&changed, frame, group, row).is_none());
        // Layout shape matching deliberately does not assert deletion state;
        // the frame separately excludes exact historical tombstones.
        assert_eq!(
            index.matching_source_shapes(&changed, frame, group),
            [row].into_iter().collect()
        );
        assert!(changed.dot_group_deleted_rows(group).contains(&row));
        let mut changed = state.clone();
        changed.rooms[0].member_epochs.get_mut(&author).unwrap().id = Id::new_v4();
        assert!(index.resolve(&changed, frame, group, row).is_none());
        assert!(
            index
                .matching_source_shapes(&changed, frame, group)
                .is_empty()
        );
        let mut changed = state.clone();
        changed
            .accounts
            .iter_mut()
            .find(|a| a.id == author)
            .unwrap()
            .remote_room = Some("different-room".into());
        assert!(index.resolve(&changed, frame, group, row).is_none());
        assert!(
            index
                .matching_source_shapes(&changed, frame, group)
                .is_empty()
        );
    }

    #[test]
    fn group_attachment_index_10k_exact_rows_and_lookup_counts() {
        let (mut state, group, author, _) = attachment_fixture();
        let account = state.account(author).unwrap().clone();
        let epoch = state.rooms[0].member_epoch(author).unwrap();
        let sample = state.messages(author)[0].clone();
        for i in 1..10_000 {
            let mut source = sample.clone();
            source.id = Id::new_v4();
            source.remote_id = Some(format!("fixture-message-{i}"));
            let stamp = crate::room_projected_provenance::ProjectionProvenance::new(
                &account, epoch, &source,
            )
            .unwrap();
            let mut row = source.clone();
            row.id = Id::new_v4();
            row.member = Some(author);
            state
                .conversations
                .get_mut(&author)
                .unwrap()
                .messages
                .push(source);
            state.rooms[0].projection_provenance.insert(row.id, stamp);
            state.rooms[0].messages.push(row);
        }
        state.validate().unwrap();
        let index = GroupAttachmentPaintIndex::capture(&state, group).unwrap();
        let frame = Id::new_v4();
        let frame_index = GroupAttachmentFrameIndex::capture(&state, group, frame).unwrap();
        assert_eq!(frame_index.public.rows.len(), 10_000);
        assert_eq!(frame_index.canonical[&author].rows.len(), 10_000);
        assert_eq!(
            frame_index.matching_source_shapes(&state, frame, group),
            state.rooms[0].messages.iter().map(|row| row.id).collect()
        );
        assert_eq!(index.public.len(), 10_000);
        assert_eq!(index.canonical.len(), 1);
        assert_eq!(index.canonical[&author].len(), 10_000);
        let n = 10_000usize;
        let mut legacy_uuid_checks = 0usize;
        let mut indexed_uuid_lookups = 0usize;
        for (i, (row, source)) in state.rooms[0]
            .messages
            .iter()
            .zip(state.messages(author))
            .enumerate()
        {
            let (pin, public, revision) = index.resolve(group, row.id).unwrap();
            assert!(std::ptr::eq(row, public));
            assert_eq!(revision, sha(source).unwrap());
            // The old .find() stops at row i, resolve checks for a
            // duplicate through the entire public list, and canonical
            // .find() again stops at i. Count work, not wall-clock time.
            legacy_uuid_checks += (i + 1) + n + (i + 1);
            indexed_uuid_lookups += 2;
            if i == 0 || i == n / 2 || i == n - 1 {
                let (frame_pin, frame_row, frame_revision) =
                    frame_index.resolve(&state, frame, group, row.id).unwrap();
                assert!(frame_pin == pin && std::ptr::eq(frame_row, public));
                assert_eq!(frame_revision, revision);
                assert_eq!(frame_index.public.rows[&row.id], Some(i));
                assert_eq!(frame_index.canonical[&author].rows[&source.id], Some(i));
                assert!(
                    pin == GroupReplyScope::capture(&state, group)
                        .unwrap()
                        .pin(row)
                        .unwrap()
                );
                assert!(std::ptr::eq(pin.resolve(&state).unwrap(), row));
            }
        }
        assert_eq!(legacy_uuid_checks, 200_010_000);
        assert_eq!(indexed_uuid_lookups, 20_000);
        // One build of each identity index, 20k entries in total.
        assert_eq!(index.public.len() + index.canonical[&author].len(), 20_000);
    }

    #[test]
    fn group_attachment_index_rejects_missing_duplicate_changed_deleted_and_old_epoch() {
        let (state, group, author, row) = attachment_fixture();
        let index = GroupAttachmentPaintIndex::capture(&state, group).unwrap();
        assert!(index.resolve(group, row).is_some());
        assert!(index.resolve(Id::new_v4(), row).is_none());
        let mut changed = state.clone();
        let duplicate = changed.rooms[0].messages[0].clone();
        changed.rooms[0].messages.push(duplicate);
        assert!(
            GroupAttachmentPaintIndex::capture(&changed, group)
                .unwrap()
                .resolve(group, row)
                .is_none()
        );
        let mut changed = state.clone();
        let source = changed.messages(author)[0].clone();
        changed
            .conversations
            .get_mut(&author)
            .unwrap()
            .messages
            .push(source);
        assert!(
            GroupAttachmentPaintIndex::capture(&changed, group)
                .unwrap()
                .resolve(group, row)
                .is_none()
        );
        let mut changed = state.clone();
        changed.conversations.get_mut(&author).unwrap().messages[0].text =
            "changed private source".into();
        assert!(
            GroupAttachmentPaintIndex::capture(&changed, group)
                .unwrap()
                .resolve(group, row)
                .is_none()
        );
        let mut changed = state.clone();
        changed
            .conversations
            .get_mut(&author)
            .unwrap()
            .messages
            .clear();
        assert!(
            GroupAttachmentPaintIndex::capture(&changed, group)
                .unwrap()
                .resolve(group, row)
                .is_none()
        );
        let mut changed = state.clone();
        changed.rooms[0].projection_provenance.clear();
        assert!(GroupAttachmentPaintIndex::capture(&changed, group).is_none());
        let mut changed = state.clone();
        let account = changed.account(author).unwrap().clone();
        let marker = crate::dot_tombstone::RemoteTombstone::from_wire(&account,
            &serde_json::json!({"id":"observed-reply","room_id":"followup-room","deleted_at":"2026-01-01T00:00:00Z"}))
            .unwrap().unwrap();
        changed.dot_tombstones.insert(&account, marker).unwrap();
        assert!(
            GroupAttachmentPaintIndex::capture(&changed, group)
                .unwrap()
                .resolve(group, row)
                .is_none()
        );
        let mut changed = state.clone();
        changed
            .accounts
            .iter_mut()
            .find(|a| a.id == author)
            .unwrap()
            .remote_room = Some("changed-room".into());
        assert!(
            GroupAttachmentPaintIndex::capture(&changed, group)
                .unwrap()
                .resolve(group, row)
                .is_none()
        );
        let mut changed = state.clone();
        changed.rooms[0].member_epochs.get_mut(&author).unwrap().id = Id::new_v4();
        assert!(GroupAttachmentPaintIndex::capture(&changed, group).is_none());
    }

    #[test]
    fn exact_followup_author_never_remaps_legacy_rejoined_deleted_or_changed_row() {
        let (state, group, author, row) = fixture();
        let original = pin(&state, group, row);
        assert_eq!(original.current_dot_author(&state), Some(author));
        let mut changed = state.clone();
        changed.rooms[0].projection_provenance.clear();
        assert_eq!(pin(&changed, group, row).current_dot_author(&changed), None);
        assert!(
            original.resolve(&changed).is_some(),
            "local history remains copyable"
        );
        let mut changed = state.clone();
        changed.conversations.get_mut(&author).unwrap().messages[0].text = "source changed".into();
        assert_eq!(original.current_dot_author(&changed), None);
        let mut changed = state.clone();
        changed.remove_owned_member(group, author).unwrap();
        assert_eq!(pin(&changed, group, row).current_dot_author(&changed), None);
        changed.add_owned_member(group, author).unwrap();
        assert_eq!(original.current_dot_author(&changed), None);
        assert_eq!(pin(&changed, group, row).current_dot_author(&changed), None);
        let mut changed = state.clone();
        let account = changed.account(author).unwrap().clone();
        let marker = crate::dot_tombstone::RemoteTombstone::from_wire(&account,
            &serde_json::json!({"id":"observed-reply","room_id":"followup-room","deleted_at":"2026-01-01T00:00:00Z"}))
            .unwrap().unwrap();
        changed.dot_tombstones.insert(&account, marker).unwrap();
        assert_eq!(original.current_dot_author(&changed), None);
        assert_eq!(
            changed.rooms[0].messages[0].id, row,
            "retained history unchanged"
        );
    }
}
