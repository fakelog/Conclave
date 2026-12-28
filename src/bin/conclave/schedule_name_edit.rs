//! Exact local schedule name/prompt edit. No provider operation, no dispatch,
//! no retiming and no account repinning.
use super::*;
use conclave::{
    MemberEpoch, active_route::RouteUse, room_ownership::RoomOwner, schedule::Schedule,
};

/// The painted list action is scoped to the complete original row, including
/// terminal run history/next slot, exact Management account and ownership.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct ScheduleNameEditOpenPin {
    route_generation: Id,
    original: Arc<Schedule>,
    owner: RoomOwner,
    epoch: Option<MemberEpoch>,
    credential_generation: Option<Id>,
}

pub(super) struct ScheduleNameEditSession {
    opening: ScheduleNameEditOpenPin,
    id: Id,
    revision: Id,
    observed_name: String,
    observed_prompt: String,
    expired: bool,
}

/// Save and Cancel are commands for one painted edit form, not for whatever
/// schedule or text happens to occupy the shared editor later.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct ScheduleNameEditActionPin {
    id: Id,
    revision: Id,
    name: String,
    prompt: String,
}

impl View {
    fn schedule_name_edit_scope(&self) -> bool {
        self.schedule_review_scope_active()
            && self.schedule_timing_edit.is_none()
            && self.schedule_calendar.is_none()
    }
    fn schedule_name_edit_original_current(&self, pin: &ScheduleNameEditOpenPin) -> bool {
        let original = pin.original.as_ref();
        if self.schedule_name_edit_route_generation != pin.route_generation
            || self.data.schedules.iter().find(|s| s.id == original.id) != Some(original)
            || original.pending()
            || (!original.is_recurring() && !original.history.is_empty())
            || self.credentials.generation(original.target.id) != pin.credential_generation
        {
            return false;
        }
        let Ok(active) = self
            .data
            .active_account_for(&original.target, RouteUse::Management)
        else {
            return false;
        };
        let epoch = match active.owner() {
            RoomOwner::Direct => None,
            RoomOwner::Group(room) => {
                let Some(epoch) = self
                    .data
                    .rooms
                    .iter()
                    .find(|r| r.id == room)
                    .and_then(|r| r.member_epoch(original.target.id).ok())
                else {
                    return false;
                };
                Some(epoch)
            }
        };
        active.owner() == pin.owner && epoch == pin.epoch
    }
    pub(super) fn schedule_name_edit_open_pin(
        &self,
        original: &Schedule,
    ) -> Option<ScheduleNameEditOpenPin> {
        if !self.schedule_name_edit_scope()
            || self.schedule_edit.is_some()
            || original.pending()
            || (!original.is_recurring() && !original.history.is_empty())
        {
            return None;
        }
        let active = self
            .data
            .active_account_for(&original.target, RouteUse::Management)
            .ok()?;
        let epoch = match active.owner() {
            RoomOwner::Direct => None,
            RoomOwner::Group(room) => Some(
                self.data
                    .rooms
                    .iter()
                    .find(|r| r.id == room)?
                    .member_epoch(original.target.id)
                    .ok()?,
            ),
        };
        Some(ScheduleNameEditOpenPin {
            route_generation: self.schedule_name_edit_route_generation,
            original: Arc::new(original.clone()),
            owner: active.owner(),
            epoch,
            credential_generation: self.credentials.generation(original.target.id),
        })
    }
    pub(super) fn begin_schedule_name_edit(
        &mut self,
        pin: &ScheduleNameEditOpenPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.schedule_name_edit_scope()
            || self.schedule_edit.is_some()
            || !self.schedule_name_edit_original_current(pin)
            || !self.schedule_review_action_allowed(w, cx)
        {
            return;
        }
        let name = pin.original.name.clone();
        let prompt = pin.original.prompt.clone();
        self.schedule_edit = Some(ScheduleNameEditSession {
            opening: pin.clone(),
            id: Id::new_v4(),
            revision: Id::new_v4(),
            observed_name: name.clone(),
            observed_prompt: prompt.clone(),
            expired: false,
        });
        self.schedule_name
            .update(cx, |i, cx| i.set_value(name, w, cx));
        self.schedule_prompt
            .update(cx, |i, cx| i.set_value(prompt, w, cx));
        self.schedule_create_review = None;
        self.schedule_calendar = None;
        self.status = "Editing pinned local schedule: saving will pause future sends.".into();
        cx.notify();
    }
    pub(super) fn schedule_name_edit_form_changed(&mut self, cx: &App) {
        let Some(session) = self.schedule_edit.as_mut() else {
            return;
        };
        let name = self.schedule_name.read(cx).value().to_string();
        let prompt = self.schedule_prompt.read(cx).value().to_string();
        if session.observed_name != name || session.observed_prompt != prompt {
            session.observed_name = name;
            session.observed_prompt = prompt;
            session.revision = Id::new_v4();
        }
    }
    pub(super) fn schedule_name_edit_action_pin(
        &self,
        cx: &App,
    ) -> Option<ScheduleNameEditActionPin> {
        let session = self.schedule_edit.as_ref()?;
        Some(ScheduleNameEditActionPin {
            id: session.id,
            revision: session.revision,
            name: self.schedule_name.read(cx).value().to_string(),
            prompt: self.schedule_prompt.read(cx).value().to_string(),
        })
    }
    fn schedule_name_edit_action_current(
        &self,
        pin: &ScheduleNameEditActionPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.schedule_name_edit_scope()
            && self.schedule_review_action_allowed(w, cx)
            && self.schedule_name_edit_action_pin(cx).as_ref() == Some(pin)
    }
    fn schedule_name_edit_save_current(&self) -> bool {
        self.schedule_name_edit_scope()
            && self.schedule_edit.as_ref().is_some_and(|session| {
                !session.expired && self.schedule_name_edit_original_current(&session.opening)
            })
    }
    /// Ownership/credential/row changes invalidate the original permanently
    /// while preserving text for explicit cancellation. Rendering never
    /// changes the form revision or reauthorizes a stale original.
    pub(super) fn reconcile_schedule_name_edit(&mut self) {
        if self.schedule_edit.as_ref().is_some_and(|session| {
            !session.expired && !self.schedule_name_edit_original_current(&session.opening)
        }) && let Some(session) = self.schedule_edit.as_mut()
        {
            session.expired = true;
        }
    }
    /// On actual departure invalidate painted list/open actions too; do not
    /// clear an unrelated creation form when no name/prompt edit is open.
    pub(super) fn invalidate_schedule_name_edit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.schedule_name_edit_route_generation = Id::new_v4();
        if self.schedule_edit.take().is_some() {
            self.schedule_name
                .update(cx, |i, cx| i.set_value("", w, cx));
            self.schedule_prompt
                .update(cx, |i, cx| i.set_value("", w, cx));
            cx.notify();
        }
    }
    pub(super) fn cancel_schedule_name_edit(
        &mut self,
        pin: &ScheduleNameEditActionPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.schedule_name_edit_action_current(pin, w, cx) {
            self.invalidate_schedule_name_edit(w, cx);
        }
    }
    pub(super) fn save_schedule_name_edit(
        &mut self,
        pin: &ScheduleNameEditActionPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.schedule_name_edit_action_current(pin, w, cx) {
            return;
        }
        if !self.schedule_name_edit_save_current() {
            self.reconcile_schedule_name_edit();
            self.status =
                "Original schedule changed. Nothing saved or paused; cancel and reopen the edit."
                    .into();
            cx.notify();
            return;
        }
        let result = (|| -> conclave::Result<()> {
            let session = self.schedule_edit.as_ref().ok_or(Error::Conflict)?;
            let mut next = self.data.clone();
            next.edit_schedule(session.opening.original.id, &pin.name, &pin.prompt)?;
            self.store.save(&next)?;
            self.data = next;
            Ok(())
        })();
        self.status = match result {
            Ok(()) => {
                self.invalidate_schedule_name_edit(w, cx);
                "Edited and paused. Review the new prompt, then explicitly resume.".into()
            }
            Err(e) => e.to_string(),
        };
        cx.notify();
    }
    pub(super) fn schedule_name_edit_button(
        &self,
        schedule: &Schedule,
        cx: &mut Context<Self>,
    ) -> Button {
        let pin = self.schedule_name_edit_open_pin(schedule);
        Button::new(SharedString::from(format!(
            "edit-local-schedule-{}",
            schedule.id
        )))
        .label("Edit name/prompt")
        .disabled(pin.is_none())
        .on_click(cx.listener(move |this, _, w, cx| {
            if let Some(pin) = pin.as_ref() {
                this.begin_schedule_name_edit(pin, w, cx);
            }
        }))
    }
    pub(super) fn schedule_name_edit_controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let pin = self.schedule_name_edit_action_pin(cx);
        let save_pin = pin.clone();
        let current = self.schedule_name_edit_save_current();
        v_flex().gap_1().when_some(self.schedule_edit.as_ref(), |panel, session| {
            let original = &session.opening.original;
            panel
                .child(div().text_xs().child(format!("Editing {} → {} · {}. Target and recurrence remain pinned.", original.name, original.target.name, original.recurrence_label())))
                .when(!current, |panel| panel.child(div().text_xs().child("Original schedule changed or unavailable. Cancel and reopen; no changes applied.")))
                .child(h_flex().gap_2()
                    .child(Button::new("save-schedule-edit").label("Save edit and pause").primary()
                        .disabled(!current || save_pin.is_none())
                        .on_click(cx.listener(move |this, _, w, cx| if let Some(pin)=save_pin.as_ref(){ this.save_schedule_name_edit(pin, w, cx); })))
                    .child(Button::new("cancel-schedule-edit").label("Cancel edit")
                        .disabled(pin.is_none())
                        .on_click(cx.listener(move |this, _, w, cx| if let Some(pin)=pin.as_ref(){ this.cancel_schedule_name_edit(pin, w, cx); }))))
        })
    }
}
