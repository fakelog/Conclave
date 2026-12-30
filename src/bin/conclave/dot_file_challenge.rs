//! Account-local hold from an exact live immutable file attempt. This
//! never infers challenge from a stored diagnostic or generic failure.
use super::*;
use conclave::{active_route::WorkerRoutePin, dot_upload::FileSendReport};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FileChallenge {
    None,
    Paused,
    PausePending,
}
impl FileChallenge {
    pub(super) fn pause_pending(self) -> bool {
        self == Self::PausePending
    }

    pub(super) fn status(self, original: String) -> String {
        match self {
            Self::None => original,
            Self::Paused => format!(
                "{original} Dot challenge reported; future schedules for this account are paused. Complete verification on the official ChatGPT site if requested. No retry."
            ),
            Self::PausePending => format!(
                "Dot challenge reported; schedule pause not saved. Automatic schedules are blocked this session. Explicitly pause all enabled schedules for this account before closing or restarting Conclave. Complete verification on the official ChatGPT site if requested. {original} No retry."
            ),
        }
    }
}

impl View {
    pub(super) fn exact_sending_file_row(&self, id: Id, expected: &Message) -> bool {
        expected.delivery == Delivery::Sending
            && expected.dot_file_upload.is_some()
            && self
                .data
                .conversations
                .get(&id)
                .is_some_and(|conversation| {
                    conversation.account == id
                        && conversation
                            .messages
                            .iter()
                            .filter(|row| row.id == expected.id)
                            .eq(std::iter::once(expected))
                })
    }

    /// Ordinary and mixed attempts have an atomic challenge-only completion:
    /// the Unknown journal, its real diagnostic and future schedule pause
    /// commit against the same exact prior. Never use legacy completion for
    /// a verified challenge after this path has installed its session hold.
    pub(super) fn finish_file_report_challenge(
        &mut self,
        route: &WorkerRoutePin,
        expected: &Message,
        report: &FileSendReport,
    ) -> FileChallenge {
        let id = route.account().id;
        let lease = self.busy.get(&id).cloned();
        if !report.reported_dot_challenge_for(expected)
            || !self.exact_sending_file_row(id, expected)
            || route
                .require_current_callback(&self.data, &self.credentials, lease.as_ref())
                .is_err()
        {
            return FileChallenge::None;
        }
        let Some(scope) = dot_challenge_hold::HoldScope::capture(&self.data, &self.credentials, id)
        else {
            return FileChallenge::None;
        };
        if !self.record_current_schedule_challenge(scope) {
            return FileChallenge::None;
        }
        match self.store.finish_dot_file_challenge(
            &mut self.data,
            &self.credentials,
            route,
            lease.as_ref(),
            expected,
            report,
        ) {
            Ok(_) => {
                self.dot_challenge_holds.schedule_pause_committed(id);
                let _ = route.retire_callback(&self.data, &self.credentials, &mut self.busy);
                FileChallenge::Paused
            }
            Err(_) => FileChallenge::PausePending,
        }
    }

    /// A typed completion's current claim getter must already have proved
    /// actual challenge evidence. Recheck the original worker route and
    /// registered lease before durable pause; never mint a new route pin
    /// from the completion's account. On pause failure the caller must not
    /// perform a legacy ordinary save against the changed prior.
    pub(super) fn record_typed_file_challenge(
        &mut self,
        route: &WorkerRoutePin,
        proved: Option<Id>,
    ) -> FileChallenge {
        let id = route.account().id;
        if proved != Some(id) {
            return FileChallenge::None;
        }
        let lease = self.busy.get(&id).cloned();
        if !self.record_dot_challenge(route, lease.as_ref(), &Error::DotChallenge) {
            return FileChallenge::None;
        }
        if self.dot_challenge_holds.schedule_pause_pending(id) {
            FileChallenge::PausePending
        } else {
            FileChallenge::Paused
        }
    }
}

impl View {
    pub(super) fn finish_raw_file_claim(
        &mut self,
        pin: &WorkerRoutePin,
        expected: &Message,
        report: FileSendReport,
        cx: &mut Context<Self>,
    ) {
        let id = pin.account().id;
        if !pin.owns_lease(self.busy.get(&id)) || !self.exact_sending_file_row(id, expected) {
            return;
        }
        let current = pin
            .require_current_callback(&self.data, &self.credentials, self.busy.get(&id))
            .is_ok();
        let challenge = self.finish_file_report_challenge(pin, expected, &report);
        if challenge != FileChallenge::None {
            let status = if challenge.pause_pending() {
                "File claim was not finalized. Do not resend.".into()
            } else {
                report.diagnostic().map_or_else(
                    || "File delivery Unknown. Do not resend.".into(),
                    |d| d.label(),
                )
            };
            self.status = challenge.status(status);
            cx.notify();
            return;
        }
        let _ = pin.retire_callback(&self.data, &self.credentials, &mut self.busy);
        let report = if current {
            report
        } else {
            report.invalidate_route()
        };
        let outcome = self
            .store
            .finish_dot_file_report(&mut self.data, id, expected, report);
        let status=match outcome {
            Ok(SendOutcome::Accepted { remote_id: Some(_) }) => "Dot accepted the reviewed file message. Refresh history for replies.".into(),
            Ok(_) => "File delivery unconfirmed. Do not retry automatically.".into(),
            Err(e) if self.data.messages(id).iter().any(|m|m.id==expected.id&&m.delivery==Delivery::Unknown) =>
                self.data.messages(id).iter().find(|m|m.id==expected.id)
                    .and_then(|m|m.dot_file_upload.as_ref()).and_then(|j|j.last_failure.as_ref())
                    .map_or_else(||format!("File delivery unconfirmed: {e}. No retry; uploaded or registered orphans may remain."),|d|d.label()),
            Err(e) => format!("Final file receipt could not be saved: {e}. Do not resend."),
        };
        self.status = status;
        cx.notify();
    }
}
