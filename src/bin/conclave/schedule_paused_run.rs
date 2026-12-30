//! Explicit one-shot run review for a paused recurring local schedule.
use super::*;
use conclave::schedule::{PausedScheduleRunConfirm, PausedScheduleRunReview, Schedule};
use gpui_kit::component::{WindowExt as _, dialog::DialogId};

pub(super) struct PausedScheduleRunDialog {
    handle: DialogId,
    review: PausedScheduleRunReview,
    stale: bool,
}

#[cfg(all(test, feature = "desktop-smoke"))]
impl PausedScheduleRunDialog {
    pub(super) fn review_id(&self) -> Id {
        self.review.id()
    }
}

impl View {
    fn paused_schedule_run_scope_idle(&self) -> bool {
        self.schedule_delete_scope_idle()
            && self.schedule_delete_dialog.is_none()
            && self.schedule_create_review.is_none()
            && self.schedule_timing_review.is_none()
            && !self.vault_busy
    }

    pub(super) fn paused_schedule_run_available(&self, s: &Schedule) -> bool {
        self.paused_schedule_run_scope_idle()
            && self.paused_schedule_run_dialog.is_none()
            && !self.dot_challenge_holds.blocks_schedule(s.target.id)
            && s.next_at_ms.is_none()
            && s.is_recurring()
            && s.absolute_once.is_none()
            && s.calendar_available()
            && !s.pending()
            && !self.schedule_route_busy(s.target.id)
            && self
                .data
                .active_account_for(&s.target, conclave::active_route::RouteUse::Direct)
                .is_ok()
            && (self.credentials.contains(s.target.id)
                || (s.target.provider == Provider::Hermes
                    && s.target.base_url.starts_with("http://127.0.0.1:")))
    }

    pub(super) fn open_paused_schedule_run(
        &mut self,
        sid: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.paused_schedule_run_scope_idle()
            || self.paused_schedule_run_dialog.is_some()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
        {
            return;
        }
        let Some(aid) = self
            .data
            .schedules
            .iter()
            .find(|s| s.id == sid)
            .map(|s| s.target.id)
        else {
            return;
        };
        if self.dot_challenge_holds.blocks_schedule(aid) {
            return;
        }
        let review = match PausedScheduleRunReview::prepare(
            &self.data,
            &self.credentials,
            sid,
            conclave::now_ms(),
            self.schedule_route_busy(aid),
        ) {
            Ok(review) => review,
            Err(e) => {
                self.status = format!("Paused schedule not run: {e}");
                cx.notify();
                return;
            }
        };
        let id = review.id();
        let weak = cx.weak_entity();
        let handle = w.open_dialog(cx, move |dialog, window, app| {
            let body = weak.upgrade().map(|entity| entity.update(app, |view, cx| {
                let Some(d) = view.paused_schedule_run_dialog.as_ref().filter(|d| d.review.id() == id) else {
                    return div().into_any_element();
                };
                let s = d.review.original();
                let route = &s.target;
                v_flex().gap_2()
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(s.name.clone()))
                    .child(div().text_xs().child(format!("Account {} ({}) · {}", route.name, route.id, route.provider.label())))
                    .when(route.provider == Provider::Dot, |p| p.child(div().text_xs().child(format!("Profile {} · Room {} · Workspace {}", route.remote_profile.as_deref().unwrap_or("unselected"), route.remote_room.as_deref().unwrap_or("unselected"), route.dot_account_id.as_deref().unwrap_or("default")))))
                    .when(!route.model.is_empty(), |p| p.child(div().text_xs().child(format!("Model {}", route.model))))
                    .child(div().text_xs().child(s.recurrence_label()))
                    .child(div().text_xs().text_color(cx.theme().muted_foreground).child("One manual prompt only. This schedule stays paused; no slot, catch-up or automatic retry."))
                    .child(div().id("paused-schedule-run-prompt").max_h(px(180.)).overflow_y_scroll().child(div().text_sm().child(s.prompt.clone().test_text(s.prompt.clone()))).test_support())
                    .when(!view.paused_schedule_run_current(id), |p| p.child(div().text_xs().child("Review expired or target busy. Cancel and review again; nothing will be sent.")))
                    .into_any_element()
            }));
            let footer = weak.upgrade().map(|entity| entity.update(app, |view, cx| {
                h_flex().gap_2()
                    .child(Button::new("paused-schedule-run-cancel").label("Cancel").on_click(cx.listener(move |this, _, w, cx| this.close_paused_schedule_run(id, w, cx))))
                    .child(Button::new("paused-schedule-run-confirm").label("Confirm one manual run").primary().disabled(!view.paused_schedule_run_current(id))
                        .on_click(cx.listener(move |this, _, w, cx| this.confirm_paused_schedule_run(id, w, cx))))
                    .into_any_element()
            }));
            let closing=weak.clone();
            dialog.title("Run paused schedule once")
                .width((window.viewport_size().width - px(48.)).clamp(px(300.), px(560.)))
                .overlay_closable(false)
                .child(body.unwrap_or_else(|| div().into_any_element()))
                .footer(footer.unwrap_or_else(|| div().into_any_element()))
                .on_close(move |_, _, app| {
                    let _ = closing.update(app, |v, cx| {
                        if v.paused_schedule_run_dialog.as_ref().is_some_and(|d| d.review.id() == id) {
                            v.paused_schedule_run_dialog = None;
                            cx.notify();
                        }
                    });
                })
        });
        self.paused_schedule_run_dialog = Some(PausedScheduleRunDialog {
            handle,
            review,
            stale: false,
        });
        cx.notify();
    }

    fn paused_schedule_run_current(&self, id: Id) -> bool {
        self.paused_schedule_run_scope_idle()
            && self.paused_schedule_run_dialog.as_ref().is_some_and(|d| {
                d.review.id() == id
                    && !self
                        .dot_challenge_holds
                        .blocks_schedule(d.review.original().target.id)
                    && !d.stale
                    && d.review.current(
                        &self.data,
                        &self.credentials,
                        conclave::now_ms(),
                        self.schedule_route_busy(d.review.original().target.id),
                    )
            })
    }

    // Mark permanently stale on observed changes, even if scope later returns
    // to the same account UUID/recurrence. Keep the review visible for Cancel.
    pub(super) fn invalidate_paused_schedule_run_review(&mut self) {
        if let Some(id) = self
            .paused_schedule_run_dialog
            .as_ref()
            .map(|d| d.review.id())
            && !self.paused_schedule_run_current(id)
            && let Some(d) = self.paused_schedule_run_dialog.as_mut()
        {
            d.stale = true;
        }
    }
    pub(super) fn close_current_paused_schedule_run(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = self
            .paused_schedule_run_dialog
            .as_ref()
            .map(|d| d.review.id())
        {
            self.close_paused_schedule_run(id, w, cx);
        }
    }
    pub(super) fn close_paused_schedule_run(
        &mut self,
        id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .paused_schedule_run_dialog
            .as_ref()
            .is_some_and(|d| d.review.id() == id)
            && let Some(d) = self.paused_schedule_run_dialog.take()
        {
            w.close_dialog_by_id(d.handle, cx);
            cx.notify();
        }
    }
    pub(super) fn confirm_paused_schedule_run(
        &mut self,
        id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || !self.paused_schedule_run_current(id)
        {
            self.status = "Paused run review expired; nothing sent.".into();
            cx.notify();
            return;
        }
        let Some(d) = self.paused_schedule_run_dialog.take() else {
            return;
        };
        let route_busy = self.schedule_route_busy(d.review.original().target.id);
        let result = self.store.confirm_paused_schedule_run(
            &mut self.data,
            &self.credentials,
            &mut self.busy,
            d.review,
            PausedScheduleRunConfirm {
                now_ms: conclave::now_ms(),
                route_busy,
                explicit_confirm: true,
            },
        );
        w.close_dialog_by_id(d.handle, cx);
        match result {
            Ok(Some(worker)) => self.spawn_schedule_worker(worker, cx),
            Ok(None) => {
                self.status =
                    "Paused manual claim retired Unknown before dispatch; no retry.".into();
                cx.notify();
            }
            Err(e) => {
                self.status = format!("Paused manual run blocked: {e}");
                cx.notify();
            }
        }
    }
}
