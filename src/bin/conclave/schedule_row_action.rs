//! Painted schedule commands authorize one exact row and direction, not a
//! toggle of whatever state happens to be current when the callback arrives.
use super::*;
use conclave::{
    MemberEpoch, active_route::RouteUse, room_ownership::RoomOwner, schedule::Schedule,
};

#[derive(Clone, PartialEq, Eq)]
enum ScheduleRowCommand {
    Pause,
    Resume,
    Rearm { delay: String },
    ManualRun,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct ScheduleRowActionPin {
    original: Arc<Schedule>,
    view_generation: Id,
    route_generation: Id,
    account: Option<Account>,
    owner: Option<(RoomOwner, Option<MemberEpoch>)>,
    credential_generation: Option<Id>,
    command: ScheduleRowCommand,
}

impl View {
    fn schedule_row_owner(&self, id: Id) -> Option<(RoomOwner, Option<MemberEpoch>)> {
        let owner = self.data.room_owner(id).ok()?;
        let epoch = match owner {
            RoomOwner::Direct => None,
            RoomOwner::Group(room) => Some(
                self.data
                    .rooms
                    .iter()
                    .find(|r| r.id == room)?
                    .member_epoch(id)
                    .ok()?,
            ),
        };
        Some((owner, epoch))
    }

    fn schedule_row_action_scope(&self, row: &Schedule, command: &ScheduleRowCommand) -> bool {
        self.schedule_review_scope_active()
            && match command {
                // Pausing must remain possible even when the account is
                // unavailable or already has an in-flight claim.
                ScheduleRowCommand::Pause => row.next_at_ms.is_some(),
                ScheduleRowCommand::Resume => {
                    !self.dot_challenge_holds.blocks_schedule(row.target.id)
                        && row.next_at_ms.is_none()
                        && self.schedule_calendar.is_none()
                        && self.schedule_edit.is_none()
                        && self.schedule_timing_edit.is_none()
                        && row.calendar_available()
                        && !row.pending()
                        && (row.is_recurring() || row.can_resume_absolute(conclave::now_ms()))
                        && self
                            .data
                            .active_account_for(&row.target, RouteUse::Direct)
                            .is_ok()
                }
                ScheduleRowCommand::ManualRun => {
                    !self.dot_challenge_holds.blocks_schedule(row.target.id)
                        && row.next_at_ms.is_some()
                        && self.schedule_edit.is_none()
                        && self.schedule_timing_edit.is_none()
                        && self.schedule_calendar.is_none()
                        && row.absolute_once.is_none()
                        && row.calendar_available()
                        && !row.pending()
                        && !self.schedule_route_busy(row.target.id)
                        && self
                            .data
                            .active_account_for(&row.target, RouteUse::Direct)
                            .is_ok()
                }
                ScheduleRowCommand::Rearm { .. } => {
                    !self.dot_challenge_holds.blocks_schedule(row.target.id)
                        && self.schedule_calendar.is_none()
                        && self.schedule_edit.is_none()
                        && self.schedule_timing_edit.is_none()
                        && row.next_at_ms.is_none()
                        && !row.is_recurring()
                        && row.absolute_once.is_none()
                        && row.history.is_empty()
                        && self
                            .data
                            .active_account_for(&row.target, RouteUse::Direct)
                            .is_ok()
                }
            }
    }

    fn schedule_row_action_pin(
        &self,
        original: &Schedule,
        command: ScheduleRowCommand,
    ) -> Option<ScheduleRowActionPin> {
        self.schedule_row_action_scope(original, &command)
            .then(|| ScheduleRowActionPin {
                original: Arc::new(original.clone()),
                view_generation: self.schedule_name_edit_route_generation,
                route_generation: self.schedule_row_action_generation,
                account: self.data.account(original.target.id).ok().cloned(),
                owner: self.schedule_row_owner(original.target.id),
                credential_generation: self.credentials.generation(original.target.id),
                command,
            })
    }

    pub(super) fn schedule_toggle_pin(&self, row: &Schedule) -> Option<ScheduleRowActionPin> {
        self.schedule_row_action_pin(
            row,
            if row.next_at_ms.is_some() {
                ScheduleRowCommand::Pause
            } else {
                ScheduleRowCommand::Resume
            },
        )
    }

    pub(super) fn schedule_rearm_pin(
        &self,
        row: &Schedule,
        cx: &App,
    ) -> Option<ScheduleRowActionPin> {
        self.schedule_row_action_pin(
            row,
            ScheduleRowCommand::Rearm {
                delay: self.schedule_delay.read(cx).value().to_string(),
            },
        )
    }

    pub(super) fn schedule_manual_pin(&self, row: &Schedule) -> Option<ScheduleRowActionPin> {
        self.schedule_row_action_pin(row, ScheduleRowCommand::ManualRun)
    }

    // The only GUI path to a manual enabled run reaches this method after
    // validating the painted snapshot, account, owner, credential and view.
    fn claim_manual_schedule_row(&mut self, row: &Schedule, cx: &mut Context<Self>) {
        let aid = row.target.id;
        let available = self.credentials.contains(aid)
            || (row.target.provider == Provider::Hermes
                && row.target.base_url.starts_with("http://127.0.0.1:"));
        let busy = self.schedule_route_busy(aid);
        match self
            .store
            .claim_manual(&mut self.data, row.id, conclave::now_ms(), busy, available)
        {
            Ok(dispatch) => {
                self.schedule_row_action_generation = Id::new_v4();
                self.dispatch_schedule(dispatch, cx);
            }
            Err(e) => {
                self.status = format!("Manual schedule blocked: {e}");
                cx.notify();
            }
        }
    }

    pub(super) fn execute_schedule_row_action(
        &mut self,
        pin: &ScheduleRowActionPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(current) = self.data.schedules.iter().find(|s| s.id == pin.original.id) else {
            return;
        };
        if !self.schedule_review_action_allowed(w, cx)
            || self
                .schedule_row_action_pin(current, pin.command.clone())
                .as_ref()
                != Some(pin)
            || matches!(&pin.command, ScheduleRowCommand::Rearm { delay }
                if self.schedule_delay.read(cx).value().as_ref() != delay.as_str())
        {
            return;
        }
        if pin.command == ScheduleRowCommand::ManualRun {
            self.claim_manual_schedule_row(&pin.original, cx);
            return;
        }
        let result = (|| -> conclave::Result<()> {
            let mut next = self.data.clone();
            match &pin.command {
                ScheduleRowCommand::ManualRun => return Err(Error::Conflict),
                ScheduleRowCommand::Pause => next.pause_schedule(pin.original.id)?,
                ScheduleRowCommand::Resume => {
                    next.resume_schedule(pin.original.id, conclave::now_ms())?
                }
                ScheduleRowCommand::Rearm { delay } => {
                    let delay = delay
                        .trim()
                        .parse()
                        .map_err(|_| Error::Invalid("delay minutes"))?;
                    next.rearm_once_schedule(pin.original.id, conclave::now_ms(), delay)?;
                }
            }
            self.store.save(&next)?;
            self.data = next;
            if pin.command == ScheduleRowCommand::Pause {
                self.dot_challenge_holds
                    .explicit_pause_saved(&self.data, pin.original.target.id);
            }
            Ok(())
        })();
        self.status = match result {
            Ok(()) => {
                self.reconcile_local_drafts();
                match &pin.command {
                    ScheduleRowCommand::ManualRun => {
                        unreachable!("manual run is dispatched separately")
                    }
                    ScheduleRowCommand::Pause => {
                        "Schedule paused; any in-flight dispatch is unchanged."
                    }
                    ScheduleRowCommand::Resume => "Schedule resumed for a future slot.",
                    ScheduleRowCommand::Rearm { .. } => {
                        "One-time schedule reauthorized for a new future slot."
                    }
                }
                .into()
            }
            Err(e) => e.to_string(),
        };
        cx.notify();
    }
}
