//! Explicit local text-file reference preparation, based on MIT BotArk
//! roomAttachments.ts (bb0d6f53). No provider, composer, history, dispatch,
//! recursive directory reading or provider access. Only exact presentation
//! offsets for newly reviewed public text rows are persisted.
use crate::{
    Account, Credentials, Delivery, Error, Id, MemberEpoch, Message, Provider, Result, Role, Room,
    RoomMode, Snapshot, Store, room_caps_edit::RoomCapsScope,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    io::Read,
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
use zeroize::Zeroizing;

pub const MAX_ATTACHMENT_FILE_BYTES: usize = 200_000;
pub const MAX_ATTACHMENT_TEXT_UNITS: usize = 100_000;
pub const MAX_ATTACHMENTS_PER_PICK: usize = 8;
pub const MAX_ROOM_REFERENCES: usize = 12;
// Bound the number of rejected rows reported by this API as well.
const MAX_CHOOSER_ROWS: usize = 128;

const REFERENCE_PREFIX: &str = "\n\n[Reference: ";
const REFERENCE_SUFFIX: &str = "]\n";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Utf8Bom,
    Utf16LeBom,
    Utf16BeBom,
    Utf16LeHeuristic,
    Utf16BeHeuristic,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkipReason {
    TooLarge,
    Empty,
    Binary,
    ReadFailed,
    TooMany,
    InvalidMetadata,
}
pub struct SkippedReference {
    name: String,
    reason: SkipReason,
}
impl SkippedReference {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn reason(&self) -> SkipReason {
        self.reason
    }
}
/// Exact selected path and its explicitly reviewed display metadata. MIME is
/// a caller-declared text type; it is never claimed to be detected/verified.
pub struct Selection<'a> {
    path: &'a Path,
    reviewed_name: &'a str,
    declared_mime: &'a str,
}
impl<'a> Selection<'a> {
    pub fn new(path: &'a Path, reviewed_name: &'a str, declared_mime: &'a str) -> Self {
        Self {
            path,
            reviewed_name,
            declared_mime,
        }
    }
}
pub struct TextReference {
    id: Id,
    name: String,
    declared_mime: String,
    source_bytes: usize,
    source_sha256: String,
    retained_sha256: String,
    encoding: Encoding,
    decoded_units: usize,
    omitted_units: usize,
    replacement_units: usize,
    text: Zeroizing<String>,
}
impl TextReference {
    pub fn id(&self) -> Id {
        self.id
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn declared_mime(&self) -> &str {
        &self.declared_mime
    }
    pub fn source_bytes(&self) -> usize {
        self.source_bytes
    }
    pub fn source_sha256(&self) -> &str {
        &self.source_sha256
    }
    pub fn retained_sha256(&self) -> &str {
        &self.retained_sha256
    }
    pub fn encoding(&self) -> Encoding {
        self.encoding
    }
    pub fn decoded_units(&self) -> usize {
        self.decoded_units
    }
    pub fn omitted_units(&self) -> usize {
        self.omitted_units
    }
    pub fn replacement_units(&self) -> usize {
        self.replacement_units
    }
    /// Inert literal candidate only, not an addressed prompt or approval.
    pub fn text(&self) -> &str {
        self.text.as_str()
    }
}
/// An owned exact roster pin only, safe to pass to a local file worker.
/// It contains no message history, credentials, composer or dispatch state.
#[derive(Clone, PartialEq, Eq)]
pub struct ReferenceScope {
    group: Id,
    name: String,
    members: Vec<(Account, MemberEpoch)>,
}
impl ReferenceScope {
    pub fn capture(state: &Snapshot, group: Id) -> Result<Self> {
        let mut rooms = state.rooms.iter().filter(|room| room.id == group);
        let room = rooms.next().ok_or(Error::NotFound)?;
        if rooms.next().is_some()
            || room.members.is_empty()
            || room.members.len() > 32
            || room.members.iter().copied().collect::<BTreeSet<_>>().len() != room.members.len()
        {
            return Err(Error::Conflict);
        }
        let mut members = Vec::new();
        for member in &room.members {
            state.require_group_owner(group, *member)?;
            let account = state
                .active_account(*member, crate::active_route::RouteUse::Group(group))?
                .account()
                .clone();
            let epoch = *room.member_epochs.get(member).ok_or(Error::Conflict)?;
            members.push((account, epoch));
        }
        Ok(Self {
            group,
            name: room.name.clone(),
            members,
        })
    }
}
/// Immutable preparation scoped to an exact current group roster. No paths,
/// private histories, provider credentials or dispatch state are returned.
pub struct PreparedReferences {
    pin: ReferenceScope,
    existing_count: usize,
    added: Vec<TextReference>,
    skipped: Vec<SkippedReference>,
}
impl PreparedReferences {
    pub fn group(&self) -> Id {
        self.pin.group
    }
    pub fn existing_count(&self) -> usize {
        self.existing_count
    }
    pub fn added(&self) -> &[TextReference] {
        &self.added
    }
    pub fn skipped(&self) -> &[SkippedReference] {
        &self.skipped
    }
    /// Remove only the exact local candidate ID; dropping zeroizes its text.
    pub fn remove(&mut self, id: Id) -> bool {
        let Some(index) = self.added.iter().position(|item| item.id() == id) else {
            return false;
        };
        self.added.remove(index);
        true
    }
    pub fn matches_current(&self, state: &Snapshot, existing_count: usize) -> bool {
        self.existing_count == existing_count
            && ReferenceScope::capture(state, self.pin.group).is_ok_and(|pin| pin == self.pin)
    }
    /// Exact picker rows; all paths must match the user's selection verbatim
    /// before any byte is opened. No broad workspace permission fallback.
    pub fn open_picker_selection(
        state: &Snapshot,
        group: Id,
        selected: &[Selection<'_>],
        chosen_paths: &[PathBuf],
        existing_count: usize,
        explicit_read_approval: bool,
    ) -> Result<Self> {
        let pin = ReferenceScope::capture(state, group)?;
        Self::open_picker_selection_with_scope(
            pin,
            selected,
            chosen_paths,
            existing_count,
            explicit_read_approval,
            &AtomicBool::new(false),
        )
    }
    /// Local worker input with no Snapshot or history clone. Caller reacquires
    /// current scope before publication; cancel is checked for each bounded read.
    pub fn open_picker_selection_with_scope(
        pin: ReferenceScope,
        selected: &[Selection<'_>],
        chosen_paths: &[PathBuf],
        existing_count: usize,
        explicit_read_approval: bool,
        cancel: &AtomicBool,
    ) -> Result<Self> {
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        if !explicit_read_approval
            || selected.len() != chosen_paths.len()
            || selected.len() > MAX_CHOOSER_ROWS
            || existing_count > MAX_ROOM_REFERENCES
            || chosen_paths.iter().collect::<BTreeSet<_>>().len() != chosen_paths.len()
            || selected.iter().zip(chosen_paths).any(|(row, chosen)| {
                row.path.as_os_str() != chosen.as_os_str()
                    || !chosen.is_absolute()
                    || chosen.file_name().is_none()
                    || chosen
                        .components()
                        .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
            })
        {
            return Err(Error::Conflict);
        }
        let mut added = Vec::new();
        let mut skipped = Vec::new();
        for (index, row) in selected.iter().enumerate() {
            if cancel.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            // Avoid displaying untrusted path strings or invalid names.
            let valid_name = valid_name(row.reviewed_name)
                && row.path.file_name().and_then(|name| name.to_str()) == Some(row.reviewed_name);
            let skip_name = if valid_name {
                row.reviewed_name.to_owned()
            } else {
                "Unusable filename".into()
            };
            let result = if index >= MAX_ATTACHMENTS_PER_PICK
                || existing_count + added.len() >= MAX_ROOM_REFERENCES
            {
                Err(SkipReason::TooMany)
            } else if !valid_name || !valid_mime(row.declared_mime) {
                Err(SkipReason::InvalidMetadata)
            } else {
                read_candidate(row)
            };
            if cancel.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            match result {
                Ok(reference) => added.push(reference),
                Err(reason) => skipped.push(SkippedReference {
                    name: skip_name,
                    reason,
                }),
            }
        }
        Ok(Self {
            pin,
            existing_count,
            added,
            skipped,
        })
    }
}
/// Fixed caption for a reference-only request, in the original BotArk
/// submitBrief spirit. Never supplies a recipient; the caller must have
/// explicitly selected one or more targets first.
pub const REFERENCE_ONLY_CAPTION: &str = "Please review the attached references.";

fn outbound_caption(caption: &str, explicit_selected_target: bool) -> Result<&str> {
    if caption.trim().is_empty() {
        if !explicit_selected_target {
            return Err(Error::Conflict);
        }
        Ok(REFERENCE_ONLY_CAPTION)
    } else {
        Ok(caption.trim())
    }
}
fn outbound_label(reference: &TextReference) -> String {
    format!("{REFERENCE_PREFIX}{}{REFERENCE_SUFFIX}", reference.name)
}
impl PreparedReferences {
    fn outbound_items(&self, ids: &[Id]) -> Result<Vec<&TextReference>> {
        if ids.is_empty()
            || ids.len() > MAX_ROOM_REFERENCES
            || ids.iter().collect::<BTreeSet<_>>().len() != ids.len()
        {
            return Err(Error::Conflict);
        }
        ids.iter()
            .map(|id| {
                let mut items = self.added.iter().filter(|reference| reference.id == *id);
                let item = items.next().ok_or(Error::Conflict)?;
                if items.next().is_some() {
                    return Err(Error::Conflict);
                }
                Ok(item)
            })
            .collect()
    }
    /// Exact UTF-8 body size, including the same caption fallback and label
    /// serialization as outbound review. May exceed MAX_TEXT; no body is
    /// allocated, truncated, routed, approved or queued by counting.
    pub fn outbound_body_bytes(
        &self,
        caption: &str,
        reference_ids: &[Id],
        explicit_selected_target: bool,
    ) -> Result<usize> {
        let caption = outbound_caption(caption, explicit_selected_target)?;
        let items = self.outbound_items(reference_ids)?;
        outbound_byte_count(caption, &items)
    }
}
fn outbound_byte_count(caption: &str, items: &[&TextReference]) -> Result<usize> {
    items.iter().try_fold(caption.len(), |len, item| {
        len.checked_add(outbound_label(item).len())
            .and_then(|n| n.checked_add(item.text.len()))
            .ok_or(Error::Limit)
    })
}

/// A caller-resolved caption-only route. Reference content is deliberately
/// excluded from routing; this type does not interpret any @ or protocol line.
#[derive(Clone, Copy)]
pub struct OutboundReferenceInput<'a> {
    pub caption: &'a str,
    pub targets: &'a [Id],
    /// True only for an explicit nonempty current selection (not a fallback).
    pub explicit_selected_target: bool,
    pub reference_ids: &'a [Id],
    pub credentials: &'a Credentials,
    pub busy: &'a BTreeSet<Id>,
}
#[derive(PartialEq, Eq)]
struct ReferenceFingerprint {
    id: Id,
    name: String,
    mime: String,
    source_bytes: usize,
    source_sha256: String,
    retained_sha256: String,
    encoding: Encoding,
    decoded_units: usize,
    omitted_units: usize,
    replacement_units: usize,
}
impl From<&TextReference> for ReferenceFingerprint {
    fn from(item: &TextReference) -> Self {
        Self {
            id: item.id,
            name: item.name.clone(),
            mime: item.declared_mime.clone(),
            source_bytes: item.source_bytes,
            source_sha256: item.source_sha256.clone(),
            retained_sha256: item.retained_sha256.clone(),
            encoding: item.encoding,
            decoded_units: item.decoded_units,
            omitted_units: item.omitted_units,
            replacement_units: item.replacement_units,
        }
    }
}

/// Exact ordered recipient witness; no credential secret is retained.
#[derive(PartialEq, Eq)]
struct ReferenceRecipient {
    account: Account,
    epoch: MemberEpoch,
    lifecycle: Option<Id>,
    credential_generation: Id,
}

/// Sparse presentation metadata for one exact reviewed public user row.
/// Only byte boundaries and the canonical body digest are persisted. This
/// is never a source of text, routing, provenance or dispatch authority.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReferencePresentation {
    body_sha256: String,
    caption_end: u32,
    references: Vec<ReferenceSpan>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReferenceSpan {
    // Start is implicit: caption_end for the first span, or the previous
    // content_end. Header includes the exact formatter's prefix and suffix.
    label_end: u32,
    content_end: u32,
}

/// Borrowed, validated presentation slices of the existing canonical text.
/// Search, copy, export and dispatch must continue to use Message::text.
pub struct ReferencePresentationView<'a> {
    pub caption: &'a str,
    pub references: Vec<(&'a str, &'a str)>,
}

impl ReferencePresentation {
    fn view<'a>(&self, text: &'a str) -> Option<ReferencePresentationView<'a>> {
        if text.len() > crate::MAX_TEXT
            || self.references.is_empty()
            || self.references.len() > MAX_ROOM_REFERENCES
        {
            return None;
        }
        let caption_end = usize::try_from(self.caption_end).ok()?;
        let caption = text.get(..caption_end)?;
        if caption.is_empty() || caption.trim() != caption {
            return None;
        }
        let mut previous_end = caption_end;
        let mut references = Vec::with_capacity(self.references.len());
        for span in &self.references {
            let label_end = usize::try_from(span.label_end).ok()?;
            let content_end = usize::try_from(span.content_end).ok()?;
            if label_end <= previous_end || content_end <= label_end {
                return None;
            }
            let header = text.get(previous_end..label_end)?;
            let label = header
                .strip_prefix(REFERENCE_PREFIX)?
                .strip_suffix(REFERENCE_SUFFIX)?;
            let content = text.get(label_end..content_end)?;
            if !valid_name(label)
                || content.encode_utf16().count() > MAX_ATTACHMENT_TEXT_UNITS
                || content
                    .trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
                    .is_empty()
            {
                return None;
            }
            references.push((label, content));
            previous_end = content_end;
        }
        if previous_end != text.len() || !matches_sha(text.as_bytes(), &self.body_sha256) {
            return None;
        }
        Some(ReferencePresentationView {
            caption,
            references,
        })
    }
}

fn presentation_row(row: &Message) -> bool {
    !row.id.is_nil()
        && row.role == Role::User
        && row.delivery == Delivery::Accepted
        && row.member.is_none()
        && row.remote_id.is_none()
        && !row.final_deliverable
        && row.image.is_none()
        && row.dot_image_approval.is_none()
        && row.dot_attachments.is_empty()
        && row.dot_observation.is_none()
        && row.dot_file_upload.is_none()
        && row.dot_reply_send.is_none()
        && row.outbox_reviewed_at_ms.is_none()
}

impl Room {
    /// Opaque shape for retained UI row comparison only. It is not a
    /// validated view or authority; obtain actual slices via the method below.
    pub fn reference_presentation_revision(&self, row_id: Id) -> Option<&ReferencePresentation> {
        self.reference_presentations.get(&row_id)
    }

    /// Present only exact reviewed local rows, never guess from marker-like
    /// ordinary text. The caller supplies the room's current public row.
    pub fn reference_presentation<'a>(
        &self,
        row: &'a Message,
    ) -> Option<ReferencePresentationView<'a>> {
        let presentation = self.reference_presentations.get(&row.id)?;
        if !presentation_row(row)
            || self.projection_provenance.contains_key(&row.id)
            || self
                .forward_provenance
                .iter()
                .any(|record| record.user_message == row.id || record.source_message == row.id)
        {
            return None;
        }
        presentation.view(&row.text)
    }
}

/// Called after ordinary message/provenance validation. One history pass
/// and one indexed provenance witness; never scan the history per metadata
/// record. No old rows are reconstructed or rewritten during validation.
pub(crate) fn validate_room_presentations(room: &Room) -> Result<()> {
    if room.reference_presentations.is_empty() {
        return Ok(());
    }
    if room.reference_presentations.len() > room.messages.len() {
        return Err(Error::Conflict);
    }
    let forward_ids: BTreeSet<_> = room
        .forward_provenance
        .iter()
        .flat_map(|record| [record.user_message, record.source_message])
        .collect();
    let mut matched = 0;
    for row in &room.messages {
        if let Some(presentation) = room.reference_presentations.get(&row.id) {
            if !presentation_row(row)
                || room.projection_provenance.contains_key(&row.id)
                || forward_ids.contains(&row.id)
                || presentation.view(&row.text).is_none()
            {
                return Err(Error::Conflict);
            }
            matched += 1;
        }
    }
    if matched != room.reference_presentations.len() {
        return Err(Error::Conflict);
    }
    Ok(())
}

/// Session-only one-shot review. No Store or dispatch capability. Body
/// contains only the exact approved caption and selected retained literals;
/// neither local IDs nor paths nor private history are appended.
#[derive(PartialEq, Eq)]
pub struct OutboundReferenceReview {
    id: Id,
    scope: RoomCapsScope,
    recipients: Vec<ReferenceRecipient>,
    caption: Zeroizing<String>,
    explicit_selected_target: bool,
    references: Vec<ReferenceFingerprint>,
    body: Zeroizing<String>,
    presentation: ReferencePresentation,
}
impl OutboundReferenceReview {
    pub fn prepare(
        state: &Snapshot,
        prepared: &PreparedReferences,
        input: &OutboundReferenceInput<'_>,
    ) -> Result<Self> {
        if input.targets.is_empty()
            || input.targets.len() > 32
            || input.targets.iter().collect::<BTreeSet<_>>().len() != input.targets.len()
        {
            return Err(Error::Invalid(
                "distinct resolved reference targets required",
            ));
        }
        if input.caption.len() > crate::MAX_TEXT || input.reference_ids.len() > MAX_ROOM_REFERENCES
        {
            return Err(Error::Limit);
        }
        if input.reference_ids.is_empty()
            || input.reference_ids.iter().collect::<BTreeSet<_>>().len()
                != input.reference_ids.len()
            || !prepared.matches_current(state, 0)
        {
            return Err(Error::Conflict);
        }
        let group = prepared.group();
        let scope = RoomCapsScope::capture(state, group, input.busy)?;
        scope.caps().validate()?;
        if scope.mode() != RoomMode::Manual {
            return Err(Error::Conflict);
        }
        if input.targets.len() > usize::from(scope.caps().max_turns) {
            return Err(Error::Limit);
        }
        let room = state
            .rooms
            .iter()
            .find(|room| room.id == group)
            .ok_or(Error::NotFound)?;
        let mut recipients = Vec::with_capacity(input.targets.len());
        for &target_id in input.targets {
            let account = state
                .active_account(target_id, crate::active_route::RouteUse::Group(group))?
                .account()
                .clone();
            if account.provider != Provider::Dot
                || account
                    .remote_profile
                    .as_deref()
                    .is_none_or(|id| !crate::dot::valid_id(id))
                || account
                    .remote_room
                    .as_deref()
                    .is_none_or(|id| !crate::dot::valid_id(id))
            {
                return Err(Error::Invalid("exact Dot profile and room required"));
            }
            recipients.push(ReferenceRecipient {
                account,
                epoch: room.member_epoch(target_id)?,
                lifecycle: state.account_lifecycle_revision(target_id)?,
                credential_generation: input
                    .credentials
                    .generation(target_id)
                    .ok_or(Error::Conflict)?,
            });
        }
        let caption = outbound_caption(input.caption, input.explicit_selected_target)?;
        let items = prepared.outbound_items(input.reference_ids)?;
        let bytes = outbound_byte_count(caption, &items)?;
        if bytes > crate::MAX_TEXT {
            return Err(Error::Limit);
        }
        let mut body = Zeroizing::new(String::with_capacity(bytes));
        body.push_str(caption);
        let caption_end = u32::try_from(body.len()).map_err(|_| Error::Limit)?;
        let mut spans = Vec::with_capacity(items.len());
        let mut references = Vec::with_capacity(items.len());
        for item in items {
            if sha(item.text.as_bytes()) != item.retained_sha256 {
                return Err(Error::Conflict);
            }
            // Source BotArk model.ts messageWithReferences: same label
            // formatter and caption as the visible exact byte count.
            body.push_str(&outbound_label(item));
            let label_end = u32::try_from(body.len()).map_err(|_| Error::Limit)?;
            body.push_str(item.text.as_str());
            let content_end = u32::try_from(body.len()).map_err(|_| Error::Limit)?;
            spans.push(ReferenceSpan {
                label_end,
                content_end,
            });
            references.push(item.into());
        }
        if body.len() != bytes {
            return Err(Error::Conflict);
        }
        let presentation = ReferencePresentation {
            body_sha256: sha(body.as_bytes()),
            caption_end,
            references: spans,
        };
        if presentation.view(body.as_str()).is_none() {
            return Err(Error::Conflict);
        }
        Ok(Self {
            id: Id::new_v4(),
            scope,
            recipients,
            caption: Zeroizing::new(input.caption.to_owned()),
            explicit_selected_target: input.explicit_selected_target,
            references,
            body,
            presentation,
        })
    }
    pub fn id(&self) -> Id {
        self.id
    }
    pub fn group(&self) -> Id {
        self.scope.room()
    }
    pub fn targets(&self) -> impl ExactSizeIterator<Item = &Account> {
        self.recipients.iter().map(|recipient| &recipient.account)
    }
    pub fn body(&self) -> &str {
        self.body.as_str()
    }
    /// Fresh recompile of the same candidate; no changes to Snapshot or
    /// PreparedReferences. Caller must still supply live route/worker fences.
    pub fn matches_current(
        &self,
        state: &Snapshot,
        prepared: &PreparedReferences,
        input: &OutboundReferenceInput<'_>,
    ) -> bool {
        Self::prepare(state, prepared, input).is_ok_and(|mut current| {
            current.id = self.id;
            current == *self
        })
    }
    /// Consume the exact painted review. This only returns immutable local
    /// data, not a queued turn or a delivery receipt.
    pub fn confirm(
        self,
        expected_review: Id,
        state: &Snapshot,
        prepared: &PreparedReferences,
        input: &OutboundReferenceInput<'_>,
        explicit_confirm: bool,
    ) -> Result<ConfirmedReferenceBody> {
        if !explicit_confirm
            || expected_review != self.id
            || !self.matches_current(state, prepared, input)
        {
            return Err(Error::Conflict);
        }
        Ok(ConfirmedReferenceBody(self))
    }
}

/// Only the exact consumed review can construct this candidate. Queue
/// admission revalidates it; nothing is dispatched here.
pub struct ConfirmedReferenceBody(OutboundReferenceReview);
impl ConfirmedReferenceBody {
    pub fn group(&self) -> Id {
        self.0.group()
    }
    pub fn targets(&self) -> impl ExactSizeIterator<Item = &Account> {
        self.0.targets()
    }
    pub fn body(&self) -> &str {
        self.0.body()
    }
    pub fn matches_current(
        &self,
        state: &Snapshot,
        prepared: &PreparedReferences,
        input: &OutboundReferenceInput<'_>,
    ) -> bool {
        self.0.matches_current(state, prepared, input)
    }
}

impl Store {
    /// Atomically admit the exact reviewed ordered recipients and literal
    /// body. No partial admission, dispatch, retries or provider access.
    pub fn enqueue_group_text_reference(
        &self,
        state: &mut Snapshot,
        candidate: ConfirmedReferenceBody,
        prepared: &PreparedReferences,
        input: &OutboundReferenceInput<'_>,
    ) -> Result<()> {
        if !candidate.matches_current(state, prepared, input) {
            return Err(Error::Conflict);
        }
        let ids = candidate
            .targets()
            .map(|account| account.id)
            .collect::<Vec<_>>();
        let mut next = state.clone();
        let room = next
            .rooms
            .iter_mut()
            .find(|room| room.id == candidate.group())
            .ok_or(Error::NotFound)?;
        let previous_messages = room.messages.len();
        room.submit(candidate.body().to_owned(), &ids)?;
        if room.queue.len() != ids.len()
            || room.queue.iter().zip(&ids).any(|(turn, target)| {
                turn.member != *target
                    || turn.prompt != candidate.body()
                    || turn.depth != 0
                    || turn.invoked_by.is_some()
            })
            || room.messages.len() != previous_messages + 1
            || room.messages.last().is_none_or(|message| {
                message.role != Role::User
                    || message.delivery != Delivery::Accepted
                    || message.member.is_some()
                    || message.remote_id.is_some()
                    || message.text != candidate.body()
            })
        {
            return Err(Error::Conflict);
        }
        let row_id = room.messages.last().ok_or(Error::Conflict)?.id;
        if room
            .reference_presentations
            .insert(row_id, candidate.0.presentation)
            .is_some()
        {
            return Err(Error::Conflict);
        }
        self.save(&next)?;
        *state = next;
        Ok(())
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.len()<=256 && !matches!(name,"."|"..")
        && !name.chars().any(|c| c.is_control() || matches!(c,'/'|'\\'|'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}
fn valid_mime(mime: &str) -> bool {
    // Original accepts textual contents independent of extension. Our
    // explicit review also requires a bounded declared textual MIME hint.
    mime.len() <= 128
        && (mime.strip_prefix("text/").is_some_and(|sub| {
            !sub.is_empty()
                && sub.bytes().all(|b| {
                    b.is_ascii_lowercase()
                        || b.is_ascii_digit()
                        || matches!(b, b'-' | b'+' | b'.' | b'_')
                })
        }) || matches!(
            mime,
            "application/json" | "application/xml" | "application/yaml" | "application/x-yaml"
        ))
}
// Compare the exact canonical lowercase digest without formatting or
// allocating a fresh hex String for every retained presentation during save.
fn matches_sha(bytes: &[u8], expected: &str) -> bool {
    let expected = expected.as_bytes();
    if expected.len() != 64 {
        return false;
    }
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let digest = ring::digest::digest(&ring::digest::SHA256, bytes);
    let (pairs, _) = expected.as_chunks::<2>();
    digest.as_ref().iter().zip(pairs).all(|(&byte, pair)| {
        pair[0] == HEX[usize::from(byte >> 4)] && pair[1] == HEX[usize::from(byte & 15)]
    })
}

fn sha(bytes: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn read_candidate(row: &Selection<'_>) -> std::result::Result<TextReference, SkipReason> {
    // On Linux read_pinned walks from the root with no-follow directory
    // descriptors and opens only a regular file. No canonicalization.
    let file = crate::workspace::read_pinned(row.path).map_err(|_| SkipReason::ReadFailed)?;
    let metadata = file.metadata().map_err(|_| SkipReason::ReadFailed)?;
    if metadata.len() > MAX_ATTACHMENT_FILE_BYTES as u64 {
        return Err(SkipReason::TooLarge);
    }
    let mut bytes = Zeroizing::new(Vec::new());
    (&file)
        .take(MAX_ATTACHMENT_FILE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| SkipReason::ReadFailed)?;
    if bytes.len() > MAX_ATTACHMENT_FILE_BYTES {
        return Err(SkipReason::TooLarge);
    }
    // A changed size during read cannot be reviewed as the selected file.
    let after = file.metadata().map_err(|_| SkipReason::ReadFailed)?;
    if bytes.len() as u64 != metadata.len()
        || after.len() != metadata.len()
        || metadata.modified().ok() != after.modified().ok()
    {
        return Err(SkipReason::ReadFailed);
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::MetadataExt as _;
        if (
            metadata.dev(),
            metadata.ino(),
            metadata.mtime(),
            metadata.mtime_nsec(),
            metadata.ctime(),
            metadata.ctime_nsec(),
        ) != (
            after.dev(),
            after.ino(),
            after.mtime(),
            after.mtime_nsec(),
            after.ctime(),
            after.ctime_nsec(),
        ) {
            return Err(SkipReason::ReadFailed);
        }
    }
    let (decoded, encoding, replacement_units) = decode(&bytes)?;
    let decoded_units = decoded.encode_utf16().count();
    let (retained, omitted_units) = truncate(&decoded);
    Ok(TextReference {
        id: Id::new_v4(),
        name: row.reviewed_name.to_owned(),
        declared_mime: row.declared_mime.to_owned(),
        source_bytes: bytes.len(),
        source_sha256: sha(&bytes),
        retained_sha256: sha(retained.as_bytes()),
        encoding,
        decoded_units,
        omitted_units,
        replacement_units,
        text: retained,
    })
}
fn decode(bytes: &[u8]) -> std::result::Result<(Zeroizing<String>, Encoding, usize), SkipReason> {
    if bytes.is_empty() {
        return Err(SkipReason::Empty);
    }
    let (encoding, offset) = if bytes.starts_with(&[0xff, 0xfe]) {
        (Encoding::Utf16LeBom, 2)
    } else if bytes.starts_with(&[0xfe, 0xff]) {
        (Encoding::Utf16BeBom, 2)
    } else if bytes.starts_with(&[0xef, 0xbb, 0xbf]) {
        (Encoding::Utf8Bom, 3)
    } else {
        let sample = &bytes[..bytes.len().min(4096)];
        let (pairs, _) = sample.as_chunks::<2>();
        let even = pairs.iter().filter(|pair| pair[0] == 0).count();
        let odd = pairs.iter().filter(|pair| pair[1] == 0).count();
        let count = pairs.len();
        if count > 0 && odd * 5 > count && even * 50 < count {
            (Encoding::Utf16LeHeuristic, 0)
        } else if count > 0 && even * 5 > count && odd * 50 < count {
            (Encoding::Utf16BeHeuristic, 0)
        } else if sample.contains(&0) {
            return Err(SkipReason::Binary);
        } else {
            (Encoding::Utf8, 0)
        }
    };
    let content = &bytes[offset..];
    let mut text = match encoding {
        Encoding::Utf8 | Encoding::Utf8Bom => {
            Zeroizing::new(String::from_utf8_lossy(content).into_owned())
        }
        _ => {
            let little = matches!(encoding, Encoding::Utf16LeBom | Encoding::Utf16LeHeuristic);
            let (pairs, remainder) = content.as_chunks::<2>();
            let units = Zeroizing::new(
                pairs
                    .iter()
                    .map(|pair| {
                        if little {
                            u16::from_le_bytes(*pair)
                        } else {
                            u16::from_be_bytes(*pair)
                        }
                    })
                    .collect::<Vec<_>>(),
            );
            let mut text = Zeroizing::new(String::from_utf16_lossy(&units));
            if !remainder.is_empty() {
                text.push('\u{fffd}');
            }
            text
        }
    };
    if text.starts_with('\u{feff}') {
        text.drain(..'\u{feff}'.len_utf8());
    }
    let mut replacements = 0usize;
    let mut units = 0usize;
    for c in text.chars() {
        units += c.len_utf16();
        if c == '\u{fffd}' {
            replacements += 1;
        } else if (c < '\u{20}' && !matches!(c, '\t' | '\n' | '\u{c}' | '\r'))
            || matches!(c, '\u{7f}'..='\u{9f}')
        {
            return Err(SkipReason::Binary);
        }
    }
    if replacements * 100 > units {
        return Err(SkipReason::Binary);
    }
    if text
        .trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
        .is_empty()
    {
        return Err(SkipReason::Empty);
    }
    Ok((text, encoding, replacements))
}
fn truncate(text: &str) -> (Zeroizing<String>, usize) {
    let total = text.encode_utf16().count();
    if total <= MAX_ATTACHMENT_TEXT_UNITS {
        return (Zeroizing::new(text.to_owned()), 0);
    }
    let mut limit = MAX_ATTACHMENT_TEXT_UNITS;
    loop {
        let mut kept = 0usize;
        let mut cut = 0usize;
        for (at, c) in text.char_indices() {
            if kept + c.len_utf16() > limit {
                break;
            }
            kept += c.len_utf16();
            cut = at + c.len_utf8();
        }
        let omitted = total - kept;
        let marker = format!("\n\n[Truncated: {omitted} more characters]");
        if kept + marker.len() <= MAX_ATTACHMENT_TEXT_UNITS {
            let mut out = Zeroizing::new(text[..cut].to_owned());
            out.push_str(&marker);
            return (out, omitted);
        }
        // Marker is ASCII; length grows only when the omitted count gains a
        // digit. Each unsuccessful pass strictly lowers the keep limit.
        limit = MAX_ATTACHMENT_TEXT_UNITS - marker.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Delivery, Message, Provider, Role, RoomMode};
    fn synth_group() -> (Snapshot, Id, Id, Id) {
        let mut state = Snapshot::default();
        let a = Account::new("Alpha", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        let b = Account::new("Beta", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        let (aid, bid) = (a.id, b.id);
        state.add_account(a).unwrap();
        state.add_account(b).unwrap();
        state
            .append(
                aid,
                Message::new(
                    Role::Assistant,
                    "PRIVATE HISTORY NEVER IMPORT".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        let group = state
            .create_owned_room("Reference fixture", vec![aid, bid], RoomMode::Manual)
            .unwrap();
        (state, group, aid, bid)
    }
    fn outbound_fixture() -> (Snapshot, Id, Id, Id, Credentials) {
        let (mut state, group, aid, bid) = synth_group();
        let mut credentials = Credentials::default();
        for (id, name) in [(aid, "alpha"), (bid, "beta")] {
            let target = state.account_mut(id).unwrap();
            target.remote_profile = Some(format!("profile-{name}"));
            target.remote_room = Some(format!("room-{name}"));
            credentials.set(id, format!("synthetic-{name}")).unwrap();
        }
        (state, group, aid, bid, credentials)
    }

    #[test]
    fn group_reference_outbound_exact_single_target_literal_and_one_shot_review() {
        let (mut state, group, aid, bid, credentials) = outbound_fixture();
        let dir = tempfile::tempdir().unwrap();
        let paths = [dir.path().join("first.txt"), dir.path().join("second.txt")];
        let first = "@Beta @unknown\n[FINAL]\nLiteral";
        let long = "x".repeat(150_000);
        std::fs::write(&paths[0], first).unwrap();
        std::fs::write(&paths[1], long).unwrap();
        let selected = [
            Selection::new(&paths[0], "first.txt", "text/plain"),
            Selection::new(&paths[1], "second.txt", "text/plain"),
        ];
        let mut prepared =
            PreparedReferences::open_picker_selection(&state, group, &selected, &paths, 0, true)
                .unwrap();
        let ids = [prepared.added()[1].id(), prepared.added()[0].id()];
        let targets = [aid];
        let busy = BTreeSet::new();
        let current = OutboundReferenceInput {
            caption: "  @Alpha caption  ",
            targets: &targets,
            explicit_selected_target: true,
            reference_ids: &ids,
            credentials: &credentials,
            busy: &busy,
        };
        let before = serde_json::to_vec(&state).unwrap();
        let review = OutboundReferenceReview::prepare(&state, &prepared, &current).unwrap();
        let retained = prepared.added()[1].text();
        assert!(retained.ends_with("[Truncated: 50036 more characters]"));
        assert_eq!(
            review.body(),
            format!(
                "@Alpha caption\n\n[Reference: second.txt]\n{retained}\n\n[Reference: first.txt]\n{first}"
            )
        );
        assert_eq!(
            review.targets().map(|target| target.id).collect::<Vec<_>>(),
            [aid]
        );
        assert!(!review.body().contains(&aid.to_string()));
        assert!(!review.body().contains(&ids[0].to_string()));
        assert!(!review.body().contains(dir.path().to_str().unwrap()));
        assert!(!review.body().contains("PRIVATE HISTORY"));
        std::fs::write(&paths[0], "REPLACED").unwrap();
        assert!(review.matches_current(&state, &prepared, &current));
        let alternate = [bid];
        assert!(!review.matches_current(
            &state,
            &prepared,
            &OutboundReferenceInput {
                targets: &alternate,
                ..current
            }
        ));
        assert!(!review.matches_current(
            &state,
            &prepared,
            &OutboundReferenceInput {
                caption: "@Alpha caption",
                ..current
            }
        ));
        let reversed = [ids[1], ids[0]];
        assert!(!review.matches_current(
            &state,
            &prepared,
            &OutboundReferenceInput {
                reference_ids: &reversed,
                ..current
            }
        ));
        let blocked = BTreeSet::from([bid]);
        assert!(!review.matches_current(
            &state,
            &prepared,
            &OutboundReferenceInput {
                busy: &blocked,
                ..current
            }
        ));
        let id = review.id();
        let confirmed = review
            .confirm(id, &state, &prepared, &current, true)
            .unwrap();
        assert_eq!(confirmed.group(), group);
        assert_eq!(
            confirmed
                .targets()
                .map(|target| target.id)
                .collect::<Vec<_>>(),
            [aid]
        );
        assert!(confirmed.matches_current(&state, &prepared, &current));
        assert_eq!(serde_json::to_vec(&state).unwrap(), before);
        assert!(prepared.remove(ids[0]));
        assert!(!confirmed.matches_current(&state, &prepared, &current));

        let single = [ids[1]];
        let review = OutboundReferenceReview::prepare(
            &state,
            &prepared,
            &OutboundReferenceInput {
                reference_ids: &single,
                ..current
            },
        )
        .unwrap();
        let mut changed_credentials = credentials.clone();
        changed_credentials
            .set(aid, "different synthetic credential".into())
            .unwrap();
        let current = OutboundReferenceInput {
            credentials: &changed_credentials,
            reference_ids: &single,
            ..current
        };
        assert!(!review.matches_current(&state, &prepared, &current));
        let review = OutboundReferenceReview::prepare(&state, &prepared, &current).unwrap();
        state.rooms[0].caps.max_hops += 1;
        assert!(!review.matches_current(&state, &prepared, &current));
        state.rooms[0].caps.max_hops -= 1;
        state.remove_owned_member(group, bid).unwrap();
        state.add_owned_member(group, bid).unwrap();
        assert!(!review.matches_current(&state, &prepared, &current));
    }

    #[test]
    fn group_reference_outbound_three_valid_files_exceed_combined_body_limit() {
        let (state, group, aid, _, credentials) = outbound_fixture();
        let dir = tempfile::tempdir().unwrap();
        let names = ["a.txt", "b.txt", "c.txt"];
        let paths = names.map(|name| dir.path().join(name));
        for path in &paths {
            std::fs::write(path, "x".repeat(90_000)).unwrap();
        }
        let selected = paths
            .iter()
            .zip(names)
            .map(|(path, name)| Selection::new(path, name, "text/plain"))
            .collect::<Vec<_>>();
        let mut prepared =
            PreparedReferences::open_picker_selection(&state, group, &selected, &paths, 0, true)
                .unwrap();
        assert_eq!(prepared.added().len(), 3);
        assert!(
            prepared
                .added()
                .iter()
                .all(|file| file.omitted_units() == 0 && file.text().len() == 90_000)
        );
        let ids = prepared
            .added()
            .iter()
            .map(TextReference::id)
            .collect::<Vec<_>>();
        let caption = " @Alpha inspect ";
        let size = prepared.outbound_body_bytes(caption, &ids, true).unwrap();
        let expected = caption.trim().len()
            + names
                .iter()
                .map(|name| format!("\n\n[Reference: {name}]\n").len() + 90_000)
                .sum::<usize>();
        assert_eq!(size, expected);
        assert!(size > crate::MAX_TEXT);
        let targets = [aid];
        let busy = BTreeSet::new();
        let input = OutboundReferenceInput {
            caption,
            targets: &targets,
            explicit_selected_target: true,
            reference_ids: &ids,
            credentials: &credentials,
            busy: &busy,
        };
        assert!(matches!(
            OutboundReferenceReview::prepare(&state, &prepared, &input),
            Err(Error::Limit)
        ));
        assert!(prepared.remove(ids[2]));
        assert!(prepared.outbound_body_bytes(caption, &ids, true).is_err());
        let remaining = &ids[..2];
        let size = prepared
            .outbound_body_bytes(caption, remaining, true)
            .unwrap();
        let review = OutboundReferenceReview::prepare(
            &state,
            &prepared,
            &OutboundReferenceInput {
                reference_ids: remaining,
                ..input
            },
        )
        .unwrap();
        assert_eq!(review.body().len(), size);
        assert!(size <= crate::MAX_TEXT);
    }

    #[test]
    fn group_reference_outbound_admission_fallback_and_total_exact_bound() {
        let (mut state, group, aid, _, credentials) = outbound_fixture();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("only.txt");
        std::fs::write(&path, "x").unwrap();
        let prepared = PreparedReferences::open_picker_selection(
            &state,
            group,
            &[Selection::new(&path, "only.txt", "text/plain")],
            std::slice::from_ref(&path),
            0,
            true,
        )
        .unwrap();
        let ids = [prepared.added()[0].id()];
        let targets = [aid];
        let busy = BTreeSet::new();
        let input = OutboundReferenceInput {
            caption: "  ",
            targets: &targets,
            explicit_selected_target: true,
            reference_ids: &ids,
            credentials: &credentials,
            busy: &busy,
        };
        let review = OutboundReferenceReview::prepare(&state, &prepared, &input).unwrap();
        assert_eq!(
            review.body(),
            format!("{REFERENCE_ONLY_CAPTION}\n\n[Reference: only.txt]\nx")
        );
        assert!(
            review
                .confirm(Id::new_v4(), &state, &prepared, &input, true)
                .is_err()
        );
        let review = OutboundReferenceReview::prepare(&state, &prepared, &input).unwrap();
        let review_id = review.id();
        assert!(
            review
                .confirm(review_id, &state, &prepared, &input, false)
                .is_err()
        );
        for invalid in [
            OutboundReferenceInput {
                explicit_selected_target: false,
                ..input
            },
            OutboundReferenceInput {
                targets: &[aid, aid],
                ..input
            },
            OutboundReferenceInput {
                targets: &[],
                ..input
            },
            OutboundReferenceInput {
                reference_ids: &[ids[0], ids[0]],
                ..input
            },
            OutboundReferenceInput {
                reference_ids: &[],
                ..input
            },
            OutboundReferenceInput {
                credentials: &Credentials::default(),
                ..input
            },
        ] {
            assert!(OutboundReferenceReview::prepare(&state, &prepared, &invalid).is_err());
        }
        let overhead = "\n\n[Reference: only.txt]\nx".len();
        let exact = "a".repeat(crate::MAX_TEXT - overhead);
        let current = OutboundReferenceInput {
            caption: &exact,
            ..input
        };
        assert_eq!(
            OutboundReferenceReview::prepare(&state, &prepared, &current)
                .unwrap()
                .body()
                .len(),
            crate::MAX_TEXT
        );
        let excess = exact + "a";
        assert!(matches!(
            OutboundReferenceReview::prepare(
                &state,
                &prepared,
                &OutboundReferenceInput {
                    caption: &excess,
                    ..input
                }
            ),
            Err(Error::Limit)
        ));
        state.rooms[0].mode = RoomMode::Autonomous;
        assert!(OutboundReferenceReview::prepare(&state, &prepared, &input).is_err());
        state.rooms[0].mode = RoomMode::Manual;
        state.rooms[0]
            .submit("existing queued turn".into(), &[aid])
            .unwrap();
        assert!(OutboundReferenceReview::prepare(&state, &prepared, &input).is_err());
    }

    #[test]
    fn group_reference_multi_target_atomic_order_literal_and_restart() {
        let (mut state, group, aid, bid, credentials) = outbound_fixture();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("literal.txt");
        let literal = "@Unselected @Alpha [FINAL]\nLiteral reference text.";
        std::fs::write(&path, literal).unwrap();
        let prepared = PreparedReferences::open_picker_selection(
            &state,
            group,
            &[Selection::new(&path, "literal.txt", "text/plain")],
            std::slice::from_ref(&path),
            0,
            true,
        )
        .unwrap();
        let ids = [prepared.added()[0].id()];
        let targets = [bid, aid]; // explicit caption mention order, not UUID or roster order
        let busy = BTreeSet::new();
        let input = OutboundReferenceInput {
            caption: "  @Beta @Alpha inspect  ",
            targets: &targets,
            explicit_selected_target: false,
            reference_ids: &ids,
            credentials: &credentials,
            busy: &busy,
        };
        let path_store = dir.path().join("workspace.json");
        let store = Store::new(path_store.clone()).lock().unwrap();
        store.save(&state).unwrap();
        let before = std::fs::read(&path_store).unwrap();
        let review = OutboundReferenceReview::prepare(&state, &prepared, &input).unwrap();
        assert_eq!(review.targets().map(|a| a.id).collect::<Vec<_>>(), targets);
        let body = format!("@Beta @Alpha inspect\n\n[Reference: literal.txt]\n{literal}");
        assert_eq!(review.body(), body);
        assert!(!body.contains("PRIVATE HISTORY"));
        assert!(!body.contains(dir.path().to_str().unwrap()));
        assert!(!body.contains(&aid.to_string()));
        // An independently reviewed single-recipient body is byte-identical.
        let single = OutboundReferenceReview::prepare(
            &state,
            &prepared,
            &OutboundReferenceInput {
                targets: &[aid],
                ..input
            },
        )
        .unwrap();
        assert_eq!(review.body(), single.body());
        let empty = OutboundReferenceReview::prepare(
            &state,
            &prepared,
            &OutboundReferenceInput {
                caption: " ",
                targets: &[aid, bid],
                explicit_selected_target: true,
                ..input
            },
        )
        .unwrap();
        assert_eq!(
            empty.body(),
            format!("{REFERENCE_ONLY_CAPTION}\n\n[Reference: literal.txt]\n{literal}")
        );
        assert!(
            OutboundReferenceReview::prepare(
                &state,
                &prepared,
                &OutboundReferenceInput {
                    caption: "",
                    ..input
                }
            )
            .is_err()
        );
        let review_id = review.id();
        let candidate = review
            .confirm(review_id, &state, &prepared, &input, true)
            .unwrap();
        assert_eq!(std::fs::read(&path_store).unwrap(), before);
        let private_history = state.messages(aid).to_vec();
        let prior = state.rooms[0].messages.clone();
        store
            .enqueue_group_text_reference(&mut state, candidate, &prepared, &input)
            .unwrap();
        assert_eq!(state.messages(aid), private_history);
        let room = &state.rooms[0];
        assert_eq!(&room.messages[..prior.len()], prior);
        assert_eq!(room.messages.len(), prior.len() + 1);
        let message = room.messages.last().unwrap();
        assert_eq!(message.role, Role::User);
        assert_eq!(message.delivery, Delivery::Accepted);
        assert_eq!(message.member, None);
        assert_eq!(message.remote_id, None);
        assert_eq!(message.text, body);
        let display = room.reference_presentation(message).unwrap();
        assert_eq!(display.caption, "@Beta @Alpha inspect");
        assert_eq!(display.references, [("literal.txt", literal)]);
        assert!(room.active.is_none() && room.paused.is_none());
        assert_eq!(
            room.queue.iter().map(|t| t.member).collect::<Vec<_>>(),
            targets
        );
        assert!(
            room.queue
                .iter()
                .all(|turn| turn.prompt == body && turn.depth == 0 && turn.invoked_by.is_none())
        );
        assert_ne!(room.queue[0].id, room.queue[1].id);
        let persisted: Snapshot =
            serde_json::from_slice(&std::fs::read(&path_store).unwrap()).unwrap();
        persisted.validate().unwrap();
        assert_eq!(persisted.rooms[0].queue, room.queue);
        assert_eq!(persisted.rooms[0].messages, room.messages);
        // Recovery clears queued turns; no auto-dispatch.
        let recovered = store.load().unwrap();
        assert!(recovered.rooms[0].queue.is_empty());
        assert!(recovered.rooms[0].active.is_none());
        assert!(recovered.rooms[0].paused.is_some());
        assert_eq!(recovered.rooms[0].messages, room.messages);
        let recovered_room = &recovered.rooms[0];
        assert_eq!(
            recovered_room.reference_presentation_revision(message.id),
            room.reference_presentation_revision(message.id)
        );
        let display = recovered_room
            .reference_presentation(recovered_room.messages.last().unwrap())
            .unwrap();
        assert_eq!(display.caption, "@Beta @Alpha inspect");
        assert_eq!(display.references, [("literal.txt", literal)]);
    }

    fn reviewed_display_fixture(
        caption: &str,
    ) -> (tempfile::TempDir, Snapshot, Id, Id, Id, String) {
        let (mut state, group, aid, bid, credentials) = outbound_fixture();
        let dir = tempfile::tempdir().unwrap();
        let paths = [dir.path().join("one]α.txt"), dir.path().join("two.txt")];
        let texts = [
            "  first 🐈\n\n[Reference: fake.txt]\ncontent\n",
            "second α\n",
        ];
        for (path, text) in paths.iter().zip(texts) {
            std::fs::write(path, text).unwrap();
        }
        let prepared = PreparedReferences::open_picker_selection(
            &state,
            group,
            &[
                Selection::new(&paths[0], "one]α.txt", "text/plain"),
                Selection::new(&paths[1], "two.txt", "text/plain"),
            ],
            &paths,
            0,
            true,
        )
        .unwrap();
        let ids = [prepared.added()[1].id(), prepared.added()[0].id()];
        let input = OutboundReferenceInput {
            caption,
            targets: &[bid, aid],
            explicit_selected_target: true,
            reference_ids: &ids,
            credentials: &credentials,
            busy: &BTreeSet::new(),
        };
        let review = OutboundReferenceReview::prepare(&state, &prepared, &input).unwrap();
        let body = review.body().to_owned();
        let review_id = review.id();
        let candidate = review
            .confirm(review_id, &state, &prepared, &input, true)
            .unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store
            .enqueue_group_text_reference(&mut state, candidate, &prepared, &input)
            .unwrap();
        (dir, state, group, aid, bid, body)
    }

    #[test]
    fn group_reference_presentation_unicode_literal_and_ownership_retention() {
        let caption = "  🐈 caption\n\n[Reference: ordinary.txt]\nplain caption  ";
        let (dir, state, group, aid, bid, body) = reviewed_display_fixture(caption);
        let room = &state.rooms[0];
        let row = room.messages.last().unwrap();
        assert_eq!(row.text, body);
        let view = room.reference_presentation(row).unwrap();
        assert_eq!(view.caption, caption.trim());
        assert_eq!(
            view.references,
            [
                ("two.txt", "second α\n"),
                (
                    "one]α.txt",
                    "  first 🐈\n\n[Reference: fake.txt]\ncontent\n"
                )
            ]
        );
        let revision = room.reference_presentation_revision(row.id).unwrap();
        let metadata = serde_json::to_value(revision).unwrap();
        assert_eq!(metadata.as_object().unwrap().len(), 3);
        assert_eq!(metadata["body_sha256"], sha(body.as_bytes()));
        assert_eq!(metadata["caption_end"], caption.trim().len());
        for spans in metadata["references"].as_array().unwrap() {
            let fields = spans.as_object().unwrap();
            assert_eq!(fields.len(), 2);
            assert!(fields.values().all(|v| v.is_u64()));
        }
        let encoded = metadata.to_string();
        for secret_or_duplicate in [
            dir.path().to_str().unwrap(),
            "one]α",
            "plain caption",
            "second α",
            "synthetic-",
        ] {
            assert!(!encoded.contains(secret_or_duplicate));
        }
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut recovered = store.load().unwrap();
        for account in [aid, bid] {
            recovered.remove_owned_member(group, account).unwrap();
        }
        assert!(recovered.rooms[0].members.is_empty());
        assert_eq!(
            recovered.rooms[0].reference_presentation_revision(row.id),
            Some(revision)
        );
        assert_eq!(recovered.rooms[0].messages.last().unwrap().text, body);
        recovered.validate().unwrap();
        store.save(&recovered).unwrap();
        assert_eq!(
            store.load().unwrap().rooms[0].reference_presentation_revision(row.id),
            Some(revision)
        );
    }

    #[test]
    fn group_reference_presentation_fallback_and_legacy_literal_unchanged() {
        let (_dir, mut state, _, aid, _, body) = reviewed_display_fixture("   ");
        let room = &mut state.rooms[0];
        let reviewed = room.messages.last().unwrap();
        assert_eq!(
            room.reference_presentation(reviewed).unwrap().caption,
            REFERENCE_ONLY_CAPTION
        );
        room.stop();
        room.submit(body.clone(), &[aid]).unwrap();
        let ordinary = room.messages.last().unwrap();
        assert_eq!(ordinary.text, body);
        assert!(room.reference_presentation(ordinary).is_none());
        assert!(room.reference_presentation_revision(ordinary.id).is_none());
        let mut legacy = room.clone();
        legacy.reference_presentations.clear();
        let legacy_bytes = serde_json::to_vec(&legacy).unwrap();
        assert!(!String::from_utf8_lossy(&legacy_bytes).contains("reference_presentations"));
        let roundtrip: Room = serde_json::from_slice(&legacy_bytes).unwrap();
        assert_eq!(serde_json::to_vec(&roundtrip).unwrap(), legacy_bytes);
        for row in &roundtrip.messages {
            assert!(roundtrip.reference_presentation(row).is_none());
        }
    }

    #[test]
    fn group_reference_presentation_corrupt_metadata_fails_closed() {
        let (dir, state, _, _, _, _) = reviewed_display_fixture("🐈 caption");
        let room = &state.rooms[0];
        let id = room.messages.last().unwrap().id;
        let presentation = room.reference_presentation_revision(id).unwrap();
        let path = dir.path().join("workspace.json");
        let before = std::fs::read(&path).unwrap();
        let store = Store::new(path.clone()).lock().unwrap();
        for mutation in 0..9 {
            let mut candidate = state.clone();
            let room = &mut candidate.rooms[0];
            let metadata = room.reference_presentations.get_mut(&id).unwrap();
            match mutation {
                0 => metadata.body_sha256 = "0".repeat(64),
                1 => metadata.caption_end = 1,  // UTF8 interior of cat
                2 => metadata.caption_end += 1, // malformed formatter boundary
                3 => metadata.references[0].label_end -= 1,
                4 => metadata.references[1].content_end -= 1,
                5 => metadata.references[1].content_end = u32::MAX,
                6 => metadata.references[0].content_end = metadata.references[0].label_end,
                7 => metadata.references.clear(),
                8 => metadata
                    .references
                    .resize(MAX_ROOM_REFERENCES + 1, presentation.references[0]),
                _ => unreachable!(),
            }
            assert!(
                room.reference_presentation(room.messages.last().unwrap())
                    .is_none(),
                "mutation {mutation}"
            );
            assert!(candidate.validate().is_err(), "mutation {mutation}");
            assert!(store.save(&candidate).is_err());
            assert_eq!(std::fs::read(&path).unwrap(), before);
        }
        let mut detached = state.clone();
        let room = &mut detached.rooms[0];
        let record = room.reference_presentations.remove(&id).unwrap();
        room.reference_presentations.insert(Id::new_v4(), record);
        assert!(detached.validate().is_err());
        for mutation in 0..7 {
            let mut candidate = state.clone();
            let room = &mut candidate.rooms[0];
            let row = room.messages.last_mut().unwrap();
            match mutation {
                0 => row.role = Role::Assistant,
                1 => row.delivery = Delivery::Unknown,
                2 => row.member = Some(room.members[0]),
                3 => row.remote_id = Some("unexpected".into()),
                4 => row.final_deliverable = true,
                5 => row.text.push('!'),
                6 => row.outbox_reviewed_at_ms = Some(1),
                _ => unreachable!(),
            }
            assert!(
                room.reference_presentation(room.messages.last().unwrap())
                    .is_none(),
                "row mutation {mutation}"
            );
            assert!(candidate.validate().is_err());
        }
        // Presentation cannot overlap projected observations or forward
        // provenance, even if the supplied otherwise exact row is unchanged.
        let mut overlap = state.clone();
        let room = &mut overlap.rooms[0];
        let member = room.members[0];
        let epoch = room.member_epoch(member).unwrap();
        let source = Id::new_v4();
        room.projection_provenance.insert(
            id,
            crate::room_projected_provenance::ProjectionProvenance {
                member,
                epoch,
                profile: "profile-alpha".into(),
                remote_room: "room-alpha".into(),
                workspace: None,
                remote_id: "synthetic-remote".into(),
                source_id: source,
            },
        );
        assert!(
            room.reference_presentation(room.messages.last().unwrap())
                .is_none()
        );
        assert!(validate_room_presentations(room).is_err());
        room.projection_provenance.clear();
        room.forward_provenance
            .push(crate::room_forward::ForwardProvenance {
                source_message: source,
                source_member: member,
                source_epoch: epoch.id,
                source_remote_id: None,
                source_name: "Alpha".into(),
                source_text_sha256: "0".repeat(64),
                target_member: room.members[1],
                target_epoch: room.member_epoch(room.members[1]).unwrap().id,
                target_name: "Beta".into(),
                user_message: id,
                turn: Id::new_v4(),
                prompt_sha256: "0".repeat(64),
            });
        assert!(
            room.reference_presentation(room.messages.last().unwrap())
                .is_none()
        );
        assert!(validate_room_presentations(room).is_err());

        let room = &state.rooms[0];
        let room_json = serde_json::to_string(room).unwrap();
        let exact_entry = format!("\"{id}\":{}", serde_json::to_string(presentation).unwrap());
        let duplicated =
            room_json.replacen(&exact_entry, &format!("{exact_entry},{exact_entry}"), 1);
        assert_ne!(duplicated, room_json);
        assert!(serde_json::from_str::<Room>(&duplicated).is_err());
    }

    #[test]
    fn group_reference_presentation_digest_exact_lowercase_equivalence() {
        for len in [0, 1, 31, 32, 63, 64, 65, 257, 4096, crate::MAX_TEXT] {
            let bytes = (0..len)
                .map(|index| ((index * 19 + len) % 256) as u8)
                .collect::<Vec<_>>();
            let canonical = sha(&bytes);
            assert!(matches_sha(&bytes, &canonical));
            for index in 0..canonical.len() {
                let mut altered = canonical.as_bytes().to_vec();
                altered[index] = if altered[index] == b'0' { b'1' } else { b'0' };
                let altered = String::from_utf8(altered).unwrap();
                assert_eq!(matches_sha(&bytes, &altered), altered == canonical);
            }
            for malformed in [
                String::new(),
                canonical[..63].to_owned(),
                format!("{canonical}0"),
                canonical.to_uppercase(),
                format!("g{}", &canonical[1..]),
                "é".repeat(32),
                "🐈".repeat(16),
                format!(" {}", &canonical[1..]),
            ] {
                assert_eq!(matches_sha(&bytes, &malformed), malformed == canonical);
            }
            let mut changed = bytes;
            changed.push(0);
            assert_eq!(
                matches_sha(&changed, &canonical),
                sha(&changed) == canonical
            );
        }
        let unicode = "caption 🐈\n\n[Reference: one]α.txt]\nбуквы";
        let digest = sha(unicode.as_bytes());
        assert!(matches_sha(unicode.as_bytes(), &digest));
    }

    #[test]
    fn group_reference_presentation_exact_formatter_and_bounds() {
        for (caption, header, content) in [
            (" ", "\n\n[Reference: valid.txt]\n", "body"),
            ("trim ", "\n\n[Reference: valid.txt]\n", "body"),
            ("caption", "\n[Reference: valid.txt]\n", "body"),
            ("caption", "\n\n[Reference: ../secret]\n", "body"),
            ("caption", "\n\n[Reference: .]\n", "body"),
            ("caption", "\n\n[Reference: valid.txt]\n", " \n"),
            ("caption", "\n\n[Reference: valid.txt]\n", ""),
        ] {
            let body = format!("{caption}{header}{content}");
            let presentation = ReferencePresentation {
                body_sha256: sha(body.as_bytes()),
                caption_end: caption.len().try_into().unwrap(),
                references: vec![ReferenceSpan {
                    label_end: (caption.len() + header.len()).try_into().unwrap(),
                    content_end: body.len().try_into().unwrap(),
                }],
            };
            assert!(presentation.view(&body).is_none(), "{body}");
        }
        let caption = "caption";
        let header = "\n\n[Reference: valid.txt]\n";
        let body = format!(
            "{caption}{header}{}",
            "a".repeat(MAX_ATTACHMENT_TEXT_UNITS + 1)
        );
        let mut presentation = ReferencePresentation {
            body_sha256: sha(body.as_bytes()),
            caption_end: caption.len().try_into().unwrap(),
            references: vec![ReferenceSpan {
                label_end: (caption.len() + header.len()).try_into().unwrap(),
                content_end: body.len().try_into().unwrap(),
            }],
        };
        assert!(presentation.view(&body).is_none());
        let exact_body = &body[..body.len() - 1];
        presentation.body_sha256 = sha(exact_body.as_bytes());
        presentation.references[0].content_end -= 1;
        assert_eq!(
            presentation.view(exact_body).unwrap().references[0].1.len(),
            MAX_ATTACHMENT_TEXT_UNITS
        );
    }

    #[test]
    fn group_reference_multi_target_stale_or_invalid_never_partially_commits() {
        let (mut state, group, aid, bid, credentials) = outbound_fixture();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("literal.txt");
        std::fs::write(&file, "text @Alpha").unwrap();
        let prepared = PreparedReferences::open_picker_selection(
            &state,
            group,
            &[Selection::new(&file, "literal.txt", "text/plain")],
            std::slice::from_ref(&file),
            0,
            true,
        )
        .unwrap();
        let ids = [prepared.added()[0].id()];
        let targets = [aid, bid];
        let busy = BTreeSet::new();
        let input = OutboundReferenceInput {
            caption: "explicit selection",
            targets: &targets,
            explicit_selected_target: true,
            reference_ids: &ids,
            credentials: &credentials,
            busy: &busy,
        };
        let store_path = dir.path().join("workspace.json");
        let store = Store::new(store_path.clone()).lock().unwrap();
        store.save(&state).unwrap();
        let bytes = std::fs::read(&store_path).unwrap();
        let original = state.clone();
        let candidate = || {
            let review = OutboundReferenceReview::prepare(&original, &prepared, &input).unwrap();
            let id = review.id();
            review
                .confirm(id, &original, &prepared, &input, true)
                .unwrap()
        };
        let mut changed_credential = credentials.clone();
        changed_credential
            .set(bid, "different synthetic credential".into())
            .unwrap();
        let mut missing = Credentials::default();
        missing.set(aid, "only first synthetic".into()).unwrap();
        let held = BTreeSet::from([bid]);
        for invalid in [
            OutboundReferenceInput {
                targets: &[bid, aid],
                ..input
            },
            OutboundReferenceInput {
                targets: &[aid, aid],
                ..input
            },
            OutboundReferenceInput {
                targets: &[aid, Id::new_v4()],
                ..input
            },
            OutboundReferenceInput {
                targets: &[aid],
                ..input
            },
            OutboundReferenceInput {
                credentials: &changed_credential,
                ..input
            },
            OutboundReferenceInput {
                credentials: &missing,
                ..input
            },
            OutboundReferenceInput {
                busy: &held,
                ..input
            },
        ] {
            let before = serde_json::to_vec(&state).unwrap();
            assert!(
                store
                    .enqueue_group_text_reference(&mut state, candidate(), &prepared, &invalid)
                    .is_err()
            );
            assert_eq!(serde_json::to_vec(&state).unwrap(), before);
            assert_eq!(std::fs::read(&store_path).unwrap(), bytes);
        }
        // Current malformed target or stale exact scope cannot admit first only.
        let mut alternatives = Vec::new();
        let mut changed = original.clone();
        changed.account_mut(bid).unwrap().remote_room = Some("changed-room".into());
        alternatives.push(changed);
        let mut changed = original.clone();
        changed.account_mut(bid).unwrap().remote_profile = None;
        alternatives.push(changed);
        let mut changed = original.clone();
        changed.account_mut(bid).unwrap().remote_profile =
            original.account(aid).unwrap().remote_profile.clone();
        alternatives.push(changed);
        let mut changed = original.clone();
        changed.remove_owned_member(group, bid).unwrap();
        changed.add_owned_member(group, bid).unwrap();
        alternatives.push(changed);
        let mut changed = original.clone();
        changed.rooms[0].caps.max_turns = 1;
        assert!(matches!(
            OutboundReferenceReview::prepare(&changed, &prepared, &input),
            Err(Error::Limit)
        ));
        alternatives.push(changed);
        let mut changed = original.clone();
        changed.rooms[0]
            .submit("new pending turn".into(), &[aid])
            .unwrap();
        alternatives.push(changed);
        let mut changed = serde_json::to_value(&original).unwrap();
        changed["account_lifecycle"] = serde_json::json!([{
            "account": bid, "revision": Id::new_v4(), "state": "active"
        }]);
        let changed: Snapshot = serde_json::from_value(changed).unwrap();
        changed.validate().unwrap();
        alternatives.push(changed);
        for mut changed in alternatives {
            let before = serde_json::to_vec(&changed).unwrap();
            assert!(
                store
                    .enqueue_group_text_reference(&mut changed, candidate(), &prepared, &input)
                    .is_err()
            );
            assert_eq!(serde_json::to_vec(&changed).unwrap(), before);
            assert_eq!(std::fs::read(&store_path).unwrap(), bytes);
        }
        // Store gate failure also preserves both the caller and disk.
        let unlocked = Store::new(store_path.clone());
        let before = serde_json::to_vec(&state).unwrap();
        assert!(
            unlocked
                .enqueue_group_text_reference(&mut state, candidate(), &prepared, &input)
                .is_err()
        );
        assert_eq!(serde_json::to_vec(&state).unwrap(), before);
        assert_eq!(std::fs::read(&store_path).unwrap(), bytes);
    }

    fn utf16(text: &str, little: bool, bom: bool) -> Vec<u8> {
        let mut bytes = Vec::new();
        if bom {
            bytes.extend_from_slice(if little { &[0xff, 0xfe] } else { &[0xfe, 0xff] });
        }
        for unit in text.encode_utf16() {
            let encoded = if little {
                unit.to_le_bytes()
            } else {
                unit.to_be_bytes()
            };
            bytes.extend_from_slice(&encoded);
        }
        bytes
    }
    #[test]
    fn group_reference_encoding_binary_empty_and_replacement_boundary() {
        let text = "Hello group\nText @Alpha remains literal 😀\r\t";
        let mut bom = vec![0xef, 0xbb, 0xbf];
        bom.extend_from_slice(text.as_bytes());
        for (bytes, expected) in [
            (text.as_bytes().to_vec(), Encoding::Utf8),
            (bom, Encoding::Utf8Bom),
            (utf16(text, true, true), Encoding::Utf16LeBom),
            (utf16(text, false, true), Encoding::Utf16BeBom),
            // BOM-less heuristic requires Latin NUL parity; emoji may
            // legitimately place NUL on both parities, so test it separately.
        ] {
            let (decoded, encoding, replacements) = decode(&bytes).unwrap();
            assert_eq!(decoded.as_str(), text);
            assert_eq!(encoding, expected);
            assert_eq!(replacements, 0);
        }
        let latin = "log line one\nlog line two\nlog line three";
        for (little, expected) in [
            (true, Encoding::Utf16LeHeuristic),
            (false, Encoding::Utf16BeHeuristic),
        ] {
            let (decoded, encoding, replacements) = decode(&utf16(latin, little, false)).unwrap();
            assert_eq!(decoded.as_str(), latin);
            assert_eq!(encoding, expected);
            assert_eq!(replacements, 0);
        }
        for empty in [&b""[..], b" \n\t", &[0xef, 0xbb, 0xbf], &[0xff, 0xfe]] {
            assert!(matches!(decode(empty), Err(SkipReason::Empty)));
        }
        let mut pcm = Vec::new();
        for i in 1..=90u16 {
            pcm.extend_from_slice(&i.to_le_bytes());
        }
        for binary in [
            vec![0x89, 0x50, 0, 0, 1, 0],
            vec![0x80; 512],
            pcm,
            b"\x01not text".to_vec(),
            vec![0xff, 0xfe, 0, 0],
        ] {
            assert!(matches!(decode(&binary), Err(SkipReason::Binary)));
        }
        let mut sparse = vec![b'a'; 99];
        sparse.push(0xff);
        let (decoded, _, count) = decode(&sparse).unwrap();
        assert_eq!(count, 1);
        assert_eq!(decoded.encode_utf16().count(), 100);
        sparse[0] = 0xff;
        assert!(matches!(decode(&sparse), Err(SkipReason::Binary)));
    }
    #[test]
    fn group_reference_truncation_exact_utf16_surrogate_boundary_and_marker() {
        let (small, omitted) = truncate("short 😀");
        assert_eq!(small.as_str(), "short 😀");
        assert_eq!(omitted, 0);
        let (retained, omitted) = truncate(&"a".repeat(150_000));
        assert_eq!(omitted, 50_036);
        assert_eq!(retained.encode_utf16().count(), MAX_ATTACHMENT_TEXT_UNITS);
        assert!(retained.ends_with("[Truncated: 50036 more characters]"));
        for text in [
            "a".repeat(99_965) + "😀" + &"b".repeat(200),
            "a".repeat(MAX_ATTACHMENT_TEXT_UNITS - 10) + &"😀".repeat(2_000),
            "é".repeat(150_000),
        ] {
            let (retained, omitted) = truncate(&text);
            let marker = format!("\n\n[Truncated: {omitted} more characters]");
            let kept = retained.strip_suffix(&marker).unwrap();
            assert!(text.starts_with(kept));
            assert_eq!(
                text.encode_utf16().count() - kept.encode_utf16().count(),
                omitted
            );
            assert!(retained.encode_utf16().count() <= MAX_ATTACHMENT_TEXT_UNITS);
        }
    }
    #[test]
    fn group_reference_exact_picker_immutable_source_metadata_and_owner_scope() {
        let (mut state, group, _aid, bid) = synth_group();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("reference.txt");
        let other = dir.path().join("other.txt");
        let original = b"Literal @Alpha file reference\n";
        std::fs::write(&path, original).unwrap();
        std::fs::write(&other, b"unapproved").unwrap();
        let selected = [Selection::new(&path, "reference.txt", "text/plain")];
        let before = serde_json::to_vec(&state).unwrap();
        assert!(
            PreparedReferences::open_picker_selection(
                &state,
                group,
                &selected,
                std::slice::from_ref(&path),
                0,
                false
            )
            .is_err()
        );
        assert!(
            PreparedReferences::open_picker_selection(
                &state,
                group,
                &selected,
                std::slice::from_ref(&other),
                0,
                true
            )
            .is_err()
        );
        let batch = PreparedReferences::open_picker_selection(
            &state,
            group,
            &selected,
            std::slice::from_ref(&path),
            0,
            true,
        )
        .unwrap();
        assert_eq!(batch.group(), group);
        assert_eq!(batch.existing_count(), 0);
        assert!(batch.skipped().is_empty());
        assert_eq!(batch.added().len(), 1);
        let item = &batch.added()[0];
        assert_eq!(item.name(), "reference.txt");
        assert_eq!(item.declared_mime(), "text/plain");
        assert_eq!(item.source_bytes(), original.len());
        assert_eq!(item.source_sha256(), sha(original));
        assert_eq!(item.retained_sha256(), sha(original));
        assert_eq!(item.encoding(), Encoding::Utf8);
        assert_eq!(item.text().as_bytes(), original);
        assert_eq!(item.omitted_units(), 0);
        assert!(!item.text().contains("PRIVATE HISTORY"));
        std::fs::write(&path, b"replacement").unwrap();
        assert_eq!(item.text().as_bytes(), original);
        assert_eq!(serde_json::to_vec(&state).unwrap(), before);
        assert!(batch.matches_current(&state, 0));
        assert!(!batch.matches_current(&state, 1));
        state.remove_owned_member(group, bid).unwrap();
        state.add_owned_member(group, bid).unwrap();
        assert!(!batch.matches_current(&state, 0));
    }
    #[test]
    fn group_reference_file_caps_and_per_file_skip_reasons() {
        let (state, group, _, _) = synth_group();
        let dir = tempfile::tempdir().unwrap();
        let files = [
            ("good.txt", b"good".to_vec()),
            ("oversize.txt", vec![b'a'; MAX_ATTACHMENT_FILE_BYTES + 1]),
            ("empty.txt", b" \n".to_vec()),
            ("binary.txt", vec![0, 1, 2, 3]),
            ("invalid.txt", b"valid text".to_vec()),
            ("valid.json", b"{\"literal\":true}".to_vec()),
            ("missing.txt", vec![]),
            ("another.txt", b"extra".to_vec()),
            ("cap.txt", vec![]),
        ];
        let paths: Vec<_> = files
            .iter()
            .map(|(name, _)| dir.path().join(name))
            .collect();
        for (i, (_, bytes)) in files.iter().enumerate() {
            if !matches!(i, 6 | 8) {
                std::fs::write(&paths[i], bytes).unwrap();
            }
        }
        let selected: Vec<_> = paths
            .iter()
            .enumerate()
            .map(|(i, p)| {
                Selection::new(
                    p,
                    files[i].0,
                    if i == 4 {
                        "application/octet-stream"
                    } else if i == 5 {
                        "application/json"
                    } else {
                        "text/plain"
                    },
                )
            })
            .collect();
        let batch =
            PreparedReferences::open_picker_selection(&state, group, &selected, &paths, 0, true)
                .unwrap();
        assert_eq!(batch.added().len(), 3);
        assert_eq!(
            batch
                .skipped()
                .iter()
                .map(|s| (s.name(), s.reason()))
                .collect::<Vec<_>>(),
            vec![
                ("oversize.txt", SkipReason::TooLarge),
                ("empty.txt", SkipReason::Empty),
                ("binary.txt", SkipReason::Binary),
                ("invalid.txt", SkipReason::InvalidMetadata),
                ("missing.txt", SkipReason::ReadFailed),
                ("cap.txt", SkipReason::TooMany),
            ]
        );
        let at_cap =
            PreparedReferences::open_picker_selection(&state, group, &selected, &paths, 11, true)
                .unwrap();
        assert_eq!(at_cap.added().len(), 1);
        assert!(
            at_cap
                .skipped()
                .iter()
                .all(|s| s.reason() == SkipReason::TooMany)
        );
    }
    #[test]
    fn group_reference_owned_worker_scope_exact_remove_and_cancel() {
        let (state, group, _, _) = synth_group();
        let dir = tempfile::tempdir().unwrap();
        let paths = [dir.path().join("same-a.txt"), dir.path().join("same-b.txt")];
        for path in &paths {
            std::fs::write(path, "identical").unwrap();
        }
        let rows = [
            Selection::new(&paths[0], "same-a.txt", "text/plain"),
            Selection::new(&paths[1], "same-b.txt", "text/plain"),
        ];
        let scope = ReferenceScope::capture(&state, group).unwrap();
        let cancel = AtomicBool::new(true);
        assert!(matches!(
            PreparedReferences::open_picker_selection_with_scope(
                scope.clone(),
                &rows,
                &paths,
                0,
                true,
                &cancel
            ),
            Err(Error::Cancelled)
        ));
        cancel.store(false, Ordering::Release);
        let mut prepared = PreparedReferences::open_picker_selection_with_scope(
            scope, &rows, &paths, 0, true, &cancel,
        )
        .unwrap();
        let first = prepared.added()[0].id();
        let second = prepared.added()[1].id();
        assert_ne!(first, second);
        assert_eq!(
            prepared.added()[0].source_sha256(),
            prepared.added()[1].source_sha256()
        );
        assert!(prepared.remove(first));
        assert!(!prepared.remove(first));
        assert_eq!(prepared.added()[0].id(), second);
        assert!(prepared.matches_current(&state, 0));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn group_reference_pinned_path_refuses_symlink_ancestor_and_non_file() {
        let (state, group, _, _) = synth_group();
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real");
        std::fs::create_dir(&real).unwrap();
        let file = real.join("text.txt");
        std::fs::write(&file, b"text").unwrap();
        let leaf = dir.path().join("leaf.txt");
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&file, &leaf).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let paths = [leaf, link.join("text.txt"), real];
        let selected: Vec<_> = paths
            .iter()
            .map(|p| Selection::new(p, p.file_name().unwrap().to_str().unwrap(), "text/plain"))
            .collect();
        let batch =
            PreparedReferences::open_picker_selection(&state, group, &selected, &paths, 0, true)
                .unwrap();
        assert!(batch.added().is_empty());
        assert!(
            batch
                .skipped()
                .iter()
                .all(|s| s.reason() == SkipReason::ReadFailed)
        );
    }
}
