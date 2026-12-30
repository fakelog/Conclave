//! One explicitly reviewed, read-only check of a currently retained Dot question.
//! Independent wire facts: Beeper chatgpt-dots a0b5a40f, interactions.go:27-68,
//! 82-111 and confirmations.go:416-479. No answer, post, tool approval, history
//! merge, automatic polling, raw reply identifiers or durable result.
use crate::{
    Account, Adapter, Credentials, Error, Id, Message, Provider, Result, Role, Snapshot,
    active_route::RouteUse,
    dot::valid_id,
    dot_option_picker::{ObservedSelection, PassiveOptionPicker, current_direct_picker},
    dot_room_proof::DotRoomProof,
};
use serde_json::Value;
use std::{
    collections::BTreeSet,
    sync::atomic::{AtomicBool, Ordering},
};
use zeroize::Zeroizing;

pub(crate) const MAX_REPLY_PAGES: usize = 8;

/// Cheap local affordance only. Every review reacquires the exact current
/// active Direct owner and current native verified row.
pub fn option_inspect_candidate(account: &Account, row: &Message) -> bool {
    let Some(room) = account.remote_room.as_deref().filter(|r| valid_id(r)) else {
        return false;
    };
    account.provider == Provider::Dot
        && account.remote_profile.as_deref().is_some_and(valid_id)
        && account.dot_account_id.as_deref().is_some_and(valid_id)
        && row.role == Role::Assistant
        && !row.id.is_nil()
        && row.member.is_none()
        && crate::dot_reply_send::text_target(row)
        && crate::dot_observation::verified_created_at_ns(row, room).is_some()
        && row.dot_observation.as_ref().is_some_and(|m| {
            m.validate().is_ok()
                && !m.option_picker_only
                && m.elicitation.is_none()
                && !matches!(
                    m.reply,
                    Some(crate::dot_reply::ReplyObservation::Unresolved)
                )
                && matches!(
                    m.option_picker,
                    Some(PassiveOptionPicker::Observed {
                        selection: ObservedSelection::NoSelectionObserved,
                        ..
                    })
                )
        })
}
#[derive(PartialEq, Eq)]
struct Pin {
    account: Account,
    row: Message,
    lifecycle: Option<Id>,
    generation: Id,
    credential_hash: [u8; 32],
}
fn secret_hash(s: &str) -> [u8; 32] {
    ring::digest::digest(&ring::digest::SHA256, s.as_bytes())
        .as_ref()
        .try_into()
        .expect("SHA256")
}
impl Pin {
    fn capture(state: &Snapshot, credentials: &Credentials, account: Id, row: Id) -> Result<Self> {
        let a = state.active_account(account, RouteUse::Direct)?.account();
        let picker = current_direct_picker(state, account, row).ok_or(Error::Conflict)?;
        let m = state
            .messages(account)
            .iter()
            .find(|m| m.id == row)
            .ok_or(Error::NotFound)?;
        if !option_inspect_candidate(a, m)
            || !matches!(
                picker,
                PassiveOptionPicker::Observed {
                    selection: ObservedSelection::NoSelectionObserved,
                    ..
                }
            )
        {
            return Err(Error::Conflict);
        }
        let secret = credentials.get(account).ok_or(Error::MissingCredential)?;
        crate::dot_room_proof::check_account_hint(a, &secret)?;
        Ok(Self {
            account: a.clone(),
            row: m.clone(),
            lifecycle: state.account_lifecycle_revision(account)?,
            generation: credentials.generation(account).ok_or(Error::Conflict)?,
            credential_hash: secret_hash(&secret),
        })
    }
    fn current(&self, s: &Snapshot, c: &Credentials) -> bool {
        Self::capture(s, c, self.account.id, self.row.id).is_ok_and(|p| p == *self)
    }
}
/// Session-only review; neither a reusable request nor an authority to send.
pub struct OptionInspectReview {
    nonce: Id,
    pin: Pin,
}
impl OptionInspectReview {
    pub fn prepare(s: &Snapshot, c: &Credentials, account: Id, row: Id) -> Result<Self> {
        Ok(Self {
            nonce: Id::new_v4(),
            pin: Pin::capture(s, c, account, row)?,
        })
    }
    pub fn id(&self) -> Id {
        self.nonce
    }
    pub fn account_id(&self) -> Id {
        self.pin.account.id
    }
    pub fn message_id(&self) -> Id {
        self.pin.row.id
    }
    pub fn matches_current(&self, s: &Snapshot, c: &Credentials) -> bool {
        self.pin.current(s, c)
    }
    pub fn confirm(
        self,
        s: &Snapshot,
        c: &Credentials,
        expected: Id,
        explicit: bool,
    ) -> Result<ConfirmedOptionInspect> {
        if !explicit || expected != self.nonce || !self.pin.current(s, c) {
            return Err(Error::Conflict);
        }
        Ok(ConfirmedOptionInspect { pin: self.pin })
    }
}
pub struct ConfirmedOptionInspect {
    pin: Pin,
}
impl ConfirmedOptionInspect {
    pub fn into_worker(self, s: &Snapshot, c: &Credentials) -> Result<OptionInspectWorker> {
        if !self.pin.current(s, c) {
            return Err(Error::Conflict);
        }
        let secret = c.get(self.pin.account.id).ok_or(Error::MissingCredential)?;
        if secret_hash(&secret) != self.pin.credential_hash {
            return Err(Error::Conflict);
        }
        Ok(OptionInspectWorker {
            pin: self.pin,
            secret,
        })
    }
}
pub struct OptionInspectWorker {
    pin: Pin,
    secret: Zeroizing<String>,
}
impl OptionInspectWorker {
    /// Caller registers and cancels its exact lease on every route, row,
    /// credential or view change; returned observation must be revalidated.
    pub fn read(self, cancel: &AtomicBool) -> Result<OptionInspectObservation> {
        let guard = || {
            if cancel.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            if secret_hash(&self.secret) != self.pin.credential_hash {
                return Err(Error::Conflict);
            }
            crate::dot_room_proof::check_account_hint(&self.pin.account, &self.secret)
        };
        guard()?;
        let adapter = Adapter::for_account(&self.pin.account)?;
        let status = crate::dot::read_option_question(
            &adapter,
            &self.pin.account,
            &self.secret,
            &self.pin.row,
            cancel,
            &guard,
        )?;
        guard()?;
        Ok(OptionInspectObservation {
            pin: self.pin,
            status,
        })
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuestionObservation {
    SelectionObserved,
    NoSelectionObservedInCheckedReplies,
    Closed,
}
impl QuestionObservation {
    pub fn label(self) -> &'static str {
        match self {
            Self::SelectionObserved => "Selection observed",
            Self::NoSelectionObservedInCheckedReplies => "No selection observed in checked replies",
            Self::Closed => "Closed (observed on card)",
        }
    }
}
/// Only a coarse status, never any reply body, chosen label, raw reply ID,
/// cursor or remote root. Error/incomplete is displayed as unavailable.
pub struct OptionInspectObservation {
    pin: Pin,
    status: QuestionObservation,
}
impl OptionInspectObservation {
    pub fn account_id(&self) -> Id {
        self.pin.account.id
    }
    pub fn message_id(&self) -> Id {
        self.pin.row.id
    }
    pub fn matches_current(&self, s: &Snapshot, c: &Credentials) -> bool {
        self.pin.current(s, c)
    }
    pub fn status(&self) -> QuestionObservation {
        self.status
    }
}

fn native_id(v: &Value) -> Result<&str> {
    let id = v
        .get("id")
        .and_then(Value::as_str)
        .filter(|r| valid_id(r))
        .ok_or(Error::Protocol)?;
    if v.get("message_id")
        .is_some_and(|alias| alias.as_str() != Some(id))
    {
        return Err(Error::Conflict);
    }
    Ok(id)
}
fn optional_root(v: &Value) -> Result<Option<&str>> {
    if v.get("replyRootMessageId").is_some() {
        return Err(Error::Protocol);
    }
    match v.get("reply_root_message_id") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s.is_empty() => Ok(None),
        Some(Value::String(s)) if valid_id(s) => Ok(Some(s)),
        _ => Err(Error::Protocol),
    }
}
fn no_attachments_or_elicitation(raw: &Value) -> Result<&str> {
    let content = raw
        .get("content")
        .and_then(Value::as_object)
        .ok_or(Error::Protocol)?;
    if content
        .keys()
        .any(|key| !matches!(key.as_str(), "text" | "attachments" | "elicitation"))
        || content.get("elicitation").is_some()
        || content
            .get("attachments")
            .is_some_and(|v| !v.is_null() && !v.as_array().is_some_and(Vec::is_empty))
    {
        return Err(Error::Conflict);
    }
    let text = content
        .get("text")
        .and_then(Value::as_str)
        .filter(|t| !t.trim().is_empty() && t.len() <= crate::MAX_TEXT)
        .ok_or(Error::Protocol)?;
    if raw.get("text").is_some_and(|v| v.as_str() != Some(text)) {
        return Err(Error::Conflict);
    }
    Ok(text)
}
fn scope(v: &Value, room: &str, workspace: &str) -> Result<()> {
    if v.get("roomId").is_some()
        || v.get("accountId").is_some()
        || v.get("room_id").is_some_and(|r| r.as_str() != Some(room))
        || v.get("account_id")
            .is_some_and(|r| r.as_str() != Some(workspace))
    {
        return Err(Error::Conflict);
    }
    Ok(())
}
fn native_date(raw: &Value) -> Result<u64> {
    use time::{OffsetDateTime, format_description::well_known::Rfc3339};
    raw.get("created_at")
        .and_then(Value::as_str)
        .and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok())
        .and_then(|t| u64::try_from(t.unix_timestamp_nanos()).ok())
        .filter(|ns| *ns >= 1_000_000)
        .ok_or(Error::Protocol)
}
#[derive(PartialEq, Eq)]
pub(crate) struct FreshQuestion {
    root: String,
    labels: Vec<String>,
    selected: ObservedSelection,
    created: u64,
    revision: Option<u64>,
}
impl FreshQuestion {
    pub(crate) fn terminal(&self) -> Option<QuestionObservation> {
        match self.selected {
            ObservedSelection::Answered { .. } => Some(QuestionObservation::SelectionObserved),
            ObservedSelection::Closed => Some(QuestionObservation::Closed),
            ObservedSelection::NoSelectionObserved => None,
        }
    }
    pub(crate) fn root(&self) -> &str {
        &self.root
    }
}
pub(crate) fn fresh_question(
    raw: &Value,
    fresh: &Message,
    local: &Message,
    proof: &DotRoomProof,
    workspace: &str,
) -> Result<FreshQuestion> {
    scope(raw, proof.room(), workspace)?;
    let question = native_id(raw)?;
    let text = no_attachments_or_elicitation(raw)?;
    let created = native_date(raw)?;
    let revision = crate::dot_observation::message_revision(fresh);
    let original_revision = crate::dot_observation::message_revision(local);
    if crate::dot_tombstone::has_deletion_marker(raw)
        || proof.role_for_message(raw)? != Role::Assistant
        || fresh.role != Role::Assistant
        || local.remote_id.as_deref() != Some(question)
        || fresh.remote_id != local.remote_id
        || text != local.text
        || fresh.text != local.text
        || !crate::dot_reply_send::text_target(fresh)
        || crate::dot_observation::verified_created_at_ns(local, proof.room()) != Some(created)
        || crate::dot_observation::verified_created_at_ns(fresh, proof.room()) != Some(created)
        || original_revision.is_some_and(|r| revision.is_none_or(|n| n < r))
    {
        return Err(Error::Conflict);
    }
    let PassiveOptionPicker::Observed { labels, selection } =
        crate::dot_option_picker::parse(raw).ok_or(Error::Conflict)?
    else {
        return Err(Error::Conflict);
    };
    let Some(PassiveOptionPicker::Observed {
        labels: old,
        selection: ObservedSelection::NoSelectionObserved,
    }) = local
        .dot_observation
        .as_ref()
        .and_then(|m| m.option_picker.as_ref())
    else {
        return Err(Error::Conflict);
    };
    if &labels != old
        || fresh.dot_observation.as_ref().is_none_or(|m| {
            m.option_picker_only
                || m.elicitation.is_some()
                || matches!(
                    m.reply,
                    Some(crate::dot_reply::ReplyObservation::Unresolved)
                )
                || m.reply.as_ref()
                    != local
                        .dot_observation
                        .as_ref()
                        .and_then(|o| o.reply.as_ref())
        })
    {
        return Err(Error::Conflict);
    }
    // A native root is a scoped query selector only. No local guesses,
    // root-only reply inference or unrelated room fallback.
    let root = optional_root(raw)?.unwrap_or(question).to_owned();
    Ok(FreshQuestion {
        root,
        labels,
        selected: selection,
        created,
        revision,
    })
}

/// All reply pages are consumed before making even a positive observation.
/// No server ordering or last-answer semantics are inferred.
#[derive(Default)]
pub(crate) struct ReplyScan {
    pages: usize,
    seen_ids: BTreeSet<String>,
    seen_cursors: BTreeSet<String>,
    matched: Option<usize>,
    complete: bool,
}
impl ReplyScan {
    pub(crate) fn page(
        &mut self,
        doc: &Value,
        proof: &DotRoomProof,
        workspace: &str,
        question_id: &str,
        question: &FreshQuestion,
    ) -> Result<Option<String>> {
        if self.complete || self.pages >= MAX_REPLY_PAGES || question.terminal().is_some() {
            return Err(Error::Limit);
        }
        self.pages += 1;
        scope(doc, proof.room(), workspace)?;
        if doc.get("data").is_some() {
            return Err(Error::Protocol);
        }
        if let Some(reported) = optional_root(doc)?
            && reported != question.root
        {
            return Err(Error::Conflict);
        }
        let items = doc
            .get("items")
            .and_then(Value::as_array)
            .ok_or(Error::Protocol)?;
        if items.len() > crate::dot::MAX_PAGE {
            return Err(Error::Limit);
        }
        for raw in items {
            scope(raw, proof.room(), workspace)?;
            let id = native_id(raw)?;
            if id == question_id || !self.seen_ids.insert(id.to_owned()) {
                return Err(Error::Conflict);
            }
            // Tombstones do not prove a current valid reply. Fail closed on
            // ambiguous deletion pages rather than infer no selection.
            if crate::dot_tombstone::has_deletion_marker(raw) {
                return Err(Error::Conflict);
            }
            if optional_root(raw)? != Some(question.root.as_str()) {
                return Err(Error::Conflict);
            }
            let role = proof.role_for_message(raw)?;
            let created = native_date(raw)?;
            let target = match raw.get("reply_to") {
                None | Some(Value::Null) => None,
                Some(relation) => {
                    let fields = relation.as_object().ok_or(Error::Protocol)?;
                    if fields
                        .keys()
                        .any(|k| !matches!(k.as_str(), "message_id" | "room_id"))
                        || fields
                            .get("room_id")
                            .is_some_and(|r| r.as_str() != Some(proof.room()))
                    {
                        return Err(Error::Protocol);
                    }
                    Some(
                        fields
                            .get("message_id")
                            .and_then(Value::as_str)
                            .filter(|id| valid_id(id))
                            .ok_or(Error::Protocol)?,
                    )
                }
            };
            let metadata = match raw.get("message_metadata") {
                None | Some(Value::Null) => None,
                Some(v) => Some(v.as_object().ok_or(Error::Protocol)?),
            };
            let picker = metadata.and_then(|m| m.get("option_picker"));
            if target != Some(question_id) {
                if target.is_none() && picker.is_some_and(|p| p.get("selection").is_some()) {
                    return Err(Error::Conflict);
                }
                continue;
            }
            let Some(picker) = picker else {
                continue;
            };
            // A card from the assistant is not a human selection. A
            // selection-shaped nonhuman row is contradictory evidence.
            if role != Role::User {
                if picker.get("selection").is_some() {
                    return Err(Error::Conflict);
                }
                continue;
            }
            let fields = picker.as_object().ok_or(Error::Protocol)?;
            if fields.len() != 1 || created <= question.created {
                return Err(Error::Conflict);
            }
            let index = fields
                .get("selection")
                .and_then(Value::as_u64)
                .and_then(|n| usize::try_from(n).ok())
                .ok_or(Error::Protocol)?;
            if question.labels.get(index).map(String::as_str)
                != Some(no_attachments_or_elicitation(raw)?)
                || self.matched.is_some()
            {
                return Err(Error::Conflict);
            }
            self.matched = Some(index);
        }
        let more = doc
            .get("has_more")
            .map(|v| v.as_bool().ok_or(Error::Protocol))
            .transpose()?;
        let before = match doc.get("prev_cursor") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) if s.is_empty() => None,
            Some(Value::String(s)) if s.len() <= 2048 && !s.chars().any(char::is_control) => {
                Some(s.clone())
            }
            _ => return Err(Error::Protocol),
        };
        if let Some(cursor) = before.as_ref() {
            if items.is_empty()
                || more == Some(false)
                || self.pages >= MAX_REPLY_PAGES
                || !self.seen_cursors.insert(cursor.clone())
            {
                return Err(Error::Limit);
            }
        } else {
            if more == Some(true) || (doc.get("prev_cursor").is_none() && more != Some(false)) {
                return Err(Error::Protocol);
            }
            self.complete = true;
        }
        Ok(before)
    }
    pub(crate) fn finish(self) -> Result<QuestionObservation> {
        if !self.complete {
            return Err(Error::Conflict);
        }
        Ok(if self.matched.is_some() {
            QuestionObservation::SelectionObserved
        } else {
            QuestionObservation::NoSelectionObservedInCheckedReplies
        })
    }
}
