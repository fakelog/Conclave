//! One original durable plain Direct Dot text claim (ordinary or reviewed
//! locally queued). No background retry, fallback, or fabricated reply.
use super::*;
use conclave::active_route::{RouteUse, WorkerRoutePin};
use zeroize::Zeroizing;

impl View {
    pub(super) fn capture_direct_text_worker(
        &self,
        id: Id,
    ) -> conclave::Result<(WorkerRoutePin, Zeroizing<String>)> {
        let pin = WorkerRoutePin::capture(&self.data, &self.credentials, id, RouteUse::Direct)?;
        if pin.account().provider != Provider::Dot || self.busy.contains_key(&id) {
            return Err(Error::Conflict);
        }
        let secret = pin
            .credential(&self.data, &self.credentials)?
            .ok_or(Error::MissingCredential)?;
        Ok((pin, secret))
    }

    pub(super) fn send_plain_dot_text(
        &mut self,
        id: Id,
        text: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let claim = (|| -> conclave::Result<_> {
            let (pin, secret) = self.capture_direct_text_worker(id)?;
            let row = Message::new(Role::User, text, None, Delivery::Sending)?;
            self.store
                .claim_dot_text_message(&mut self.data, id, row.clone())?;
            Ok((pin, secret, row))
        })();
        let (pin, secret, row) = match claim {
            Ok(claim) => claim,
            Err(e) => {
                self.status = format!("Send blocked: {e}");
                cx.notify();
                return;
            }
        };
        self.restored_draft = None;
        self.composer.update(cx, |s, cx| s.set_value("", w, cx));
        self.launch_claimed_dot_text(pin, row, secret, false, cx);
    }

    /// Both callers already committed the exact Sending row synchronously,
    /// with a pin captured before that claim. Register the same cancellation
    /// witness before any transport. Send exactly one immutable row rather
    /// than a mutable conversation-wide history selection.
    pub(super) fn launch_claimed_dot_text(
        &mut self,
        pin: WorkerRoutePin,
        row: Message,
        secret: Zeroizing<String>,
        queued: bool,
        cx: &mut Context<Self>,
    ) {
        let id = pin.account().id;
        if self.busy.contains_key(&id)
            || self
                .data
                .messages(id)
                .iter()
                .filter(|message| message.id == row.id)
                .ne(std::iter::once(&row))
            || pin
                .credential(&self.data, &self.credentials)
                .ok()
                .flatten()
                .is_none_or(|current| current.as_str() != secret.as_str())
        {
            self.status =
                "Text claim persisted; original worker could not be admitted. Do not retry.".into();
            cx.notify();
            return;
        }
        let flag = pin.cancellation();
        let target = pin.account().clone();
        self.busy.insert(id, flag.clone());
        if queued {
            self.unsent_dispatches
                .insert(id, (target.clone(), flag.clone()));
        }
        self.status = if queued {
            "Sending reviewed queued text • no automatic retries"
        } else {
            "Sending • no automatic retries"
        }
        .into();
        cx.notify();
        let wire_row = row.clone();
        let task = cx.background_executor().spawn(async move {
            Adapter::for_account(&target)?.send(
                &target,
                Some(secret.as_str()),
                std::slice::from_ref(&wire_row),
                wire_row.id,
                &flag,
            )
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.complete_claimed_dot_text(&pin, &row, result, queued);
                cx.notify();
            });
        })
        .detach();
    }

    /// No completion can clear a replacement lease or revive a consumed
    /// queued row. A genuine current challenge installs the ephemeral hold
    /// before disk retirement so a failed write cannot reopen automatic work.
    /// The core completion alone commits Unknown and pauses future slots.
    fn complete_claimed_dot_text(
        &mut self,
        pin: &WorkerRoutePin,
        row: &Message,
        result: conclave::Result<SendOutcome>,
        queued: bool,
    ) {
        let id = pin.account().id;
        let current = pin
            .require_current_callback(&self.data, &self.credentials, self.busy.get(&id))
            .is_ok();
        let challenge = self.data.current_dot_text_challenge_account(
            &self.credentials,
            pin,
            self.busy.get(&id),
            row,
            &result,
        );
        if let Some(account) = challenge
            && let Some(scope) =
                dot_challenge_hold::HoldScope::capture(&self.data, &self.credentials, account)
        {
            self.record_current_schedule_challenge(scope);
        }
        let completion = self.store.finish_dot_text_message(
            &mut self.data,
            &self.credentials,
            &mut self.busy,
            pin,
            row,
            result,
        );
        let status = match completion {
            Ok(report) => {
                if queued
                    && self
                        .unsent_dispatches
                        .get(&id)
                        .is_some_and(|(target, lease)| {
                            target == pin.account() && pin.owns_lease(Some(lease))
                        })
                {
                    self.unsent_dispatches.remove(&id);
                }
                if let Some(account) = report.challenge_account {
                    self.dot_challenge_holds.schedule_pause_committed(account);
                    "Text delivery Unknown; Dot challenge reported. Future schedules for this account are paused. Complete manual verification if requested; no retry.".into()
                } else if report.delivery == Delivery::Accepted {
                    if queued {
                        "Queued text accepted • not a reply"
                    } else {
                        "Accepted by provider. Refresh history for replies."
                    }
                    .into()
                } else {
                    "Text delivery Unknown • never automatically retried".into()
                }
            }
            Err(e) if challenge.is_some() => format!(
                "Dot challenge reported; pause not saved: {e}. Automatic schedules are blocked this session. Explicitly pause enabled schedules before closing or restarting; no retry."
            ),
            Err(e) => format!("Text completion could not be persisted: {e}. Do not retry."),
        };
        // An old callback may still retire only its own original row Unknown;
        // it must not overwrite the status of another route or replacement.
        if current && self.selection == Selection::Account(id) {
            self.status = status;
        }
    }
}
