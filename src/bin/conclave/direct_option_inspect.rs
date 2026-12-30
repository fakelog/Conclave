//! One explicit, ephemeral check of an exact visible passive Dot question.
use super::direct_copy::DirectOptionInspectPin;
use super::*;
use conclave::{
    active_route::{RouteUse, WorkerRoutePin},
    dot_option_inspect::{OptionInspectObservation, OptionInspectReview},
};
use gpui_kit::component::{WindowExt as _, dialog::DialogId};

enum Phase {
    Review(OptionInspectReview),
    Loading,
    Observed(OptionInspectObservation),
    Failed,
}
pub(super) struct OptionDialog {
    id: Id,
    handle: DialogId,
    focus: FocusHandle,
    _focus_out: Subscription,
    pin: DirectOptionInspectPin,
    phase: Phase,
}
pub(super) struct OptionWorker {
    id: Id,
    pin: DirectOptionInspectPin,
    cancel: Arc<AtomicBool>,
}
#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
pub(super) struct OptionTestCompletion {
    id: Id,
    route: WorkerRoutePin,
    result: conclave::Result<OptionInspectObservation>,
}
impl Drop for OptionWorker {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
impl View {
    pub(super) fn direct_option_inspect_admission(&self, id: Id) -> bool {
        self.direct_option_worker.is_none()
            && self.direct_task_worker.is_none()
            && self.direct_task_inspect.is_none()
            && self.workbench_page == WorkbenchPage::Chat
            && self.dot_pane == DotPane::Chat
            && !self.busy.contains_key(&id)
            && self.selected_export_dialog.is_none()
            && self.prompt_fill.is_none()
            && self.restored_draft.is_none()
            && self.dot_picker_request.is_none()
            && !self.mixed_attachment_active()
            && self.direct_attachment_button_enabled(id)
    }
    // Admission uses the existing history-idle gate, excluding live/watch/
    // history/native work for the exact owner and aliases. Our busy lease
    // blocks their starts, route/workspace edits, credential replacement
    // and lifecycle/ownership mutations until the exact callback retires.
    // Loading retains the exact local row/account pin and credential
    // generation. Re-prepare also detects a new conflicting remote row.
    fn option_scope_current(&self, pin: &DirectOptionInspectPin, cx: &App) -> bool {
        self.workbench_page == WorkbenchPage::Chat
            && self.dot_pane == DotPane::Chat
            && self.direct_reader.is_none()
            && !self.vault_busy
            && conclave::room_dispatch_fence::require_direct_write_idle(
                &self.data,
                pin.account_id(),
            )
            .is_ok()
            && self.data.account(pin.account_id()).is_ok_and(|account| {
                !self
                    .data
                    .accounts
                    .iter()
                    .any(|other| conclave::room_dispatch_fence::dot_alias(account, other))
            })
            && self.resolve_current_option_row(pin, cx).is_some()
            && OptionInspectReview::prepare(
                &self.data,
                &self.credentials,
                pin.account_id(),
                pin.message_id(),
            )
            .is_ok()
    }
    fn option_dialog_current(&self, id: Id, cx: &App) -> bool {
        self.direct_option_inspect.as_ref().is_some_and(|dialog| {
            dialog.id == id
                && self.option_scope_current(&dialog.pin, cx)
                && match &dialog.phase {
                    Phase::Review(review) => review.matches_current(&self.data, &self.credentials),
                    Phase::Observed(observed) => {
                        observed.matches_current(&self.data, &self.credentials)
                    }
                    Phase::Loading | Phase::Failed => true,
                }
        })
    }
    pub(super) fn open_direct_option_inspect(
        &mut self,
        pin: &DirectOptionInspectPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let aid = pin.account_id();
        if self.direct_option_inspect.is_some()
            || !self.direct_option_inspect_admission(aid)
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || w.has_active_prompt()
            || self.resolve_current_option_row(pin, cx).is_none()
        {
            return false;
        }
        let Ok(review) =
            OptionInspectReview::prepare(&self.data, &self.credentials, aid, pin.message_id())
        else {
            return false;
        };
        let id = review.id();
        let previous_focus = w.focused(cx);
        let weak = cx.weak_entity();
        let handle = w.open_dialog(cx, move |dialog, window, app| {
            let body = weak.upgrade().map(|entity| {
                entity.update(app, |v, cx| {
                    if !v.option_dialog_current(id, cx) {
                        return div().into_any_element();
                    }
                    v.option_inspect_body(id, cx).into_any_element()
                })
            });
            let close = weak.clone();
            dialog
                .title("Check question")
                .width((window.viewport_size().width - px(48.)).clamp(px(280.), px(544.)))
                .overlay_closable(false)
                .child(body.unwrap_or_else(|| div().into_any_element()))
                .on_close(move |_, _, app| {
                    let _ = close.update(app, |v, cx| {
                        if v.direct_option_inspect.as_ref().is_some_and(|d| d.id == id) {
                            v.direct_option_inspect = None;
                            v.cancel_direct_option_worker();
                            cx.notify();
                        }
                    });
                })
        });
        let Some(focus) = w.focused(cx).filter(|f| previous_focus.as_ref() != Some(f)) else {
            w.close_dialog_by_id(handle, cx);
            return false;
        };
        // The stock dialog owns focus. Generic window focus-out is observed
        // at draw; controllable route/settings/search mutations cancel before
        // changing scope, and every callback rechecks the live focus.
        let focus_out = cx.on_focus_out(&focus, w, move |v, _, w, cx| {
            if v.direct_option_inspect
                .as_ref()
                .is_some_and(|d| d.id == id && matches!(d.phase, Phase::Loading))
            {
                v.close_option_inspect(id, w, cx);
            }
        });
        self.direct_option_inspect = Some(OptionDialog {
            id,
            handle,
            focus,
            _focus_out: focus_out,
            pin: pin.clone(),
            phase: Phase::Review(review),
        });
        cx.notify();
        true
    }
    fn option_inspect_body(&self, id: Id, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.direct_option_inspect.as_ref().expect("current dialog");
        let name = self
            .data
            .account(state.pin.account_id())
            .map(|a| a.name.clone())
            .unwrap_or_default();
        let colors = cx.theme().color_tokens();
        let mut body = v_flex()
            .gap_3()
            .w_full()
            .min_w_0()
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child("One question in the selected assistant message."),
            );
        let label = if matches!(state.phase, Phase::Loading) {
            "Cancel"
        } else {
            "Close"
        };
        match &state.phase {
            Phase::Review(_) => {
                body = body.child(div().text_sm().child("Inspect once reads this question and up to eight pages of its replies, then checks the question again. Nothing is sent or changed. No automatic refresh."));
            }
            Phase::Loading => body = body.child(div().text_sm().child("Checking question…")),
            Phase::Observed(observed) => {
                let label = match observed.status() {
                    conclave::dot_option_inspect::QuestionObservation::NoSelectionObservedInCheckedReplies => "No matching selection observed in checked replies",
                    status => status.label(),
                };
                body = body
                    .child(div().id("option-inspect-status").text_sm().child(label.test_text(label)).test_support())
                    .child(div().text_xs().text_color(colors.muted_foreground).child("One-time observation, not an indication that this question can be answered."));
            }
            Phase::Failed => {
                body = body.child(
                    div()
                        .id("option-inspect-status")
                        .text_sm()
                        .child(
                            "Unable to verify this question or complete the reply check."
                                .test_text(
                                    "Unable to verify this question or complete the reply check.",
                                ),
                        )
                        .test_support(),
                )
            }
        }

        body.child(
            h_flex()
                .gap_2()
                .justify_end()
                .flex_wrap()
                .child(
                    Button::new("option-inspect-close")
                        .label(label)
                        .outline()
                        .on_click(cx.listener(move |v, _, w, cx| {
                            v.close_option_inspect(id, w, cx);
                        })),
                )
                .when(matches!(state.phase, Phase::Review(_)), |row| {
                    row.child(
                        Button::new("option-inspect-confirm")
                            .primary()
                            .label("Inspect once")
                            .disabled(!self.direct_option_inspect_admission(state.pin.account_id()))
                            .on_click(cx.listener(move |v, _, w, cx| {
                                v.confirm_option_inspect(id, w, cx);
                            })),
                    )
                }),
        )
    }
    fn option_action_current(&self, id: Id, w: &mut Window, cx: &mut Context<Self>) -> bool {
        self.option_dialog_current(id, cx)
            && w.has_active_dialog(cx)
            && !w.has_active_sheet(cx)
            && !w.has_active_prompt()
            && self
                .direct_option_inspect
                .as_ref()
                .is_some_and(|d| d.focus.contains_focused(w, cx))
    }
    fn confirm_option_inspect(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.option_action_current(id, w, cx) {
            return false;
        }
        let Some(d) = self
            .direct_option_inspect
            .as_ref()
            .filter(|d| matches!(d.phase, Phase::Review(_)))
        else {
            return false;
        };
        let pin = d.pin.clone();
        let aid = pin.account_id();
        if !self.direct_option_inspect_admission(aid) {
            return false;
        }
        let Ok(route) =
            WorkerRoutePin::capture(&self.data, &self.credentials, aid, RouteUse::Direct)
        else {
            return false;
        };
        let d = self.direct_option_inspect.as_mut().expect("current dialog");
        let Phase::Review(review) = std::mem::replace(&mut d.phase, Phase::Failed) else {
            return false;
        };
        let Ok(worker) = review
            .confirm(&self.data, &self.credentials, id, true)
            .and_then(|confirmed| confirmed.into_worker(&self.data, &self.credentials))
        else {
            cx.notify();
            return false;
        };
        let cancel = route.cancellation();
        self.busy.insert(aid, cancel.clone());
        self.direct_option_worker = Some(OptionWorker {
            id,
            pin: pin.clone(),
            cancel: cancel.clone(),
        });
        d.phase = Phase::Loading;
        cx.notify();
        // The desktop test binary cannot accidentally reach the real
        // provider through this feature, even with no fixture installed.
        #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
        {
            let result = match self.direct_option_test_root.take() {
                Some(root) => worker.read_for_desktop_fixture(root, &cancel),
                None => Err(conclave::Error::Cancelled),
            };
            self.direct_option_test_pending = Some(OptionTestCompletion { id, route, result });
        }
        #[cfg(not(all(test, feature = "desktop-smoke", target_os = "linux")))]
        {
            let job = cx.background_executor().spawn(async move {
                let result = worker.read(&cancel);
                (route, result)
            });
            cx.spawn_in(w, async move |weak, cx| {
                let (route, result) = job.await;
                let _ = weak.update_in(cx, |v, w, cx| {
                    v.finish_option_inspect(id, route, result, w, cx)
                });
            })
            .detach();
        }
        true
    }
    fn finish_option_inspect(
        &mut self,
        id: Id,
        route: WorkerRoutePin,
        result: conclave::Result<OptionInspectObservation>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Retire only our exact lease; a stale callback cannot clear a replacement.
        let same = self
            .direct_option_worker
            .as_ref()
            .is_some_and(|worker| worker.id == id && route.owns_lease(Some(&worker.cancel)));
        let current = route
            .retire_callback(&self.data, &self.credentials, &mut self.busy)
            .is_some_and(|r| r.is_ok());
        if !same {
            cx.notify();
            return;
        }
        self.direct_option_worker = None;
        if !current || !self.option_action_current(id, w, cx) {
            self.close_option_inspect(id, w, cx);
            cx.notify();
            return;
        }
        let Some(d) = self
            .direct_option_inspect
            .as_mut()
            .filter(|d| d.id == id && matches!(d.phase, Phase::Loading))
        else {
            cx.notify();
            return;
        };
        d.phase = match result {
            Ok(observed)
                if observed.account_id() == d.pin.account_id()
                    && observed.message_id() == d.pin.message_id()
                    && observed.matches_current(&self.data, &self.credentials) =>
            {
                Phase::Observed(observed)
            }
            _ => Phase::Failed,
        };
        cx.notify();
    }
    fn close_option_inspect(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .direct_option_inspect
            .as_ref()
            .is_some_and(|d| d.id == id)
            && let Some(d) = self.direct_option_inspect.take()
        {
            self.cancel_direct_option_worker();
            w.close_dialog_by_id(d.handle, cx);
            cx.notify();
        }
    }
    pub(super) fn cancel_option_if_scope_changed(&mut self, cx: &App) {
        if self
            .direct_option_worker
            .as_ref()
            .is_some_and(|worker| self.resolve_current_option_row(&worker.pin, cx).is_none())
        {
            self.cancel_direct_option_worker();
        }
    }
    pub(super) fn cancel_direct_option_worker(&mut self) {
        if let Some(worker) = self.direct_option_worker.as_ref() {
            worker.cancel.store(true, Ordering::Release);
        }
    }
    pub(super) fn cancel_direct_option_scope(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.direct_option_inspect.as_ref().map(|d| d.id) {
            self.close_option_inspect(id, w, cx);
        }
        self.cancel_direct_option_worker();
    }
    pub(super) fn invalidate_direct_option_scope(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let stale = self
            .direct_option_worker
            .as_ref()
            .is_some_and(|worker| !self.option_scope_current(&worker.pin, cx));
        let covered = self.direct_option_inspect.as_ref().is_some_and(|d| {
            matches!(d.phase, Phase::Loading)
                && (!w.has_active_dialog(cx)
                    || w.has_active_sheet(cx)
                    || w.has_active_prompt()
                    || !d.focus.contains_focused(w, cx))
        });
        if stale || covered {
            self.cancel_direct_option_worker();
        }
        if self
            .direct_option_inspect
            .as_ref()
            .is_some_and(|d| covered || !self.option_dialog_current(d.id, cx))
            && let Some(d) = self.direct_option_inspect.take()
        {
            self.cancel_direct_option_worker();
            w.defer(cx, move |w, cx| {
                w.close_dialog_by_id(d.handle, cx);
            });
        }
    }
}
