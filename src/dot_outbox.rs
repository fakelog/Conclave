//! Local-only Dot delivery journal view, adapted from BotArk's MIT
//! OutboxPanel / shared outbox model / interrupted delivery recovery.
//! Accepted user records are not assistant replies, and a local review never
//! confirms remote delivery. No provider calls, file reads, or retry path.
use crate::{
    Account, Delivery, DotFileJournal, Error, Id, Message, Provider, Result, Role, Snapshot, Store,
    attachment::ImageReceipt, dot::RemoteAttachment,
};
use serde::Serialize;

pub const MAX_OUTBOX_PAGE: usize = 100;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OutboxState {
    Queued,
    Sending,
    Unknown,
    ArchivedUnknown,
    /// The user's message is accepted or observed in remote user history.
    /// This is never evidence of an assistant reply or a new send.
    AcceptedUser,
    /// Historical local delivery says Accepted but no remote ID was recorded.
    AcceptedWithoutRemoteId,
    Failed,
    Cancelled,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OutboxRecord {
    pub id: Id,
    pub state: OutboxState,
    pub text: String,
    pub created_at_ms: u64,
    pub remote_id: Option<String>,
    pub reviewed_at_ms: Option<u64>,
    /// A separate matching history observation, never a POST receipt.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub existing_reply_history: Option<crate::dot_reply_send::ExistingHistoryMatchDisplay>,
    /// Exact already-approved sanitized image receipt, not image bytes.
    pub image: Option<ImageReceipt>,
    /// Exact approved file batch metadata (names, MIME, bytes, SHA and route).
    pub files: Option<DotFileJournal>,
    /// Stable remote display metadata; never signed URLs or local paths.
    pub observed_attachments: Vec<RemoteAttachment>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OutboxView {
    pub account: Id,
    pub profile: String,
    pub room: String,
    pub workspace: Option<String>,
    pub total_records: usize,
    pub next_offset: Option<usize>,
    pub assistant_rows_omitted: usize,
    pub group_user_rows_omitted: usize,
    pub records: Vec<OutboxRecord>,
}
fn selected_dot(state: &Snapshot, id: Id) -> Result<&Account> {
    state.require_direct_owner(id)?;
    let a = state.account(id)?;
    a.validate()?;
    if a.provider != Provider::Dot {
        return Err(Error::Unsupported);
    }
    if a.remote_profile
        .as_deref()
        .is_none_or(|s| !crate::dot::valid_id(s))
        || a.remote_room
            .as_deref()
            .is_none_or(|s| !crate::dot::valid_id(s))
    {
        return Err(Error::Invalid("select exact Dot profile and room"));
    }
    Ok(a)
}
fn direct_user(m: &Message) -> bool {
    m.role == Role::User && m.member.is_none()
}
fn state_of(m: &Message) -> OutboxState {
    match m.delivery {
        Delivery::Pending => OutboxState::Queued,
        Delivery::Sending => OutboxState::Sending,
        Delivery::Unknown if m.outbox_reviewed_at_ms.is_some() => OutboxState::ArchivedUnknown,
        Delivery::Unknown => OutboxState::Unknown,
        Delivery::Accepted if m.remote_id.as_deref().is_some_and(crate::dot::valid_id) => {
            OutboxState::AcceptedUser
        }
        Delivery::Accepted => OutboxState::AcceptedWithoutRemoteId,
        Delivery::Failed => OutboxState::Failed,
        Delivery::Cancelled => OutboxState::Cancelled,
    }
}
impl Snapshot {
    /// Only the exact currently selected direct-owned Dot transcript. Saved
    /// sessions, group-origin sends and assistant/system rows are not copied
    /// into this per-target delivery queue. Offset is in filtered local order.
    pub fn dot_outbox(
        &self,
        id: Id,
        offset: usize,
        limit: usize,
        include_archived: bool,
    ) -> Result<OutboxView> {
        if !(1..=MAX_OUTBOX_PAGE).contains(&limit) {
            return Err(Error::Limit);
        }
        let a = selected_dot(self, id)?;
        let messages = self.messages(id);
        let eligible =
            |m: &Message| direct_user(m) && (include_archived || m.outbox_reviewed_at_ms.is_none());
        let total_records = messages.iter().filter(|m| eligible(m)).count();
        let records = messages
            .iter()
            .filter(|m| eligible(m))
            .skip(offset)
            .take(limit)
            .map(|m| OutboxRecord {
                id: m.id,
                state: state_of(m),
                text: m.text.clone(),
                created_at_ms: m.created_at_ms,
                remote_id: m.remote_id.clone(),
                reviewed_at_ms: m.outbox_reviewed_at_ms,
                existing_reply_history: m
                    .dot_reply_send
                    .as_ref()
                    .and_then(|j| j.existing_history_display(self, a, m)),
                image: m.image.clone(),
                files: m.dot_file_upload.clone(),
                observed_attachments: m.dot_attachments.clone(),
            })
            .collect::<Vec<_>>();
        let end = offset.saturating_add(records.len());
        Ok(OutboxView {
            account: id,
            profile: a.remote_profile.clone().ok_or(Error::Conflict)?,
            room: a.remote_room.clone().ok_or(Error::Conflict)?,
            workspace: a.dot_account_id.clone(),
            total_records,
            next_offset: (end < total_records).then_some(end),
            assistant_rows_omitted: messages
                .iter()
                .filter(|m| m.role == Role::Assistant)
                .count(),
            group_user_rows_omitted: messages
                .iter()
                .filter(|m| m.role == Role::User && m.member.is_some())
                .count(),
            records,
        })
    }
}
impl Store {
    /// Upstream permits removing paused/interrupted items. Instead preserve
    /// the original Unknown row and full evidence, mark only local review.
    /// Idempotent; no transition to Accepted/Cancelled, no server call.
    pub fn archive_dot_unknown(
        &self,
        state: &mut Snapshot,
        account: Id,
        message: Id,
        explicit_confirm: bool,
    ) -> Result<u64> {
        if !explicit_confirm {
            return Err(Error::Conflict);
        }
        state.require_active_lifecycle(account)?;
        state.require_no_archived_alias(selected_dot(state, account)?)?;
        let row = state
            .messages(account)
            .iter()
            .find(|m| m.id == message)
            .ok_or(Error::NotFound)?;
        if !direct_user(row) || row.delivery != Delivery::Unknown {
            return Err(Error::Conflict);
        }
        if let Some(at) = row.outbox_reviewed_at_ms {
            return Ok(at);
        }
        let at = crate::now_ms().max(row.created_at_ms).max(1);
        let mut next = state.clone();
        let row = next
            .conversations
            .get_mut(&account)
            .and_then(|c| c.messages.iter_mut().find(|m| m.id == message))
            .ok_or(Error::Conflict)?;
        row.outbox_reviewed_at_ms = Some(at);
        self.save(&next)?;
        *state = next;
        Ok(at)
    }
}
#[cfg(test)]
#[path = "dot_outbox_tests.rs"]
mod tests;
