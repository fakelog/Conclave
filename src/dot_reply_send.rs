//! Explicit opt-in text-only native Dot reply extension. BotArk's generic
//! quote UI does not send reply_to through its Dot adapter. Independent
//! protocol evidence (not copied code): Beeper chatgpt-dots a0b5a40f
//! client.go L642-667, interactions.go L12-55. Exact local review, fresh
//! same-room target inspection, durable one-shot claim, no retry/fallback.
use crate::active_route::RouteUse;
use crate::{
    Account, Adapter, Credentials, Delivery, Error, Id, Message, Provider, Result, Role,
    SendOutcome, Snapshot, Store,
};
use serde::{Deserialize, Serialize};
use std::sync::atomic::AtomicBool;
use zeroize::Zeroizing;

fn hash<T: Serialize>(value: &T) -> Result<String> {
    let bytes = serde_json::to_vec(value).map_err(|_| Error::Local)?;
    Ok(ring::digest::digest(&ring::digest::SHA256, &bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}
fn valid_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
/// A historical local witness of what was approved, not a send capability.
/// Raw target ID is already present in this exact local transcript.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplySendJournal {
    pub(crate) account: Id,
    pub(crate) profile: String,
    pub(crate) room: String,
    pub(crate) workspace: Option<String>,
    target: Id,
    remote_target: String,
    target_sha256: String,
    approval_sha256: String,
    /// Separate passive observation. Does not change the original receipt,
    /// bind another remote ID, merge records or authorize any send.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    existing_history_match: Option<ExistingHistoryMatch>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ExistingHistoryMatch {
    canonical_local_id: Id,
    remote_sha256: String,
    relation_sha256: String,
    observation_sha256: String,
    receipt_sha256: String,
}
/// An observation from a later verified read, never an acknowledgment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExistingHistoryMatchDisplay {
    MatchingRowVisible,
    HistoricalMatchUnavailable,
}
impl ExistingHistoryMatchDisplay {
    pub fn label(self) -> &'static str {
        match self {
            Self::MatchingRowVisible => {
                "Matching verified history row observed. Original send receipt remains Unknown."
            }
            Self::HistoricalMatchUnavailable => {
                "Historical matching row no longer available here. Original send receipt remains Unknown."
            }
        }
    }
}
impl ExistingHistoryMatch {
    fn checksum(&self, approval: &str, request: Id) -> Result<String> {
        hash(&(
            "conclave.reply-existing-history-match.v1",
            approval,
            request,
            self.canonical_local_id,
            &self.remote_sha256,
            &self.relation_sha256,
            &self.observation_sha256,
        ))
    }
    fn valid(&self, approval: &str, request: Id, target: Id) -> bool {
        !self.canonical_local_id.is_nil()
            && self.canonical_local_id != request
            && self.canonical_local_id != target
            && valid_hash(&self.remote_sha256)
            && valid_hash(&self.relation_sha256)
            && valid_hash(&self.observation_sha256)
            && self
                .checksum(approval, request)
                .is_ok_and(|h| h == self.receipt_sha256)
    }
}
impl ReplySendJournal {
    fn new(account: &Account, target: &Message, outbound: &Message) -> Result<Self> {
        let mut journal = Self {
            account: account.id,
            profile: account.remote_profile.clone().ok_or(Error::Conflict)?,
            room: account.remote_room.clone().ok_or(Error::Conflict)?,
            workspace: account.dot_account_id.clone(),
            target: target.id,
            remote_target: target.remote_id.clone().ok_or(Error::Conflict)?,
            target_sha256: hash(&("conclave.reply-target.v1", target))?,
            approval_sha256: String::new(),
            existing_history_match: None,
        };
        journal.approval_sha256 = journal.compute(account, outbound)?;
        journal.validate()?;
        Ok(journal)
    }
    fn compute(&self, account: &Account, outbound: &Message) -> Result<String> {
        hash(&(
            "conclave.reply-send.v1",
            account,
            outbound.id,
            &outbound.text,
            self.target,
            &self.remote_target,
            &self.target_sha256,
        ))
    }
    pub(crate) fn validate(&self) -> Result<()> {
        if self.account.is_nil()
            || self.target.is_nil()
            || !crate::dot::valid_id(&self.profile)
            || !crate::dot::valid_id(&self.room)
            || !crate::dot::valid_id(&self.remote_target)
            || self
                .workspace
                .as_ref()
                .is_some_and(|w| !crate::dot::valid_id(w) || !w.is_ascii())
            || !valid_hash(&self.target_sha256)
            || !valid_hash(&self.approval_sha256)
        {
            return Err(Error::Conflict);
        }
        Ok(())
    }
    pub(crate) fn route_matches(&self, account: &Account) -> bool {
        account.provider == Provider::Dot
            && account.id == self.account
            && account.remote_profile.as_deref() == Some(self.profile.as_str())
            && account.remote_room.as_deref() == Some(self.room.as_str())
            && account.dot_account_id == self.workspace
    }
    pub(crate) fn matches_outbound(&self, account: &Account, outbound: &Message) -> bool {
        self.route_matches(account)
            && self
                .compute(account, outbound)
                .is_ok_and(|h| h == self.approval_sha256)
    }
    pub(crate) fn validate_existing_history_match(&self, message: &Message) -> bool {
        self.existing_history_match.as_ref().is_none_or(|receipt| {
            message.delivery == Delivery::Unknown
                && message.remote_id.is_none()
                && receipt.valid(&self.approval_sha256, message.id, self.target)
        })
    }
    pub(crate) fn existing_history_match_key(&self) -> Option<(Id, &str)> {
        self.existing_history_match
            .as_ref()
            .map(|m| (m.canonical_local_id, m.remote_sha256.as_str()))
    }
    pub(crate) fn existing_history_display(
        &self,
        state: &Snapshot,
        account: &Account,
        local: &Message,
    ) -> Option<ExistingHistoryMatchDisplay> {
        let receipt = self.existing_history_match.as_ref()?;
        if !self.route_matches(account)
            || !self.validate_existing_history_match(local)
            || state.active_account_for(account, RouteUse::Direct).is_err()
        {
            return None;
        }
        let visible = self.matches_outbound(account, local)
            && state
                .dot_message_deleted_at(account.id, &self.remote_target)
                .is_none()
            && state
                .messages(account.id)
                .iter()
                .find(|row| row.id == receipt.canonical_local_id)
                .is_some_and(|row| {
                    row.role == Role::User
                        && text_target(row)
                        && row.member.is_none()
                        && row.text == local.text
                        && row.remote_id.as_deref().is_some_and(|remote| {
                            state.dot_message_deleted_at(account.id, remote).is_none()
                                && hash(&("conclave.reply-existing-remote.v1", remote))
                                    .is_ok_and(|h| h == receipt.remote_sha256)
                        })
                        && row
                            .dot_observation
                            .as_ref()
                            .and_then(|o| o.reply.as_ref())
                            .is_some_and(|rel| {
                                hash(rel).is_ok_and(|h| h == receipt.relation_sha256)
                            })
                });
        Some(if visible {
            ExistingHistoryMatchDisplay::MatchingRowVisible
        } else {
            ExistingHistoryMatchDisplay::HistoricalMatchUnavailable
        })
    }
    fn matches_target(&self, target: &Message) -> bool {
        target.id == self.target
            && target.remote_id.as_deref() == Some(self.remote_target.as_str())
            && hash(&("conclave.reply-target.v1", target)).is_ok_and(|h| h == self.target_sha256)
    }
}
/// Only existing real text messages. No image/file/card placeholder,
/// unknown delivery, system row or group journal target.
pub fn text_target(message: &Message) -> bool {
    matches!(message.role, Role::User | Role::Assistant)
        && message.delivery == Delivery::Accepted
        && message
            .remote_id
            .as_deref()
            .is_some_and(crate::dot::valid_id)
        && !message.text.trim().is_empty()
        && !matches!(
            message.text.as_str(),
            "[Attachment only]"
                | "[Interactive request]"
                | "[Interactive request no longer observed]"
                | "[Reply relation observed]"
                | crate::dot_observation::NON_FILE_ATTACHMENT_NOTICE
        )
        && message.image.is_none()
        && message.dot_image_approval.is_none()
        && message.dot_file_upload.is_none()
        && message.dot_attachments.is_empty()
        && !message.dot_observation.as_ref().is_some_and(|o| {
            o.non_file_attachments.is_some()
                || o.elicitation.as_ref().is_some_and(|e| {
                    !matches!(e, crate::dot_elicitation::PassiveElicitation::Cleared)
                })
        })
}
pub(crate) fn exact_target<'a>(
    state: &'a Snapshot,
    account: &Account,
    id: Id,
) -> Result<&'a Message> {
    state.active_account_for(account, RouteUse::Direct)?;
    if account.provider != Provider::Dot
        || account.remote_profile.is_none()
        || account.remote_room.is_none()
    {
        return Err(Error::Conflict);
    }
    let mut matches = state.messages(account.id).iter().filter(|m| m.id == id);
    let target = matches.next().ok_or(Error::NotFound)?;
    if matches.next().is_some() || !text_target(target) {
        return Err(Error::Conflict);
    }
    let remote = target.remote_id.as_deref().ok_or(Error::Conflict)?;
    if state.dot_message_deleted_at(account.id, remote).is_some()
        || state
            .messages(account.id)
            .iter()
            .filter(|m| m.remote_id.as_deref() == Some(remote))
            .count()
            != 1
    {
        return Err(Error::Conflict);
    }
    Ok(target)
}
/// Ephemeral local review. Never a credential, never a reusable request.
pub struct ReplyDraft {
    account: Account,
    target: Message,
    generation: Id,
    lifecycle_revision: Option<Id>,
}
impl ReplyDraft {
    pub fn prepare(
        state: &Snapshot,
        credentials: &Credentials,
        id: Id,
        target: Id,
    ) -> Result<Self> {
        let account = state
            .active_account(id, RouteUse::Direct)?
            .account()
            .clone();
        let generation = credentials.generation(id).ok_or(Error::MissingCredential)?;
        let target = exact_target(state, &account, target)?.clone();
        Ok(Self {
            account,
            target,
            generation,
            lifecycle_revision: state.account_lifecycle_revision(id)?,
        })
    }
    pub(crate) fn account(&self) -> &Account {
        &self.account
    }
    pub(crate) fn target(&self) -> &Message {
        &self.target
    }
    pub fn account_id(&self) -> Id {
        self.account.id
    }
    pub fn target_id(&self) -> Id {
        self.target.id
    }
    pub fn preview(&self) -> String {
        crate::dot_reply::snippet(&self.target.text)
    }
    pub fn current(&self, state: &Snapshot, credentials: &Credentials) -> bool {
        credentials.generation(self.account.id) == Some(self.generation)
            && state
                .account_lifecycle_revision(self.account.id)
                .is_ok_and(|r| r == self.lifecycle_revision)
            && exact_target(state, &self.account, self.target.id).is_ok_and(|m| m == &self.target)
    }
}
/// Durable claim consumed exactly once by worker. Credential bytes remain
/// in memory (zeroized), not in the serialized journal or Debug.
pub struct ReplyClaim {
    draft: ReplyDraft,
    message: Message,
    secret: Zeroizing<String>,
}
impl ReplyClaim {
    pub(crate) fn account(&self) -> &Account {
        &self.draft.account
    }
    pub(crate) fn target(&self) -> &Message {
        &self.draft.target
    }
    pub(crate) fn message(&self) -> &Message {
        &self.message
    }
    pub(crate) fn secret(&self) -> &str {
        self.secret.as_str()
    }
    pub(crate) fn exact(&self, account: &Account, secret: &str) -> bool {
        self.account() == account
            && self.secret() == secret
            && self.message.dot_reply_send.as_ref().is_some_and(|j| {
                j.matches_outbound(account, &self.message) && j.matches_target(self.target())
            })
    }
    pub fn send(self, cancel: &AtomicBool) -> ReplyCompletion {
        let result =
            Adapter::for_account(self.account()).and_then(|a| a.dot_send_reply(&self, cancel));
        ReplyCompletion {
            claim: self,
            result,
        }
    }
    /// Deterministic desktop fixture only. Consume an actual durable
    /// synthetic claim without constructing any provider transport.
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    #[doc(hidden)]
    pub fn challenge_before_transport_fixture(self) -> Result<ReplyCompletion> {
        let account = self.account();
        if account.provider != Provider::Dot
            || account.name != "fixture-reply-challenge"
            || account.base_url != Provider::Dot.default_url()
            || account.remote_profile.as_deref() != Some("fixture-reply-challenge-profile")
            || account.remote_room.as_deref() != Some("fixture-reply-challenge-room")
            || account.dot_account_id.as_deref() != Some("fixture-reply-challenge-workspace")
            || account.proxy.is_some()
            || self.secret() != "synthetic-reply-challenge-token"
            || !self.exact(account, self.secret())
        {
            return Err(Error::Conflict);
        }
        Ok(ReplyCompletion {
            claim: self,
            result: Err(Error::DotChallenge),
        })
    }
    #[cfg(test)]
    pub(crate) fn complete_fixture(self, result: Result<SendOutcome>) -> ReplyCompletion {
        ReplyCompletion {
            claim: self,
            result,
        }
    }
}
pub struct ReplyCompletion {
    claim: ReplyClaim,
    result: Result<SendOutcome>,
}
impl ReplyCompletion {
    /// The original immutable text-reply claim only, after actual typed
    /// challenge evidence and exact account/target/credential validation.
    pub(crate) fn current_challenge_message_for(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        account: &Account,
    ) -> Option<&Message> {
        (self.current_dot_challenge_account(state, credentials) == Some(account.id)
            && credentials
                .get(account.id)
                .is_some_and(|secret| self.claim.exact(account, secret.as_str())))
        .then_some(&self.claim.message)
    }

    /// Current local claim evidence only; the caller must also validate the
    /// actual original worker route and lease before retiring that worker.
    pub fn current_dot_challenge_account(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
    ) -> Option<Id> {
        let id = self.claim.draft.account_id();
        (matches!(&self.result, Err(Error::DotChallenge))
            && self.claim.message.delivery == Delivery::Sending
            && self.claim.draft.current(state, credentials)
            && credentials
                .get(id)
                .is_some_and(|secret| secret.as_str() == self.claim.secret())
            && state.conversations.get(&id).is_some_and(|conversation| {
                conversation.account == id
                    && conversation
                        .messages
                        .iter()
                        .filter(|row| row.id == self.claim.message.id)
                        .eq(std::iter::once(&self.claim.message))
            }))
        .then_some(id)
    }
}
impl Store {
    /// Review is immutable, text is the literal composer input at the
    /// explicit Send reply click. No provider action before this save.
    pub fn claim_dot_reply(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        draft: ReplyDraft,
        text: String,
        busy: bool,
    ) -> Result<ReplyClaim> {
        if busy
            || !draft.current(state, credentials)
            || state
                .accounts
                .iter()
                .filter(|other| {
                    other.id == draft.account.id
                        || crate::room_dispatch_fence::dot_alias(&draft.account, other)
                })
                .any(|other| crate::room_dispatch_fence::pending_account(state, other.id))
        {
            return Err(Error::Conflict);
        }
        let secret = credentials
            .get(draft.account.id)
            .ok_or(Error::MissingCredential)?;
        let mut message = Message::new(Role::User, text, None, Delivery::Sending)?;
        message.dot_reply_send = Some(ReplySendJournal::new(
            &draft.account,
            &draft.target,
            &message,
        )?);
        let mut next = state.clone();
        next.append(draft.account.id, message.clone())?;
        self.save(&next)?;
        *state = next;
        Ok(ReplyClaim {
            draft,
            message,
            secret,
        })
    }
    /// Any ambiguous/stale receipt is Unknown; never retry or silently
    /// reinterpret the journal as an ordinary message.
    pub fn finish_dot_reply(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        completion: ReplyCompletion,
    ) -> Result<Delivery> {
        let ReplyCompletion { claim, result } = completion;
        let id = claim.draft.account.id;
        state.active_account_for(&claim.draft.account, RouteUse::Direct)?;
        if !state.messages(id).iter().any(|m| m == &claim.message) {
            return Err(Error::Conflict);
        }
        let remote = match result {
            Ok(SendOutcome::Accepted {
                remote_id: Some(remote),
            }) if claim.draft.current(state, credentials)
                && credentials
                    .get(id)
                    .is_some_and(|s| s.as_str() == claim.secret())
                && crate::dot::valid_id(&remote)
                && !state
                    .messages(id)
                    .iter()
                    .any(|m| m.remote_id.as_deref() == Some(remote.as_str())) =>
            {
                Some(remote)
            }
            _ => None,
        };
        let delivery = if remote.is_some() {
            Delivery::Accepted
        } else {
            Delivery::Unknown
        };
        let mut next = state.clone();
        next.transition(id, claim.message.id, delivery)?;
        if let Some(remote) = remote {
            next.conversations
                .get_mut(&id)
                .and_then(|c| c.messages.iter_mut().find(|m| m.id == claim.message.id))
                .ok_or(Error::Conflict)?
                .remote_id = Some(remote);
        }
        self.save(&next)?;
        *state = next;
        Ok(delivery)
    }
}

/// Transient correlation from a full verified HTTP history row. No arbitrary
/// provider request IDs or relation IDs are retained in the local transcript.
#[derive(Clone)]
pub(crate) struct ReplyHistoryEvidence {
    pub(crate) request: Id,
    pub(crate) remote: String,
    target: String,
}
impl std::fmt::Debug for ReplyHistoryEvidence {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ReplyHistoryEvidence([REDACTED])")
    }
}
pub(crate) fn history_request(raw: &serde_json::Value) -> Option<Id> {
    let value = raw.get("request_id")?.as_str()?;
    let id = Id::parse_str(value).ok()?;
    (!id.is_nil() && id.to_string() == value).then_some(id)
}
impl ReplyHistoryEvidence {
    pub(crate) fn has_observed_deletion(
        &self,
        deletions: &std::collections::BTreeMap<String, u64>,
    ) -> bool {
        deletions.contains_key(&self.remote) || deletions.contains_key(&self.target)
    }

    /// Beeper a0b5a40f client.go Message/Page/Send expose request_id,
    /// content and reply_to in the same GET response. This is intentionally
    /// stricter than normal transcript parsing: absent fields never prove
    /// a send, and an actor attribution must already be verified.
    pub(crate) fn from_verified_row(
        raw: &serde_json::Value,
        room: &str,
        row: &Message,
    ) -> Option<Self> {
        // Native option selections are a distinct operation and can never
        // reconcile an ordinary text-reply claim.
        if raw.pointer("/message_metadata/option_picker").is_some() {
            return None;
        }
        let request = history_request(raw)?;
        let remote = raw.get("id")?.as_str()?;
        if row.role != Role::User
            || !text_target(row)
            || raw.get("room_id")?.as_str()? != room
            || row.remote_id.as_deref() != Some(remote)
            || raw
                .get("message_id")
                .is_some_and(|id| id.as_str() != Some(remote))
            || raw
                .get("idempotency_token")
                .is_some_and(|id| id.as_str() != Some(request.to_string().as_str()))
            || raw.get("role").is_some_and(|r| r.as_str() != Some("user"))
        {
            return None;
        }
        let content = raw.get("content")?.as_object()?;
        if content.get("text")?.as_str()? != row.text
            || raw
                .get("text")
                .is_some_and(|text| text.as_str() != Some(row.text.as_str()))
            || !content.get("attachments")?.as_array()?.is_empty()
            || content
                .keys()
                .any(|k| !matches!(k.as_str(), "text" | "attachments"))
            || raw
                .get("attachments")
                .is_some_and(|a| !a.as_array().is_some_and(Vec::is_empty))
        {
            return None;
        }
        let target = raw.pointer("/reply_to/message_id")?.as_str()?;
        let relation = row.dot_observation.as_ref()?.reply.as_ref()?;
        if !crate::dot::valid_id(target)
            || target == remote
            || !matches!(
                relation,
                crate::dot_reply::ReplyObservation::Reference {
                    kind: crate::dot_reply::ReplyKind::Direct,
                    ..
                }
            )
        {
            return None;
        }
        Some(Self {
            request,
            remote: remote.into(),
            target: target.into(),
        })
    }

    /// Merge exactly one historical Unknown claim into its own local UUID.
    /// This is observation of a remote accepted message, not a retry or send
    /// authorization. Surrounding caller owns verified HTTP scope and
    /// credential-generation fence. Any ambiguity leaves the journal intact.
    fn eligible_claim<'a>(
        &self,
        state: &'a Snapshot,
        account: &Account,
        row: &Message,
    ) -> Option<&'a ReplySendJournal> {
        if state.option_send_journal.contains_request(self.request)
            || state.active_account_for(account, RouteUse::Direct).is_err()
            || state
                .dot_message_deleted_at(account.id, &self.remote)
                .is_some()
            || state
                .dot_message_deleted_at(account.id, &self.target)
                .is_some()
        {
            return None;
        }
        let local = state
            .messages(account.id)
            .iter()
            .find(|m| m.id == self.request)?;
        let journal = local.dot_reply_send.as_ref()?;
        if local.delivery != Delivery::Unknown
            || local.role != Role::User
            || local.member.is_some()
            || local.remote_id.is_some()
            || local.outbox_reviewed_at_ms.is_some()
            || local.dot_observation.is_some()
            || !local.dot_attachments.is_empty()
            || journal.existing_history_match.is_some()
            || !journal.matches_outbound(account, local)
            || journal.remote_target != self.target
            || local.text != row.text
            || !exact_target(state, account, journal.target)
                .is_ok_and(|target| journal.matches_target(target))
        {
            return None;
        }
        Some(journal)
    }
    pub(crate) fn reconcile(&self, state: &mut Snapshot, account: &Account, row: &Message) -> bool {
        if self.eligible_claim(state, account, row).is_none()
            || state
                .messages(account.id)
                .iter()
                .any(|m| m.remote_id.as_deref() == Some(self.remote.as_str()))
        {
            return false;
        }
        let Some(local) = state
            .conversations
            .get_mut(&account.id)
            .and_then(|c| c.messages.iter_mut().find(|m| m.id == self.request))
        else {
            return false;
        };
        local.delivery = Delivery::Accepted;
        local.remote_id = Some(self.remote.clone());
        local.dot_observation = row.dot_observation.clone();
        if row.created_at_ms != 0 {
            local.created_at_ms = row.created_at_ms;
        }
        true
    }

    /// A complete verified later read can attest a matching *existing*
    /// canonical row, but the older local row has no durable import-vs-send
    /// origin. Keep both rows, all metadata, and original Unknown receipt.
    pub(crate) fn observe_existing(
        &self,
        state: &mut Snapshot,
        account: &Account,
        row: &Message,
    ) -> bool {
        let Some(journal) = self.eligible_claim(state, account, row) else {
            return false;
        };
        let mut known = state
            .messages(account.id)
            .iter()
            .filter(|m| m.remote_id.as_deref() == Some(self.remote.as_str()));
        let Some(canonical) = known.next() else {
            return false;
        };
        let Some(relation) = row.dot_observation.as_ref().and_then(|o| o.reply.as_ref()) else {
            return false;
        };
        if known.next().is_some()
            || canonical.id == self.request
            || canonical.id == journal.target
            || canonical.role != Role::User
            || canonical.member.is_some()
            || !text_target(canonical)
            || canonical.dot_reply_send.is_some()
            || canonical.outbox_reviewed_at_ms.is_some()
            || canonical.final_deliverable
            || canonical.text != row.text
            || (canonical.created_at_ms != 0
                && row.created_at_ms != 0
                && canonical.created_at_ms != row.created_at_ms)
            || canonical.dot_observation.as_ref().is_some_and(|o| {
                o.unsupported_widget_entries.is_some_and(|n| n != 0)
                    || o.reply.as_ref().is_some_and(|r| r != relation)
                    || o.updated_at_ns.is_some_and(|rev| {
                        crate::dot_observation::message_revision(row).is_none_or(|new| new < rev)
                    })
            })
        {
            return false;
        }
        let Ok(remote_sha256) = hash(&("conclave.reply-existing-remote.v1", self.remote.as_str()))
        else {
            return false;
        };
        // An existing match for either the local canonical UUID or exact
        // remote identity is competing evidence, never a second claim.
        if state
            .messages(account.id)
            .iter()
            .filter_map(|m| m.dot_reply_send.as_ref())
            .filter_map(ReplySendJournal::existing_history_match_key)
            .any(|(id, remote)| id == canonical.id || remote == remote_sha256)
        {
            return false;
        }
        let Ok(relation_sha256) = hash(relation) else {
            return false;
        };
        let Ok(observation_sha256) = hash(&(
            "conclave.reply-existing-observation.v1",
            self.request,
            &self.remote,
            &self.target,
            &row.text,
            row.created_at_ms,
            &row.dot_observation,
        )) else {
            return false;
        };
        let mut receipt = ExistingHistoryMatch {
            canonical_local_id: canonical.id,
            remote_sha256,
            relation_sha256,
            observation_sha256,
            receipt_sha256: String::new(),
        };
        let Ok(checksum) = receipt.checksum(&journal.approval_sha256, self.request) else {
            return false;
        };
        receipt.receipt_sha256 = checksum;
        let Some(journal) = state
            .conversations
            .get_mut(&account.id)
            .and_then(|c| c.messages.iter_mut().find(|m| m.id == self.request))
            .and_then(|m| m.dot_reply_send.as_mut())
        else {
            return false;
        };
        journal.existing_history_match = Some(receipt);
        true
    }
}

#[derive(Default, Clone)]
pub(crate) struct ReplyHistoryBatch {
    pub(crate) requests: std::collections::BTreeMap<Id, usize>,
    pub(crate) evidence: Vec<ReplyHistoryEvidence>,
}
impl std::fmt::Debug for ReplyHistoryBatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReplyHistoryBatch")
            .field("requests", &self.requests.len())
            .field("evidence", &self.evidence.len())
            .finish()
    }
}
