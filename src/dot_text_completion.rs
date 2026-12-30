//! Exact local completion of one plain Direct Dot text attempt (ordinary
//! or previously claimed local unsent). No
//! transport, fallback, retry or fabricated assistant reply.
use crate::{
    Credentials, Delivery, Error, Id, MAX_TEXT, Message, Provider, Result, Role, SendOutcome,
    Snapshot, Store,
    active_route::{RouteUse, WorkerRoutePin},
};
use std::{
    collections::BTreeMap,
    sync::{Arc, atomic::AtomicBool},
};

pub(crate) fn plain_text_sending(message: &Message) -> bool {
    !message.id.is_nil()
        && message.role == Role::User
        && message.delivery == Delivery::Sending
        && message.member.is_none()
        && message.remote_id.is_none()
        && message.image.is_none()
        && message.dot_image_approval.is_none()
        && message.dot_file_upload.is_none()
        && message.dot_reply_send.is_none()
        && message.dot_observation.is_none()
        && message.outbox_reviewed_at_ms.is_none()
        && !message.final_deliverable
        && message.dot_attachments.is_empty()
        && !message.text.trim().is_empty()
        && message.text.len() <= MAX_TEXT
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DotTextCompletionReport {
    pub delivery: Delivery,
    /// Present only after the exact current challenge and its durable local
    /// transaction, including pausing the affected account's future slots.
    pub challenge_account: Option<Id>,
}

impl Snapshot {
    fn exact_dot_text_claim(&self, pin: &WorkerRoutePin, expected: &Message) -> bool {
        let account = pin.account();
        account.provider == Provider::Dot
            && plain_text_sending(expected)
            // Scheduled runs, queue entries, and noncanonical or duplicate
            // local UUIDs must never be mistaken for this completed claim.
            && !self.schedules.iter().any(|job| job.history.iter().any(|run| run.id == expected.id))
            && !self.dot_unsent.items().iter().any(|item| item.id() == expected.id)
            && self.conversations.get(&account.id).is_some_and(|conversation| {
                conversation.account == account.id
                    && conversation.messages.iter().filter(|row| row.id == expected.id)
                        .eq(std::iter::once(expected))
            })
            && !self.conversations.iter().filter(|(id, _)| **id != account.id)
                .flat_map(|(_, conversation)| &conversation.messages)
                .chain(self.saved_sessions.values().flat_map(|conversation| &conversation.messages))
                .chain(self.rooms.iter().flat_map(|room| &room.messages))
                .any(|row| row.id == expected.id)
    }

    fn current_dot_text_route(
        &self,
        credentials: &Credentials,
        pin: &WorkerRoutePin,
        lease: Option<&Arc<AtomicBool>>,
    ) -> bool {
        credentials.contains(pin.account().id)
            && self
                .active_account_for(pin.account(), RouteUse::Direct)
                .is_ok()
            && pin
                .require_current_callback(self, credentials, lease)
                .is_ok()
    }

    /// Ephemeral exact callback evidence for the UI to prevent automatic
    /// admission immediately, even if the subsequent durable completion
    /// fails. This does not prove that delivery or pausing persisted.
    pub fn current_dot_text_challenge_account(
        &self,
        credentials: &Credentials,
        pin: &WorkerRoutePin,
        lease: Option<&Arc<AtomicBool>>,
        expected: &Message,
        result: &Result<SendOutcome>,
    ) -> Option<Id> {
        (matches!(result, Err(Error::DotChallenge))
            && self.exact_dot_text_claim(pin, expected)
            && self.current_dot_text_route(credentials, pin, lease))
        .then_some(pin.account().id)
    }
}

impl Store {
    /// The caller captured pin and its lease before the original durable
    /// ordinary text or reviewed-unsent claim and transport. A stale result
    /// may only retire that exact
    /// original Sending row Unknown, never update a changed row/route or
    /// remove a replacement lease. The queue is never changed or resurrected.
    /// Every non-correlated result is Unknown.
    pub fn finish_dot_text_message(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        leases: &mut BTreeMap<Id, Arc<AtomicBool>>,
        pin: &WorkerRoutePin,
        expected: &Message,
        result: Result<SendOutcome>,
    ) -> Result<DotTextCompletionReport> {
        if !state.exact_dot_text_claim(pin, expected) {
            return Err(Error::Conflict);
        }
        let account = pin.account();
        let id = account.id;
        let owns = pin.owns_lease(leases.get(&id));
        let current = state.current_dot_text_route(credentials, pin, leases.get(&id));
        let challenge = current && matches!(&result, Err(Error::DotChallenge));
        let remote = match result {
            Ok(SendOutcome::Accepted {
                remote_id: Some(remote),
            }) if current
                && crate::dot::valid_id(&remote)
                && state.dot_message_deleted_at(id, &remote).is_none()
                && !state
                    .messages(id)
                    .iter()
                    .any(|row| row.remote_id.as_deref() == Some(remote.as_str())) =>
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
        next.transition(id, expected.id, delivery)?;
        if let Some(remote) = remote {
            next.conversations
                .get_mut(&id)
                .and_then(|c| c.messages.iter_mut().find(|row| row.id == expected.id))
                .ok_or(Error::Conflict)?
                .remote_id = Some(remote);
        }
        if challenge {
            next.pause_enabled_dot_schedules(account);
        }
        self.save_dot_text_completion_exact(state, &next)?;
        *state = next;
        if owns {
            leases.remove(&id);
        }
        Ok(DotTextCompletionReport {
            delivery,
            challenge_account: challenge.then_some(id),
        })
    }
}
