//! Explicit user-reviewed text forwarding from an actual owning group row.
//! No private history context, attachment upload, mention parsing, provider
//! request, automatic relay, or resumption after a crash occurs here.
use crate::{
    Account, Delivery, Error, Id, MAX_TEXT, MemberEpoch, Message, Provider, Result, Role, Room,
    Snapshot, Store,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_FORWARD_RECORDS: usize = 5000;

/// A deletion observed after approval but before durable claim invalidates
/// that exact queued forward. Preserve local provenance and require explicit
/// cancellation, never silently dispatch or remove the approved text.
pub(crate) fn require_undeleted_forward(state: &Snapshot, room: &Room, turn: Id) -> Result<()> {
    let Some(p) = room.forward_provenance.iter().find(|p| p.turn == turn) else {
        return Ok(());
    };
    let deleted = if room.projection_provenance.contains_key(&p.source_message) {
        // Exact historical projection route, including workspace.
        state
            .dot_group_message_deleted_at(room.id, p.source_message)
            .is_some()
    } else {
        // Legacy projection without route provenance: only the current
        // original author and exact remote ID can match.
        p.source_remote_id.as_deref().is_some_and(|remote| {
            state
                .dot_message_deleted_at(p.source_member, remote)
                .is_some()
        })
    };
    if deleted {
        return Err(Error::Conflict);
    }
    Ok(())
}

/// Durable local-only provenance. Local IDs, membership epochs and digests
/// never enter the outgoing prompt. Source content can be updated by a later
/// observation; the exact forwarded text remains in the user message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ForwardProvenance {
    pub source_message: Id,
    pub source_member: Id,
    pub source_epoch: Id,
    pub source_remote_id: Option<String>,
    pub source_name: String,
    pub source_text_sha256: String,
    pub target_member: Id,
    pub target_epoch: Id,
    pub target_name: String,
    pub user_message: Id,
    pub turn: Id,
    pub prompt_sha256: String,
}

/// Session-only immutable draft; deliberately not Clone or Serialize. Review
/// exact recipient, author and full outbound text before consuming it.
#[derive(PartialEq, Eq)]
pub struct ForwardDraft {
    room: Id,
    source: Message,
    author: Account,
    source_epoch: MemberEpoch,
    target: Account,
    target_epoch: MemberEpoch,
    prompt: String,
}
impl ForwardDraft {
    pub fn prepare(state: &Snapshot, room_id: Id, source: Id, target: Id) -> Result<Self> {
        let room = state
            .rooms
            .iter()
            .find(|r| r.id == room_id)
            .ok_or(Error::NotFound)?;
        if room.active.is_some() || !room.queue.is_empty() {
            return Err(Error::Conflict);
        }
        let mut found = room.messages.iter().filter(|m| m.id == source);
        let source = found.next().ok_or(Error::NotFound)?.clone();
        if found.next().is_some()
            || source.role != Role::Assistant
            || source.delivery != Delivery::Accepted
            || source.text.trim().is_empty()
            || (source.text == "[Attachment only]" && !source.dot_attachments.is_empty())
            || source.text == crate::dot_observation::NON_FILE_ATTACHMENT_NOTICE
        {
            return Err(Error::Conflict);
        }
        let author_id = source.member.ok_or(Error::Conflict)?;
        if author_id == target {
            return Err(Error::Conflict);
        }
        let author = state
            .active_account(author_id, crate::active_route::RouteUse::Group(room_id))?
            .account()
            .clone();
        let target = state
            .active_account(target, crate::active_route::RouteUse::Group(room_id))?
            .account()
            .clone();
        if !target.provider.supported()
            || (target.provider.asynchronous() && target.provider != Provider::Dot)
        {
            return Err(Error::Unsupported);
        }
        if target.provider == Provider::Dot
            && (target
                .remote_profile
                .as_deref()
                .is_none_or(|s| !crate::dot::valid_id(s))
                || target
                    .remote_room
                    .as_deref()
                    .is_none_or(|s| !crate::dot::valid_id(s)))
        {
            return Err(Error::Invalid("select exact Dot profile and room"));
        }
        let source_epoch = room.member_epoch(author_id)?;
        if author.provider == Provider::Dot {
            // Dot group rows are projections of an accepted canonical assistant
            // observation. Require the exact provider row, never use a private
            // row as the selection or infer a reply from a user ACK.
            let remote = source
                .remote_id
                .as_deref()
                .filter(|r| crate::dot::valid_id(r))
                .ok_or(Error::Conflict)?;
            if state.dot_message_deleted_at(author_id, remote).is_some()
                || state
                    .dot_group_message_deleted_at(room_id, source.id)
                    .is_some()
            {
                return Err(Error::Conflict);
            }
            let mut canonical = state
                .messages(author_id)
                .iter()
                .filter(|m| m.remote_id.as_deref() == Some(remote));
            let observed = canonical.next().ok_or(Error::Conflict)?;
            // A stamped projection identifies one historical membership
            // and one canonical source row. Even if the same Dot rejoins
            // with the same remote ID/content, never re-review a prior
            // epoch as a new author. Legacy no-stamp behavior is unchanged.
            if room
                .projection_provenance
                .get(&source.id)
                .is_some_and(|stamp| {
                    !stamp.matches(&author, source_epoch) || !stamp.matches_source(observed)
                })
            {
                return Err(Error::Conflict);
            }
            if canonical.next().is_some()
                || observed.role != Role::Assistant
                || observed.delivery != Delivery::Accepted
                || observed.member.is_some()
                || observed.text != source.text
                || observed.created_at_ms != source.created_at_ms
                || observed.dot_attachments != source.dot_attachments
            {
                return Err(Error::Conflict);
            }
        }
        let target_epoch = room.member_epoch(target.id)?;
        let prefix = forward_prefix(&author.name);
        if prefix
            .len()
            .checked_add(source.text.len())
            .is_none_or(|n| n > MAX_TEXT)
        {
            return Err(Error::Limit);
        }
        let prompt = format!("{prefix}{}", source.text);
        Ok(Self {
            room: room_id,
            source,
            author,
            source_epoch,
            target,
            target_epoch,
            prompt,
        })
    }
    pub fn room(&self) -> Id {
        self.room
    }
    pub fn source(&self) -> &Message {
        &self.source
    }
    pub fn author(&self) -> &Account {
        &self.author
    }
    pub fn target(&self) -> &Account {
        &self.target
    }
    pub fn prompt(&self) -> &str {
        &self.prompt
    }
}
fn forward_prefix(name: &str) -> String {
    format!("User explicitly forwards this group message from {name}:\n\n")
}
fn sha(s: &str) -> String {
    ring::digest::digest(&ring::digest::SHA256, s.as_bytes())
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn valid_sha(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
fn valid_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 100 && !s.chars().any(char::is_control)
}
fn pending(state: &Snapshot, id: Id) -> bool {
    let in_flight = |m: &Message| matches!(m.delivery, Delivery::Pending | Delivery::Sending);
    crate::room_dispatch_fence::active_wire_claim(state, id)
        || state.messages(id).iter().any(in_flight)
        || state
            .saved_sessions
            .values()
            .any(|c| c.account == id && c.messages.iter().any(in_flight))
        || state
            .schedules
            .iter()
            .any(|s| s.target.id == id && s.pending())
}
impl Store {
    /// Consume a reviewed draft, revalidate both continuous ownership epochs
    /// and full account settings/source row, then durably admit exactly one
    /// explicit turn. Caller dispatches separately after a successful return.
    /// `blocked` includes current room/member worker leases (even after Stop).
    pub fn queue_group_forward(
        &self,
        state: &mut Snapshot,
        draft: ForwardDraft,
        explicit_confirm: bool,
        blocked: &BTreeSet<Id>,
    ) -> Result<ForwardProvenance> {
        if !explicit_confirm
            || blocked.contains(&draft.room)
            || blocked.contains(&draft.author.id)
            || blocked.contains(&draft.target.id)
        {
            return Err(Error::Conflict);
        }
        let current = ForwardDraft::prepare(state, draft.room, draft.source.id, draft.target.id)?;
        if current != draft || pending(state, draft.author.id) || pending(state, draft.target.id) {
            return Err(Error::Conflict);
        }
        let mut next = state.clone();
        let room = next
            .rooms
            .iter_mut()
            .find(|r| r.id == draft.room)
            .ok_or(Error::NotFound)?;
        if room.forward_provenance.len() >= MAX_FORWARD_RECORDS {
            return Err(Error::Limit);
        }
        room.submit(draft.prompt.clone(), &[draft.target.id])?;
        let user = room.messages.last().ok_or(Error::Conflict)?;
        let turn = room.queue.front().ok_or(Error::Conflict)?;
        if room.queue.len() != 1
            || turn.member != draft.target.id
            || turn.prompt != draft.prompt
            || turn.invoked_by.is_some()
            || turn.depth != 0
        {
            return Err(Error::Conflict);
        }
        let record = ForwardProvenance {
            source_message: draft.source.id,
            source_member: draft.author.id,
            source_epoch: draft.source_epoch.id,
            source_remote_id: draft.source.remote_id.clone(),
            source_name: draft.author.name.clone(),
            source_text_sha256: sha(&draft.source.text),
            target_member: draft.target.id,
            target_epoch: draft.target_epoch.id,
            target_name: draft.target.name.clone(),
            user_message: user.id,
            turn: turn.id,
            prompt_sha256: sha(&draft.prompt),
        };
        room.forward_provenance.push(record.clone());
        self.save(&next)?;
        *state = next;
        Ok(record)
    }
}

/// Called by Room::validate. Historical membership epochs and author names
/// remain evidence after leave/rejoin; do not require current membership or
/// unchanged source text. The exact transmitted prompt and user row remain
/// bound to the record even if the observed source text is updated later.
pub(crate) fn validate_room(room: &Room, known: &BTreeSet<Id>) -> Result<()> {
    if room.forward_provenance.len() > MAX_FORWARD_RECORDS {
        return Err(Error::Limit);
    }
    if room.forward_provenance.is_empty() {
        return Ok(());
    }
    let messages: BTreeMap<_, _> = room
        .messages
        .iter()
        .enumerate()
        .map(|(i, m)| (m.id, (i, m)))
        .collect();
    let mut turns = BTreeSet::new();
    let mut user_messages = BTreeSet::new();
    for p in &room.forward_provenance {
        if [
            p.source_message,
            p.source_member,
            p.source_epoch,
            p.target_member,
            p.target_epoch,
            p.user_message,
            p.turn,
        ]
        .iter()
        .any(Id::is_nil)
            || p.source_member == p.target_member
            || p.source_message == p.user_message
            || p.turn == p.user_message
            || p.turn == p.source_message
            || p.source_epoch == p.target_epoch
            || !known.contains(&p.source_member)
            || !known.contains(&p.target_member)
            || !valid_name(&p.source_name)
            || !valid_name(&p.target_name)
            || !valid_sha(&p.source_text_sha256)
            || !valid_sha(&p.prompt_sha256)
            || p.source_remote_id
                .as_deref()
                .is_some_and(|s| !crate::dot::valid_id(s))
            || !turns.insert(p.turn)
            || !user_messages.insert(p.user_message)
        {
            return Err(Error::Conflict);
        }
        let (source_index, source) = messages.get(&p.source_message).ok_or(Error::Conflict)?;
        let (user_index, user) = messages.get(&p.user_message).ok_or(Error::Conflict)?;
        if source_index >= user_index
            || source.role != Role::Assistant
            || source.delivery != Delivery::Accepted
            || source.member != Some(p.source_member)
            || source.remote_id != p.source_remote_id
            || user.role != Role::User
            || user.member.is_some()
            || user.delivery != Delivery::Accepted
            || user.remote_id.is_some()
            || user.image.is_some()
            || user.dot_file_upload.is_some()
            || user.dot_image_approval.is_some()
            || user.dot_reply_send.is_some()
            || !user.dot_attachments.is_empty()
            || sha(&user.text) != p.prompt_sha256
        {
            return Err(Error::Conflict);
        }
        let prefix = forward_prefix(&p.source_name);
        let forwarded = user.text.strip_prefix(&prefix).ok_or(Error::Conflict)?;
        if forwarded.trim().is_empty() || sha(forwarded) != p.source_text_sha256 {
            return Err(Error::Conflict);
        }
        for turn in room
            .queue
            .iter()
            .chain(room.active.iter())
            .filter(|t| t.id == p.turn)
        {
            if turn.member != p.target_member
                || turn.depth != 0
                || turn.invoked_by.is_some()
                || turn.prompt != user.text
            {
                return Err(Error::Conflict);
            }
            if room.queue.len() + usize::from(room.active.is_some()) != 1
                || room.member_epoch(p.target_member)?.id != p.target_epoch
                || room.member_epoch(p.source_member)?.id != p.source_epoch
            {
                return Err(Error::Conflict);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "room_forward_tests.rs"]
mod tests;
