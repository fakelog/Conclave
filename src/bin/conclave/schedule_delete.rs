//! Confirm irreversible removal of one exact inactive local schedule/history.
use super::*;
use conclave::schedule::ScheduleDeleteReview;
use gpui_kit::component::{WindowExt as _, dialog::DialogId};

pub(super) struct ScheduleDeleteDialog {
    handle: DialogId,
    review: ScheduleDeleteReview,
}

impl View {
    pub(super) fn schedule_delete_scope_idle(&self) -> bool {
        self.selection == Selection::Schedules
            && !self.app_settings_open
            && !self.group_management
            && !self.adding
            && !self.room_creating
            && self.schedule_edit.is_none()
            && self.schedule_timing_edit.is_none()
            && self.schedule_calendar.is_none()
            && self.schedule_retarget_dialog.is_none()
            && self.command_palette.is_none()
            && self.workbench_tool.is_none()
    }

    pub(super) fn open_schedule_delete(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        if self.schedule_delete_dialog.is_some()
            || !self.schedule_delete_scope_idle()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
        {
            return;
        }
        let review = match ScheduleDeleteReview::prepare(&self.data, id) {
            Ok(review) => review,
            Err(e) => {
                self.status = format!("No local schedule deleted: {e}");
                cx.notify();
                return;
            }
        };
        let schedule = review.schedule();
        let title = format!("Delete local schedule \"{}\"?", schedule.name);
        let description = format!(
            "Account {} ({}) · {}\nThis permanently removes the local schedule and {} retained run records. Chat messages, account and credentials remain unchanged. No remote deletion.",
            schedule.target.name,
            schedule.target.id,
            schedule.recurrence_label(),
            schedule.history.len(),
        );
        let weak = cx.weak_entity();
        let opening_id = std::rc::Rc::new(std::cell::Cell::new(None));
        let close_id = opening_id.clone();
        let handle = w.open_alert_dialog(cx, move |dialog, _, app| {
            let Some(dialog_id) = close_id.get() else {
                return dialog;
            };
            let footer = weak.upgrade().map(|entity| {
                entity.update(app, |view, cx| {
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("schedule-delete-cancel")
                                .label("Cancel")
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.close_schedule_delete(dialog_id, w, cx)
                                })),
                        )
                        .child(
                            Button::new("schedule-delete-confirm")
                                .danger()
                                .label("Delete local schedule & history")
                                .disabled(!view.schedule_delete_current(dialog_id))
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.confirm_schedule_delete(dialog_id, w, cx)
                                })),
                        )
                        .into_any_element()
                })
            });
            let on_close = weak.clone();
            dialog
                .title(title.clone())
                .description(description.clone())
                .footer(footer.unwrap_or_else(|| div().into_any_element()))
                .on_close(move |_, _, app| {
                    let _ = on_close.update(app, |view, cx| {
                        if view
                            .schedule_delete_dialog
                            .as_ref()
                            .is_some_and(|d| d.handle == dialog_id)
                        {
                            view.schedule_delete_dialog = None;
                            cx.notify();
                        }
                    });
                })
        });
        opening_id.set(Some(handle));
        self.schedule_delete_dialog = Some(ScheduleDeleteDialog { handle, review });
        cx.notify();
    }

    fn schedule_delete_current(&self, handle: DialogId) -> bool {
        self.schedule_delete_scope_idle()
            && self
                .schedule_delete_dialog
                .as_ref()
                .is_some_and(|dialog| dialog.handle == handle && dialog.review.current(&self.data))
    }

    fn close_schedule_delete(&mut self, handle: DialogId, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .schedule_delete_dialog
            .as_ref()
            .is_some_and(|dialog| dialog.handle == handle)
        {
            self.schedule_delete_dialog = None;
            w.close_dialog_by_id(handle, cx);
            cx.notify();
        }
    }

    pub(super) fn close_schedule_delete_review(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(handle) = self
            .schedule_delete_dialog
            .as_ref()
            .map(|dialog| dialog.handle)
        {
            self.close_schedule_delete(handle, w, cx);
        }
    }

    fn confirm_schedule_delete(
        &mut self,
        handle: DialogId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.schedule_delete_current(handle) {
            self.status = "Schedule deletion review expired; nothing changed.".into();
            self.close_schedule_delete(handle, w, cx);
            return;
        }
        let Some(dialog) = self.schedule_delete_dialog.take() else {
            return;
        };
        let id = dialog.review.schedule().id;
        self.status = match self
            .store
            .confirm_schedule_delete(&mut self.data, dialog.review, true)
        {
            Ok(()) => {
                self.schedule_history_expanded.remove(&id);
                "Local schedule and run history deleted; chat preserved.".into()
            }
            Err(e) => format!("No local schedule deleted: {e}"),
        };
        w.close_dialog_by_id(handle, cx);
        cx.notify();
    }
}
