//! Atomic retirement of exact Direct attachment or reviewed reply challenges.
use crate::{
    Credentials, Delivery, Error, Message, Provider, Result, Role, SendOutcome, Snapshot, Store,
    active_route::{RouteUse, WorkerRoutePin},
    dot_reply_send::ReplyCompletion,
    dot_upload::{FileSendDiagnostic, FileSendReport, ReplyFileCompletion, SignedFileCompletion},
};
use std::sync::{Arc, atomic::AtomicBool};

impl Store {
    /// Only an actual first-party image challenge for the exact current
    /// original claim may settle Unknown and pause future automatic slots.
    pub fn finish_dot_image_challenge(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        pin: &WorkerRoutePin,
        lease: Option<&Arc<AtomicBool>>,
        expected: &Message,
        result: &Result<SendOutcome>,
    ) -> Result<usize> {
        if !matches!(result, Err(Error::DotChallenge))
            || expected.dot_file_upload.is_some()
            || !expected
                .dot_image_approval
                .as_ref()
                .is_some_and(|approval| {
                    expected.image.as_ref().is_some_and(|receipt| {
                        approval
                            .matches(pin.account(), &expected.text, receipt)
                            .unwrap_or(false)
                    })
                })
        {
            return Err(Error::Conflict);
        }
        self.finish_dot_attachment_challenge(state, credentials, pin, lease, expected, None)
    }

    /// Ordinary and mixed multipart only, never signed or reply-file
    /// reinterpretation. Preserve the actual bounded attempt diagnostic.
    pub fn finish_dot_file_challenge(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        pin: &WorkerRoutePin,
        lease: Option<&Arc<AtomicBool>>,
        expected: &Message,
        report: &FileSendReport,
    ) -> Result<usize> {
        if !report.reported_dot_challenge_for(expected)
            || expected.image.is_some()
            || expected.dot_image_approval.is_some()
            || expected.dot_file_upload.as_ref().is_none_or(|journal| {
                journal.reply_intent.is_some()
                    || journal.botark_signed_request.is_some()
                    || !journal
                        .matches_outbound(pin.account(), expected)
                        .unwrap_or(false)
            })
        {
            return Err(Error::Conflict);
        }
        let diagnostic = report.diagnostic().copied().ok_or(Error::Conflict)?;
        self.finish_dot_attachment_challenge(
            state,
            credentials,
            pin,
            lease,
            expected,
            Some(diagnostic),
        )
    }

    /// Exact admitted signed-file completion, never reinterpreted as an
    /// ordinary multipart attempt. The typed completion retains the
    /// original approved claim and actual first-party challenge.
    pub fn finish_dot_signed_file_challenge(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        pin: &WorkerRoutePin,
        lease: Option<&Arc<AtomicBool>>,
        completion: &SignedFileCompletion,
    ) -> Result<usize> {
        let expected = completion.message();
        if completion.current_dot_challenge_account(state, credentials) != Some(pin.account().id)
            || expected.image.is_some()
            || expected.dot_image_approval.is_some()
            || expected.dot_file_upload.as_ref().is_none_or(|journal| {
                journal.botark_signed_request != Some(expected.id)
                    || journal.reply_intent.is_some()
                    || !journal
                        .matches_outbound(pin.account(), expected)
                        .unwrap_or(false)
            })
        {
            return Err(Error::Conflict);
        }
        let diagnostic = completion.diagnostic().copied().ok_or(Error::Conflict)?;
        self.finish_dot_attachment_challenge(
            state,
            credentials,
            pin,
            lease,
            expected,
            Some(diagnostic),
        )
    }

    /// Exact admitted reply-file completion, including its immutable reply
    /// target and actual current claim. No ordinary multipart fallback.
    pub fn finish_dot_reply_file_challenge(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        pin: &WorkerRoutePin,
        lease: Option<&Arc<AtomicBool>>,
        completion: &ReplyFileCompletion,
    ) -> Result<usize> {
        let expected = completion.message();
        if completion.current_dot_challenge_account(state, credentials) != Some(pin.account().id)
            || expected.image.is_some()
            || expected.dot_image_approval.is_some()
            || expected.dot_file_upload.as_ref().is_none_or(|journal| {
                journal.reply_intent.is_none()
                    || journal.botark_signed_request.is_some()
                    || !journal
                        .matches_outbound(pin.account(), expected)
                        .unwrap_or(false)
            })
        {
            return Err(Error::Conflict);
        }
        let diagnostic = completion.diagnostic().copied().ok_or(Error::Conflict)?;
        self.finish_dot_attachment_challenge(
            state,
            credentials,
            pin,
            lease,
            expected,
            Some(diagnostic),
        )
    }

    /// Exact text-only reply challenge; the original reviewed reply
    /// journal is kept, never reinterpreted as plain text or attachments.
    pub fn finish_dot_reply_challenge(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        pin: &WorkerRoutePin,
        lease: Option<&Arc<AtomicBool>>,
        completion: &ReplyCompletion,
    ) -> Result<usize> {
        let expected = completion
            .current_challenge_message_for(state, credentials, pin.account())
            .ok_or(Error::Conflict)?;
        if expected.dot_reply_send.is_none()
            || expected.dot_file_upload.is_some()
            || expected.dot_image_approval.is_some()
            || expected.image.is_some()
        {
            return Err(Error::Conflict);
        }
        self.finish_exact_direct_challenge(state, credentials, pin, lease, expected, None)
    }

    fn finish_dot_attachment_challenge(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        pin: &WorkerRoutePin,
        lease: Option<&Arc<AtomicBool>>,
        expected: &Message,
        diagnostic: Option<FileSendDiagnostic>,
    ) -> Result<usize> {
        if expected.dot_reply_send.is_some() {
            return Err(Error::Conflict);
        }
        self.finish_exact_direct_challenge(state, credentials, pin, lease, expected, diagnostic)
    }

    fn finish_exact_direct_challenge(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        pin: &WorkerRoutePin,
        lease: Option<&Arc<AtomicBool>>,
        expected: &Message,
        diagnostic: Option<FileSendDiagnostic>,
    ) -> Result<usize> {
        let account = pin.account();
        let id = account.id;
        if account.provider != Provider::Dot
            || !credentials.contains(id)
            || expected.id.is_nil()
            || expected.role != Role::User
            || expected.delivery != Delivery::Sending
            || expected.member.is_some()
            || expected.remote_id.is_some()
            || expected.dot_observation.is_some()
            || expected.outbox_reviewed_at_ms.is_some()
            || expected.final_deliverable
            || !expected.dot_attachments.is_empty()
            || state
                .schedules
                .iter()
                .any(|job| job.history.iter().any(|run| run.id == expected.id))
            || state
                .dot_unsent
                .items()
                .iter()
                .any(|item| item.id() == expected.id)
            || !state.conversations.get(&id).is_some_and(|conversation| {
                conversation.account == id
                    && conversation
                        .messages
                        .iter()
                        .filter(|row| row.id == expected.id)
                        .eq(std::iter::once(expected))
            })
            || state
                .conversations
                .iter()
                .filter(|(other, _)| **other != id)
                .flat_map(|(_, conversation)| &conversation.messages)
                .chain(
                    state
                        .saved_sessions
                        .values()
                        .flat_map(|conversation| &conversation.messages),
                )
                .chain(state.rooms.iter().flat_map(|room| &room.messages))
                .any(|row| row.id == expected.id)
        {
            return Err(Error::Conflict);
        }
        state.active_account_for(account, RouteUse::Direct)?;
        pin.require_current_callback(state, credentials, lease)?;
        let mut next = state.clone();
        next.transition(id, expected.id, Delivery::Unknown)?;
        if let Some(diagnostic) = diagnostic {
            let journal = next
                .conversations
                .get_mut(&id)
                .and_then(|conversation| {
                    conversation
                        .messages
                        .iter_mut()
                        .find(|row| row.id == expected.id)
                })
                .and_then(|row| row.dot_file_upload.as_mut())
                .ok_or(Error::Conflict)?;
            diagnostic.validate(journal.files.len())?;
            journal.last_failure = Some(diagnostic);
        }
        let count = next.pause_enabled_dot_schedules(account);
        // This claim was already saved, so no initial-recovery fallback.
        self.save_schedule_challenge_exact(state, &next)?;
        *state = next;
        Ok(count)
    }
}
