//! Explicit one-shot selection of a verified current Direct option, separate
//! from passive observations, ordinary messages and native tool approvals.
use super::direct_copy::DirectOptionInspectPin;
use super::*;
use conclave::{
    active_route::{RouteUse, WorkerRoutePin},
    dot_option_picker::{ObservedSelection, PassiveOptionPicker},
    dot_option_send::{OptionSendReview, OptionSendTransportCompletion},
};
use gpui_kit::component::{
    WindowExt as _,
    dialog::DialogId,
    radio::{Radio, RadioGroup},
};

enum Phase {
    Choosing(Option<Box<OptionSendReview>>),
    Sending,
    Recorded { receipt: bool },
    Unavailable,
    Failed,
}
pub(super) struct SendDialog {
    id: Id,
    handle: DialogId,
    focus: FocusHandle,
    _focus_out: Subscription,
    pin: DirectOptionInspectPin,
    phase: Phase,
}
pub(super) struct SendWorker {
    id: Id,
    pin: DirectOptionInspectPin,
    cancel: Arc<AtomicBool>,
}
#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
pub(super) struct SendTestCompletion {
    id: Id,
    route: WorkerRoutePin,
    completion: OptionSendTransportCompletion,
}
impl Drop for SendWorker {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

impl View {
    pub(super) fn direct_option_send_admission(&self, id: Id) -> bool {
        cfg!(target_os = "linux")
            && self.direct_option_send_worker.is_none()
            && self.direct_option_inspect.is_none()
            && self.direct_option_inspect_admission(id)
    }

    fn send_option_pin_current(&self, pin: &DirectOptionInspectPin, cx: &App) -> bool {
        self.workbench_page == WorkbenchPage::Chat
            && self.dot_pane == DotPane::Chat
            && self.direct_reader.is_none()
            && !self.vault_busy
            && self.data.account(pin.account_id()).is_ok_and(|a| {
                !self
                    .data
                    .accounts
                    .iter()
                    .any(|other| conclave::room_dispatch_fence::dot_alias(a, other))
            })
            && self.resolve_current_option_row(pin, cx).is_some_and(|row| {
                row.dot_observation
                    .as_ref()
                    .is_some_and(|o| o.unsupported_widget_entries.is_none_or(|n| n == 0))
            })
    }
    fn send_option_labels(&self, pin: &DirectOptionInspectPin, cx: &App) -> Option<&[String]> {
        if !self.send_option_pin_current(pin, cx) {
            return None;
        }
        let Some(PassiveOptionPicker::Observed {
            labels,
            selection: ObservedSelection::NoSelectionObserved,
        }) = conclave::dot_option_picker::current_direct_picker(
            &self.data,
            pin.account_id(),
            pin.message_id(),
        )
        else {
            return None;
        };
        Some(labels)
    }
    fn send_option_unreserved(&self, pin: &DirectOptionInspectPin, cx: &App) -> bool {
        self.resolve_current_option_row(pin, cx).is_some_and(|row| {
            self.data.account(pin.account_id()).is_ok_and(|a| {
                self.data
                    .option_send_journal()
                    .recorded_state(a, row)
                    .is_none()
            })
        })
    }
    fn send_option_dialog_current(&self, id: Id, cx: &App) -> bool {
        self.direct_option_send.as_ref().is_some_and(|d| {
            d.id == id
                && self.send_option_pin_current(&d.pin, cx)
                && (!matches!(d.phase, Phase::Choosing(_))
                    || self.send_option_unreserved(&d.pin, cx))
        })
    }
    fn send_option_action_current(&self, id: Id, w: &mut Window, cx: &mut Context<Self>) -> bool {
        self.send_option_dialog_current(id, cx)
            && w.has_active_dialog(cx)
            && !w.has_active_sheet(cx)
            && !w.has_active_prompt()
            && self
                .direct_option_send
                .as_ref()
                .is_some_and(|d| d.focus.contains_focused(w, cx))
    }
    pub(super) fn open_direct_option_send(
        &mut self,
        pin: &DirectOptionInspectPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.direct_option_send.is_some()
            || !self.direct_option_send_admission(pin.account_id())
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || w.has_active_prompt()
            || !self.send_option_unreserved(pin, cx)
            || self.send_option_labels(pin, cx).is_none()
        {
            return false;
        }
        let id = Id::new_v4();
        let previous_focus = w.focused(cx);
        let weak = cx.weak_entity();
        let handle = w.open_dialog(cx, move |dialog, window, app| {
            let body = weak.upgrade().map(|entity| {
                entity.update(app, |v, cx| {
                    if !v.send_option_dialog_current(id, cx) {
                        return div().into_any_element();
                    }
                    v.send_option_body(id, window, cx).into_any_element()
                })
            });
            let close = weak.clone();
            dialog
                .title("Choose option")
                .width((window.viewport_size().width - px(48.)).clamp(px(280.), px(544.)))
                .overlay_closable(false)
                .child(body.unwrap_or_else(|| div().into_any_element()))
                .on_close(move |_, _, app| {
                    let _ = close.update(app, |v, cx| {
                        if v.direct_option_send.as_ref().is_some_and(|d| d.id == id) {
                            v.direct_option_send = None;
                            v.cancel_direct_option_send_worker();
                            cx.notify();
                        }
                    });
                })
        });
        let Some(focus) = w.focused(cx).filter(|f| previous_focus.as_ref() != Some(f)) else {
            w.close_dialog_by_id(handle, cx);
            return false;
        };
        let focus_out = cx.on_focus_out(&focus, w, move |v, _, w, cx| {
            if v.direct_option_send.as_ref().is_some_and(|d| d.id == id) {
                v.close_option_send(id, w, cx);
            }
        });
        self.direct_option_send = Some(SendDialog {
            id,
            handle,
            focus,
            _focus_out: focus_out,
            pin: pin.clone(),
            phase: Phase::Choosing(None),
        });
        cx.notify();
        true
    }
    fn send_option_body(&self, id: Id, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.direct_option_send.as_ref().expect("current dialog");
        let name = self
            .data
            .account(state.pin.account_id())
            .map(|a| a.name.clone())
            .unwrap_or_default();
        let colors = cx.theme().color_tokens();
        let mut body = v_flex().gap_3().w_full().min_w_0().child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .child(name),
        );
        let mut review_id = None;
        match &state.phase {
            Phase::Choosing(review) => {
                let selected = review.as_ref().map(|r|usize::from(r.selected()));
                review_id=review.as_ref().map(|r|r.id());
                let labels = self.send_option_labels(&state.pin,cx).unwrap_or(&[]);
                let radio=RadioGroup::vertical("option-send-choices")
                    .selected_index(selected)
                    .children(labels.iter().enumerate().map(|(index,label)| {
                        Radio::new(SharedString::from(format!("option-send-choice-{id}-{index}")))
                            .label(format!("Option {}: {label}",index+1))
                    }))
                    .on_change(cx.listener(move |v,index,w,cx| {
                        if let Ok(index)=u8::try_from(*index) {
                            v.choose_option_send(id,index,w,cx);
                        }
                    }));
                body=body.child(div().text_sm().child("Choose one literal answer to this question. Nothing is sent until you confirm."))
                    .child(v_flex().id("option-send-choice-scroll").max_h((w.viewport_size().height-px(360.)).clamp(px(100.),px(260.))).overflow_y_scroll().gap_2().child(radio).when_some(review.as_ref(),|b,r| b.child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(format!("Selected option {}: {}",usize::from(r.selected())+1,r.literal())))))
                    .child(div().text_xs().text_color(colors.muted_foreground).child("One attempt only. The question is checked before sending but may change before the request reaches the server. No automatic retry or card update."));
            }
            Phase::Sending => body=body.child(div().text_sm().child("Checking and attempting the selected option…"))
                .child(div().text_xs().text_color(colors.muted_foreground).child("Cancel stops further work where possible. An already-started request cannot be recalled.")),
            Phase::Recorded { receipt } => {
                let text=if *receipt {"Submission receipt observed; delivery not verified. No retry."}else{"Attempt recorded; delivery not verified. No retry."};
                body=body.child(div().id("option-send-status").text_sm().child(text.test_text(text)).test_support());
            }
            Phase::Unavailable => body=body.child(div().id("option-send-status").text_sm().child("Option unavailable for a new reservation. Nothing sent.".test_text("Option unavailable for a new reservation. Nothing sent.")).test_support()),
            Phase::Failed => body=body.child(div().id("option-send-status").text_sm().child("Local reservation could not be retired. Restart Conclave to recover it as unconfirmed. No retry.".test_text("Local reservation could not be retired. Restart Conclave to recover it as unconfirmed. No retry.")).test_support()),
        }
        body.child(
            h_flex()
                .gap_2()
                .justify_end()
                .flex_wrap()
                .child(
                    Button::new("option-send-close")
                        .outline()
                        .label(if matches!(state.phase, Phase::Sending) {
                            "Cancel"
                        } else {
                            "Close"
                        })
                        .on_click(cx.listener(move |v, _, w, cx| v.close_option_send(id, w, cx))),
                )
                .when(matches!(state.phase, Phase::Choosing(_)), |r| {
                    r.child(
                        Button::new("option-send-confirm")
                            .primary()
                            .label("Send selected option")
                            .disabled(
                                review_id.is_none()
                                    || !self.direct_option_send_admission(state.pin.account_id()),
                            )
                            .on_click(cx.listener(move |v, _, w, cx| {
                                if let Some(review_id) = review_id {
                                    v.confirm_option_send(id, review_id, w, cx);
                                }
                            })),
                    )
                }),
        )
    }
    fn choose_option_send(
        &mut self,
        id: Id,
        index: u8,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.send_option_action_current(id, w, cx) {
            return false;
        }
        let Some(d) = self
            .direct_option_send
            .as_ref()
            .filter(|d| matches!(d.phase, Phase::Choosing(_)))
        else {
            return false;
        };
        if !self.direct_option_send_admission(d.pin.account_id()) {
            return false;
        }
        let review = OptionSendReview::prepare(
            &self.data,
            &self.credentials,
            d.pin.account_id(),
            d.pin.message_id(),
            index,
        );
        let ok = review.is_ok();
        self.direct_option_send
            .as_mut()
            .expect("current dialog")
            .phase = Phase::Choosing(review.ok().map(Box::new));
        cx.notify();
        ok
    }
    fn confirm_option_send(
        &mut self,
        id: Id,
        review_id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.send_option_action_current(id, w, cx) {
            return false;
        }
        let Some(d) = self
            .direct_option_send
            .as_ref()
            .filter(|d| matches!(&d.phase,Phase::Choosing(Some(r)) if r.id()==review_id))
        else {
            return false;
        };
        let pin = d.pin.clone();
        let aid = pin.account_id();
        if !self.direct_option_send_admission(aid) {
            return false;
        }
        let Ok(route) =
            WorkerRoutePin::capture(&self.data, &self.credentials, aid, RouteUse::Direct)
        else {
            return false;
        };
        let blocked = self.ownership_busy_ids();
        let Phase::Choosing(Some(review)) = std::mem::replace(
            &mut self
                .direct_option_send
                .as_mut()
                .expect("current dialog")
                .phase,
            Phase::Unavailable,
        ) else {
            return false;
        };
        let claim = match self.store.claim_option_selection(
            &mut self.data,
            &self.credentials,
            *review,
            review_id,
            true,
            &blocked,
        ) {
            Ok(claim) => claim,
            Err(_) => {
                cx.notify();
                return false;
            }
        };
        let admission =
            match self
                .store
                .admit_option_selection(&self.data, &self.credentials, claim, &blocked)
            {
                Ok(admission) => admission,
                Err(_) => {
                    self.direct_option_send
                        .as_mut()
                        .expect("current dialog")
                        .phase = Phase::Failed;
                    cx.notify();
                    return false;
                }
            };
        let cancel = route.cancellation();
        self.busy.insert(aid, cancel.clone());
        self.direct_option_send_worker = Some(SendWorker {
            id,
            pin,
            cancel: cancel.clone(),
        });
        self.direct_option_send
            .as_mut()
            .expect("current dialog")
            .phase = Phase::Sending;
        cx.notify();
        #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
        {
            let completion = admission
                .send_for_desktop_fixture(self.direct_option_send_test_root.take(), cancel);
            self.direct_option_send_test_pending = Some(SendTestCompletion {
                id,
                route,
                completion,
            });
        }
        #[cfg(not(all(test, feature = "desktop-smoke", target_os = "linux")))]
        {
            let job = cx.background_executor().spawn(async move {
                let completion = admission.send(cancel);
                (route, completion)
            });
            cx.spawn_in(w, async move |weak, cx| {
                let (route, completion) = job.await;
                let _ = weak.update_in(cx, |v, w, cx| {
                    v.finish_option_send(id, route, completion, w, cx)
                });
            })
            .detach();
        }
        true
    }
    fn finish_option_send(
        &mut self,
        id: Id,
        route: WorkerRoutePin,
        completion: OptionSendTransportCompletion,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let same = self
            .direct_option_send_worker
            .as_ref()
            .is_some_and(|worker| worker.id == id && route.owns_lease(Some(&worker.cancel)));
        let current = same
            && route
                .require_current_callback(
                    &self.data,
                    &self.credentials,
                    self.busy.get(&route.account().id),
                )
                .is_ok()
            && self.send_option_action_current(id, w, cx);
        let live_cancel = if current {
            self.busy.get(&route.account().id)
        } else {
            None
        };
        // Even a stale UI callback must retire its own durable attempt. Never
        // allow this callback to retire a replacement in-memory lease.
        let result = self.store.finish_option_transport(
            &mut self.data,
            &self.credentials,
            completion,
            live_cancel,
        );
        if same {
            let _ = route.retire_callback(&self.data, &self.credentials, &mut self.busy);
            self.direct_option_send_worker = None;
        }
        if !current {
            self.close_option_send(id, w, cx);
            cx.notify();
            return;
        }
        if let Some(d) = self
            .direct_option_send
            .as_mut()
            .filter(|d| d.id == id && matches!(d.phase, Phase::Sending))
        {
            d.phase = match result {
                Ok(result) => Phase::Recorded {
                    receipt: result.receipt_observed(),
                },
                Err(_) => Phase::Failed,
            };
        }
        cx.notify();
    }
    fn close_option_send(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        if self.direct_option_send.as_ref().is_some_and(|d| d.id == id)
            && let Some(d) = self.direct_option_send.take()
        {
            self.cancel_direct_option_send_worker();
            w.close_dialog_by_id(d.handle, cx);
            cx.notify();
        }
    }
    pub(super) fn cancel_option_send_if_scope_changed(&mut self, cx: &App) {
        if self
            .direct_option_send_worker
            .as_ref()
            .is_some_and(|worker| !self.send_option_pin_current(&worker.pin, cx))
        {
            self.cancel_direct_option_send_worker();
        }
    }
    pub(super) fn cancel_direct_option_send_worker(&mut self) {
        if let Some(worker) = self.direct_option_send_worker.as_ref() {
            worker.cancel.store(true, Ordering::Release);
        }
    }
    pub(super) fn cancel_direct_option_send_scope(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = self.direct_option_send.as_ref().map(|d| d.id) {
            self.close_option_send(id, w, cx);
        }
        self.cancel_direct_option_send_worker();
    }
    pub(super) fn invalidate_direct_option_send_scope(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_option_send_if_scope_changed(cx);
        let stale = self.direct_option_send.as_ref().is_some_and(|d| {
            !self.send_option_dialog_current(d.id, cx)
                || !w.has_active_dialog(cx)
                || w.has_active_sheet(cx)
                || w.has_active_prompt()
                || !d.focus.contains_focused(w, cx)
        });
        if stale && let Some(d) = self.direct_option_send.take() {
            self.cancel_direct_option_send_worker();
            w.defer(cx, move |w, cx| {
                w.close_dialog_by_id(d.handle, cx);
            });
        }
    }
}
