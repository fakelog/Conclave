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
    pub(crate) fn transport_target(&self) -> (&Account, &Message) {
        (&self.pin.account, &self.pin.row)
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
/// Synthetic desktop event/lease tests exercise the actual room, around
/// and reply parsers. This method is absent from default desktop builds;
/// even smoke builds require an exact synthetic account and loopback root.
#[cfg(feature = "desktop-smoke")]
impl OptionInspectWorker {
    #[doc(hidden)]
    pub fn read_for_desktop_fixture(
        self,
        root: url::Url,
        cancel: &AtomicBool,
    ) -> Result<OptionInspectObservation> {
        if self.secret.as_str() != "synthetic-option-inspect-token"
            || self.pin.account.dot_account_id.as_deref() != Some("fixture-option-workspace")
            || self.pin.account.remote_profile.as_deref() != Some("fixture-profile")
            || self.pin.account.remote_room.as_deref() != Some("fixture-room")
            || self.pin.account.proxy.is_some()
        {
            return Err(Error::Conflict);
        }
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
        let status = crate::dot::read_option_question_fixture(
            &adapter,
            &self.pin.account,
            &self.secret,
            &self.pin.row,
            cancel,
            &guard,
            root,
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
    pub(crate) fn matches_send_choice(&self, local: &Message, selected: u8, literal: &str) -> bool {
        self.selected == ObservedSelection::NoSelectionObserved
            && self.revision == crate::dot_observation::message_revision(local)
            && self.labels.get(usize::from(selected)).map(String::as_str) == Some(literal)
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        sync::Arc,
        thread,
        time::{Duration, Instant},
    };

    const WORKSPACE: &str = "fixture-option-workspace";
    const TOKEN: &str = "synthetic-option-inspect-token";
    const PROFILE: &str = "/backend-api/tbo/fixture-profile";
    const ROOM: &str = "/backend-api/messaging/rooms/fixture-room";
    const AROUND: &str =
        "/backend-api/messaging/rooms/fixture-room/messages?limit=32&around=question";
    const REPLIES: &str = "/backend-api/messaging/rooms/fixture-room/messages?limit=32&reply_root_message_id=thread-root";
    const BEFORE: &str = "/backend-api/messaging/rooms/fixture-room/messages?limit=32&reply_root_message_id=thread-root&before=opaque%2Fnext";
    fn profile() -> Value {
        json!({"id":"fixture-profile","display_name":"Fixture","messaging_room_id":"fixture-room","status":"active"})
    }
    fn room() -> Value {
        json!({"id":"fixture-room","type":"DM","app_source":"chatgpt:messaging","aeon_id":"fixture-profile","members":[{"account_user_id":"fixture-dot-member","aeon_id":"fixture-profile"},{"account_user_id":"fixture-human"}]})
    }
    fn card() -> Value {
        json!({"id":"question","room_id":"fixture-room","account_id":WORKSPACE,"account_user_id":"fixture-dot-member","created_at":"2026-01-01T00:00:03.000000001Z","updated_at":"2026-01-01T00:00:04Z","reply_root_message_id":"thread-root","content":{"text":"Choose a shade"},"message_metadata":{"option_picker":{"options":["Blue","Green"],"selected":null}}})
    }
    fn reply(id: &str, index: u64, text: &str) -> Value {
        json!({"id":id,"room_id":"fixture-room","account_id":WORKSPACE,"account_user_id":"fixture-human","created_at":"2026-01-01T00:00:05Z","reply_root_message_id":"thread-root","reply_to":{"message_id":"question"},"content":{"text":text},"message_metadata":{"option_picker":{"selection":index}}})
    }
    fn fixture() -> (Snapshot, Credentials, Account, Id) {
        let mut a =
            Account::new("Fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some("fixture-profile".into());
        a.remote_room = Some("fixture-room".into());
        a.dot_account_id = Some(WORKSPACE.into());
        let proof = crate::dot_room_proof::live_fixture(&a);
        let row = crate::dot::verified_live_message(&proof, &card()).unwrap();
        let id = row.id;
        let mut s = Snapshot::default();
        s.add_account(a.clone()).unwrap();
        s.append(a.id, row).unwrap();
        s.validate().unwrap();
        let mut c = Credentials::default();
        c.set(a.id, TOKEN.into()).unwrap();
        (s, c, a, id)
    }
    fn prepare(s: &Snapshot, c: &Credentials, a: Id, m: Id) -> OptionInspectWorker {
        let r = OptionInspectReview::prepare(s, c, a, m).unwrap();
        let nonce = r.id();
        r.confirm(s, c, nonce, true)
            .unwrap()
            .into_worker(s, c)
            .unwrap()
    }
    fn exact(
        s: &Snapshot,
        a: &Account,
        proof: &DotRoomProof,
        raw: &Value,
    ) -> Result<FreshQuestion> {
        let local = &s.messages(a.id)[0];
        let fresh = crate::dot::verified_live_message(proof, raw)?;
        fresh_question(raw, &fresh, local, proof, WORKSPACE)
    }
    #[test]
    fn explicit_review_no_credentials_or_row_aba() {
        let (mut s, mut c, a, id) = fixture();
        let baseline = serde_json::to_vec(&s).unwrap();
        assert!(option_inspect_candidate(&a, &s.messages(a.id)[0]));
        let r = OptionInspectReview::prepare(&s, &c, a.id, id).unwrap();
        let nonce = r.id();
        assert!(r.confirm(&s, &c, nonce, false).is_err());
        let r = OptionInspectReview::prepare(&s, &c, a.id, id).unwrap();
        assert!(r.confirm(&s, &c, Id::new_v4(), true).is_err());
        let r = OptionInspectReview::prepare(&s, &c, a.id, id).unwrap();
        let nonce = r.id();
        let approved = r.confirm(&s, &c, nonce, true).unwrap();
        c.set(a.id, "different-synthetic-token".into()).unwrap();
        c.set(a.id, TOKEN.into()).unwrap();
        assert!(approved.into_worker(&s, &c).is_err());
        assert_eq!(serde_json::to_vec(&s).unwrap(), baseline);
        let r = OptionInspectReview::prepare(&s, &c, a.id, id).unwrap();
        s.conversations.get_mut(&a.id).unwrap().messages[0].text = "Changed".into();
        assert!(!r.matches_current(&s, &c));
    }
    #[test]
    fn exact_card_rechecks_scope_root_actor_definition_revision_and_terminal() {
        let (s, _, a, _) = fixture();
        let proof = crate::dot_room_proof::live_fixture(&a);
        assert!(exact(&s, &a, &proof, &card()).unwrap().terminal().is_none());
        for n in [json!(0), json!(-1)] {
            let mut raw = card();
            raw["message_metadata"]["option_picker"]["selected"] = n.clone();
            assert_eq!(
                exact(&s, &a, &proof, &raw).unwrap().terminal(),
                Some(if n == json!(-1) {
                    QuestionObservation::Closed
                } else {
                    QuestionObservation::SelectionObserved
                })
            );
        }
        for (k, v) in [
            ("account_user_id", json!("fixture-human")),
            ("account_id", json!("foreign")),
            ("accountId", json!("foreign")),
            ("roomId", json!("foreign")),
            ("replyRootMessageId", json!("foreign")),
            ("room_id", json!("foreign")),
            ("reply_root_message_id", json!("changed-root")),
            ("reply_root_message_id", json!(false)),
            ("reply_root_message_id", json!("question")),
            ("created_at", json!("2026-01-01T00:00:01Z")),
            ("updated_at", json!("2026-01-01T00:00:01Z")),
            ("deleted_at", json!("2026-01-01T00:00:07Z")),
            ("content", json!({"text":"Changed question"})),
            (
                "content",
                json!({"text":"Choose a shade","elicitation":{"type":"tool"}}),
            ),
            (
                "content",
                json!({"text":"Choose a shade","elicitation":null}),
            ),
            (
                "message_metadata",
                json!({"option_picker":{"options":["Green","Blue"],"selected":null}}),
            ),
        ] {
            let mut raw = card();
            raw[k] = v;
            assert!(exact(&s, &a, &proof, &raw).is_err(), "accepted altered {k}");
        }
    }
    #[test]
    fn complete_reply_scan_rejects_conflict_scope_duplicates_and_incomplete() {
        let (s, _, a, _) = fixture();
        let proof = crate::dot_room_proof::live_fixture(&a);
        let q = exact(&s, &a, &proof, &card()).unwrap();
        let mut scan = ReplyScan::default();
        assert_eq!(
            scan.page(
                &json!({"items":[reply("answer",1,"Green")],"prev_cursor":"next"}),
                &proof,
                WORKSPACE,
                "question",
                &q
            )
            .unwrap()
            .as_deref(),
            Some("next")
        );
        assert!(
            scan.page(
                &json!({"items":[],"prev_cursor":null}),
                &proof,
                WORKSPACE,
                "question",
                &q
            )
            .is_ok()
        );
        assert_eq!(
            scan.finish().unwrap(),
            QuestionObservation::SelectionObserved
        );
        let mut scan = ReplyScan::default();
        let mut unrelated = reply("unrelated", 1, "Green");
        unrelated["reply_to"]["message_id"] = json!("different-question");
        assert!(
            scan.page(
                &json!({"items":[unrelated],"prev_cursor":null}),
                &proof,
                WORKSPACE,
                "question",
                &q
            )
            .is_ok()
        );
        assert_eq!(
            scan.finish().unwrap(),
            QuestionObservation::NoSelectionObservedInCheckedReplies
        );
        for (k, v) in [
            ("room_id", json!("alien")),
            ("account_id", json!("alien")),
            ("accountId", json!("alien")),
            ("roomId", json!("alien")),
            ("replyRootMessageId", json!("alien")),
            ("account_user_id", json!("fixture-dot-member")),
            ("created_at", json!("2026-01-01T00:00:01Z")),
            ("reply_root_message_id", json!("other-root")),
            ("reply_to", Value::Null),
            ("content", json!({"text":"Blue"})),
            ("deleted_at", json!("2026-01-01T00:00:07Z")),
            ("message_metadata", json!(false)),
            (
                "message_metadata",
                json!({"option_picker":{"selection":-1}}),
            ),
            ("message_metadata", json!({"option_picker":{"selection":8}})),
        ] {
            let mut raw = reply("answer", 1, "Green");
            raw[k] = v;
            assert!(
                ReplyScan::default()
                    .page(
                        &json!({"items":[raw],"prev_cursor":null}),
                        &proof,
                        WORKSPACE,
                        "question",
                        &q
                    )
                    .is_err(),
                "accepted altered {k}"
            );
        }
        for items in [
            vec![reply("a", 0, "Blue"), reply("b", 1, "Green")],
            vec![reply("a", 0, "Blue"), reply("b", 0, "Blue")],
            vec![reply("a", 0, "Blue"), reply("a", 0, "Blue")],
        ] {
            assert!(
                ReplyScan::default()
                    .page(
                        &json!({"items":items,"prev_cursor":null}),
                        &proof,
                        WORKSPACE,
                        "question",
                        &q
                    )
                    .is_err()
            );
        }
        let mut missing = ReplyScan::default();
        assert!(
            missing
                .page(&json!({"items":[]}), &proof, WORKSPACE, "question", &q)
                .is_err()
        );
        let mut scan = ReplyScan::default();
        assert!(
            scan.page(
                &json!({"items":[],"has_more":true}),
                &proof,
                WORKSPACE,
                "question",
                &q
            )
            .is_err()
        );
        let mut scan = ReplyScan::default();
        for i in 0..MAX_REPLY_PAGES {
            let mut ordinary = reply(&format!("row{i}"), 1, "Green");
            ordinary["reply_to"]["message_id"] = json!("not-target");
            let result = scan.page(
                &json!({"items":[ordinary],"prev_cursor":format!("cursor{i}")}),
                &proof,
                WORKSPACE,
                "question",
                &q,
            );
            assert_eq!(result.is_err(), i + 1 == MAX_REPLY_PAGES);
        }
        assert!(scan.finish().is_err());
    }
    fn server(
        steps: Vec<(&'static str, Value)>,
        cancel_at: Option<usize>,
        cancel: Arc<AtomicBool>,
    ) -> (url::Url, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = url::Url::parse(&format!(
            "http://{}/backend-api",
            listener.local_addr().unwrap()
        ))
        .unwrap();
        let worker = thread::spawn(move || {
            for (i, (expected, doc)) in steps.into_iter().enumerate() {
                let deadline = Instant::now() + Duration::from_secs(8);
                let mut stream = loop {
                    match listener.accept() {
                        Ok((s, _)) => break s,
                        Err(e)
                            if e.kind() == std::io::ErrorKind::WouldBlock
                                && Instant::now() < deadline =>
                        {
                            thread::sleep(Duration::from_millis(5))
                        }
                        Err(e) => panic!("fixture request absent: {e}"),
                    }
                };
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut reader = BufReader::new(&mut stream);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                assert_eq!(line.trim(), format!("GET {expected} HTTP/1.1"));
                let mut bearer = false;
                let mut workspace = false;
                let mut expected_workspace = false;
                loop {
                    line.clear();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" {
                        break;
                    }
                    let (header, value) = line.split_once(':').unwrap();
                    match header.to_ascii_lowercase().as_str() {
                        "authorization" => {
                            assert_eq!(value.trim(), format!("Bearer {TOKEN}"));
                            bearer = true;
                        }
                        "chatgpt-account-id" => {
                            assert_eq!(value.trim(), WORKSPACE);
                            workspace = true;
                        }
                        "x-openai-expected-account-id" => {
                            assert_eq!(value.trim(), WORKSPACE);
                            expected_workspace = true;
                        }
                        "content-length" => assert_eq!(value.trim(), "0"),
                        "cookie" => panic!("cookie sent"),
                        _ => {}
                    }
                }
                assert!(bearer && workspace && expected_workspace);
                if cancel_at == Some(i) {
                    cancel.store(true, Ordering::Release);
                }
                let body = serde_json::to_vec(&doc).unwrap();
                write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",body.len()).unwrap();
                stream.write_all(&body).unwrap();
            }
            thread::sleep(Duration::from_millis(60));
            assert!(listener.accept().is_err(), "unexpected follow-up request");
        });
        (url, worker)
    }
    fn run(
        s: &Snapshot,
        c: &Credentials,
        a: Id,
        id: Id,
        steps: Vec<(&'static str, Value)>,
        cancel_at: Option<usize>,
    ) -> Result<OptionInspectObservation> {
        let worker = prepare(s, c, a, id);
        let cancel = Arc::new(AtomicBool::new(false));
        let (root, server) = server(steps, cancel_at, cancel.clone());
        let guard = || {
            if cancel.load(Ordering::Acquire) {
                Err(Error::Cancelled)
            } else {
                Ok(())
            }
        };
        let adapter = Adapter::for_account(&worker.pin.account).unwrap();
        let status = crate::dot::read_option_question_fixture(
            &adapter,
            &worker.pin.account,
            &worker.secret,
            &worker.pin.row,
            &cancel,
            &guard,
            root,
        );
        server.join().unwrap();
        status.map(|status| OptionInspectObservation {
            pin: worker.pin,
            status,
        })
    }
    fn prefix() -> Vec<(&'static str, Value)> {
        vec![
            (PROFILE, profile()),
            (ROOM, room()),
            (AROUND, json!({"items":[card()]})),
        ]
    }
    #[test]
    fn option_inspect_loopback_exact_gets_bounded_pages_no_persistence() {
        let (s, c, a, id) = fixture();
        let before = serde_json::to_vec(&s).unwrap();
        let mut steps = prefix();
        steps.extend([
            (
                REPLIES,
                json!({"items":[reply("answer",1,"Green")],"prev_cursor":"opaque/next"}),
            ),
            (BEFORE, json!({"items":[],"prev_cursor":null})),
            (AROUND, json!({"items":[card()]})),
        ]);
        let result = run(&s, &c, a.id, id, steps, None).unwrap();
        assert_eq!(result.status(), QuestionObservation::SelectionObserved);
        assert!(result.matches_current(&s, &c));
        assert_eq!(serde_json::to_vec(&s).unwrap(), before);
        let mut steps = prefix();
        steps.extend([
            (REPLIES, json!({"items":[],"prev_cursor":""})),
            (AROUND, json!({"items":[card()]})),
        ]);
        assert_eq!(
            run(&s, &c, a.id, id, steps, None).unwrap().status(),
            QuestionObservation::NoSelectionObservedInCheckedReplies
        );
        let mut terminal = card();
        terminal["message_metadata"]["option_picker"]["selected"] = json!(-1);
        let steps = vec![
            (PROFILE, profile()),
            (ROOM, room()),
            (AROUND, json!({"items":[terminal]})),
        ];
        assert_eq!(
            run(&s, &c, a.id, id, steps, None).unwrap().status(),
            QuestionObservation::Closed
        );
    }
    #[test]
    fn option_inspect_loopback_cancel_and_stale_card_no_extra_get() {
        let (s, c, a, id) = fixture();
        let mut steps = prefix();
        steps.push((
            REPLIES,
            json!({"items":[reply("answer",1,"Green")],"prev_cursor":"next"}),
        ));
        assert!(matches!(
            run(&s, &c, a.id, id, steps, Some(3)),
            Err(Error::Cancelled)
        ));
        let mut changed = card();
        changed["content"]["text"] = json!("Other question");
        let mut steps = prefix();
        steps.extend([
            (
                REPLIES,
                json!({"items":[reply("answer",1,"Green")],"prev_cursor":null}),
            ),
            (AROUND, json!({"items":[changed]})),
        ]);
        assert!(run(&s, &c, a.id, id, steps, None).is_err());
    }
    #[cfg(feature = "desktop-smoke")]
    #[test]
    fn option_desktop_fixture_guards_exact_route_and_loopback_origin() {
        let (s, c, a, id) = fixture();
        let cancel = AtomicBool::new(false);
        let local = url::Url::parse("http://127.0.0.1:1/backend-api").unwrap();
        // None of these rejected URLs is contacted: the exact origin
        // guard returns Invalid before the first transport call.
        for root in [
            "https://invalid.invalid/backend-api",
            "http://localhost:1/backend-api",
            "http://127.0.0.1/backend-api",
            "http://127.0.0.1:1/",
            "http://127.0.0.1:1/backend-api/",
            "http://fixture:secret@127.0.0.1:1/backend-api",
            "http://127.0.0.1:1/backend-api?fixture=1",
            "http://127.0.0.1:1/backend-api#fixture",
        ] {
            assert!(matches!(
                prepare(&s, &c, a.id, id)
                    .read_for_desktop_fixture(url::Url::parse(root).unwrap(), &cancel),
                Err(Error::Invalid("local option inspection fixture endpoint"))
            ));
        }
        for change in 0..=5 {
            let mut worker = prepare(&s, &c, a.id, id);
            match change {
                0 => worker.secret = Zeroizing::new("wrong-fixture-token".into()),
                1 => worker.pin.account.dot_account_id = Some("other-workspace".into()),
                2 => worker.pin.account.remote_profile = Some("other-profile".into()),
                3 => worker.pin.account.remote_room = Some("other-room".into()),
                4 => worker.pin.account.proxy = Some("http://127.0.0.1:1".into()),
                _ => worker.pin.credential_hash = [0; 32],
            }
            assert!(matches!(
                worker.read_for_desktop_fixture(local.clone(), &cancel),
                Err(Error::Conflict)
            ));
        }
        cancel.store(true, Ordering::Release);
        assert!(matches!(
            prepare(&s, &c, a.id, id).read_for_desktop_fixture(local, &cancel),
            Err(Error::Cancelled)
        ));
    }

    #[cfg(feature = "desktop-smoke")]
    #[test]
    fn option_desktop_fixture_valid_worker_uses_actual_parser_and_cancel_guard() {
        let (s, c, a, id) = fixture();
        let before = serde_json::to_vec(&s).unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let mut steps = prefix();
        steps.extend([
            (
                REPLIES,
                json!({"items":[reply("answer",1,"Green")],"prev_cursor":"opaque/next"}),
            ),
            (BEFORE, json!({"items":[],"prev_cursor":null})),
            (AROUND, json!({"items":[card()]})),
        ]);
        let (root, worker) = server(steps, None, cancel.clone());
        let result = prepare(&s, &c, a.id, id)
            .read_for_desktop_fixture(root, &cancel)
            .unwrap();
        worker.join().unwrap();
        assert_eq!(result.status(), QuestionObservation::SelectionObserved);
        assert_eq!(result.account_id(), a.id);
        assert_eq!(result.message_id(), id);
        assert!(result.matches_current(&s, &c));
        assert_eq!(serde_json::to_vec(&s).unwrap(), before);
        let mut steps = prefix();
        steps.push((
            REPLIES,
            json!({"items":[reply("answer",1,"Green")],"prev_cursor":"opaque/next"}),
        ));
        let (root, worker) = server(steps, Some(3), cancel.clone());
        assert!(matches!(
            prepare(&s, &c, a.id, id).read_for_desktop_fixture(root, &cancel),
            Err(Error::Cancelled)
        ));
        worker.join().unwrap();
        assert_eq!(serde_json::to_vec(&s).unwrap(), before);
    }
}
