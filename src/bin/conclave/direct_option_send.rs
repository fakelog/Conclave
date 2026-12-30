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
    ChallengeRecorded,
    ChallengePauseUnconfirmed,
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
            Phase::ChallengeRecorded => {
                let text = "Option delivery Unknown. Dot challenge reported; future schedules for this account are paused. Complete verification in the official ChatGPT site if requested. No retry.";
                body=body.child(div().id("option-send-status").text_sm().child(text.test_text(text)).test_support());
            }
            Phase::ChallengePauseUnconfirmed => {
                let text = "Dot challenge reported; option delivery unconfirmed. Complete verification in the official ChatGPT site if requested. Schedule pause not saved or verified. Automatic schedules are blocked this session; explicitly pause enabled schedules before closing or restarting. No retry.";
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
        // Clone only the actual currently registered Arc, never a new
        // cancellation pointer. Install a session gate before the consumed
        // Store completion, so a failed durable pause remains fail-closed.
        let live_cancel = if current {
            self.busy.get(&route.account().id).cloned()
        } else {
            None
        };
        let challenge = completion.current_dot_challenge_account(
            &self.data,
            &self.credentials,
            live_cancel.as_ref(),
        );
        if let Some(account) = challenge
            && let Some(scope) =
                dot_challenge_hold::HoldScope::capture(&self.data, &self.credentials, account)
        {
            self.record_current_schedule_challenge(scope);
        }
        // Even a stale UI callback must retire its own durable attempt. Never
        // allow this callback to retire a replacement in-memory lease.
        let result = self.store.finish_option_transport(
            &mut self.data,
            &self.credentials,
            completion,
            live_cancel.as_ref(),
        );
        let challenge_committed = result
            .as_ref()
            .ok()
            .and_then(|report| report.challenge_account());
        if let Some(account) = challenge_committed {
            self.dot_challenge_holds.schedule_pause_committed(account);
        }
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
            d.phase = if challenge_committed.is_some() {
                Phase::ChallengeRecorded
            } else if challenge.is_some() {
                Phase::ChallengePauseUnconfirmed
            } else {
                match result {
                    Ok(result) => Phase::Recorded {
                        receipt: result.receipt_observed(),
                    },
                    Err(_) => Phase::Failed,
                }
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

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use conclave::dot_option_send::OptionSendState;
    use gpui_kit::test::TestWindowExt;
    use serde_json::{Value, json};
    use std::{
        cell::RefCell,
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        rc::Rc,
        thread,
        time::{Duration, Instant},
    };
    const PROFILE: &str = "fixture-option-send-profile";
    const ROOM: &str = "fixture-option-send-room";
    const WORKSPACE: &str = "fixture-option-send-workspace";
    const TOKEN: &str = "synthetic-option-send-token";
    const QUESTION: &str = "fixture-question";
    const ROOT: &str = "fixture-thread-root";
    const LITERAL: &str = "Literal option beta";
    fn card(id: &str, text: &str) -> Value {
        json!({"id":id,"room_id":ROOM,"account_id":WORKSPACE,"account_user_id":"fixture-dot-member","created_at":"2026-01-01T00:00:00Z","updated_at":"2026-01-01T00:00:09Z","reply_root_message_id":ROOT,"content":{"text":text},"message_metadata":{"option_picker":{"options":["Alpha",LITERAL],"selected":null}}})
    }
    fn transport() -> (url::Url, thread::JoinHandle<Id>) {
        transport_result(None)
    }
    fn transport_result(challenge: Option<bool>) -> (url::Url, thread::JoinHandle<Id>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let root = url::Url::parse(&format!(
            "http://{}/backend-api",
            listener.local_addr().unwrap()
        ))
        .unwrap();
        let server = thread::spawn(move || {
            let around =
                format!("/backend-api/messaging/rooms/{ROOM}/messages?limit=32&around={QUESTION}");
            let steps = [
                (
                    format!("/backend-api/tbo/{PROFILE}"),
                    json!({"id":PROFILE,"display_name":"Fixture","messaging_room_id":ROOM,"status":"active"}),
                ),
                (
                    format!("/backend-api/messaging/rooms/{ROOM}"),
                    json!({"id":ROOM,"type":"DM","app_source":"chatgpt:messaging","aeon_id":PROFILE,"members":[{"account_user_id":"fixture-dot-member","aeon_id":PROFILE},{"account_user_id":"fixture-human"}]}),
                ),
                (
                    around.clone(),
                    json!({"items":[card(QUESTION,"Literal private question")]}),
                ),
                (
                    format!(
                        "/backend-api/messaging/rooms/{ROOM}/messages?limit=32&reply_root_message_id={ROOT}"
                    ),
                    json!({"items":[],"prev_cursor":null}),
                ),
                (
                    around,
                    json!({"items":[card(QUESTION,"Literal private question")]}),
                ),
                (
                    format!("/backend-api/messaging/rooms/{ROOM}/messages"),
                    Value::Null,
                ),
            ];
            let mut observed = None;
            for (index, (path, response)) in steps.into_iter().enumerate() {
                let deadline = Instant::now() + Duration::from_secs(14);
                let mut stream = loop {
                    match listener.accept() {
                        Ok((stream, _)) => break stream,
                        Err(e)
                            if e.kind() == std::io::ErrorKind::WouldBlock
                                && Instant::now() < deadline =>
                        {
                            thread::sleep(Duration::from_millis(2))
                        }
                        Err(e) => panic!("missing synthetic request: {e}"),
                    }
                };
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut reader = BufReader::new(&mut stream);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let post = index == 5;
                assert_eq!(
                    line.trim(),
                    format!("{} {path} HTTP/1.1", if post { "POST" } else { "GET" })
                );
                let mut headers = BTreeMap::new();
                loop {
                    line.clear();
                    assert!(reader.read_line(&mut line).unwrap() > 0);
                    if line == "\r\n" {
                        break;
                    }
                    let (key, value) = line.split_once(':').unwrap();
                    assert!(
                        headers
                            .insert(key.to_ascii_lowercase(), value.trim().to_owned())
                            .is_none()
                    );
                }
                assert_eq!(
                    headers.get("authorization").map(String::as_str),
                    Some("Bearer synthetic-option-send-token")
                );
                assert_eq!(
                    headers.get("chatgpt-account-id").map(String::as_str),
                    Some(WORKSPACE)
                );
                assert_eq!(
                    headers
                        .get("x-openai-expected-account-id")
                        .map(String::as_str),
                    Some(WORKSPACE)
                );
                assert!(!headers.contains_key("cookie"));
                let length = headers
                    .get("content-length")
                    .map(|s| s.parse::<usize>().unwrap())
                    .unwrap_or(0);
                let mut raw = vec![0; length];
                reader.read_exact(&mut raw).unwrap();
                let reply = if post {
                    let body: Value = serde_json::from_slice(&raw).unwrap();
                    let id = Id::parse_str(body["request_id"].as_str().unwrap()).unwrap();
                    assert_eq!(
                        body,
                        json!({"content":{"text":LITERAL},"request_id":id.to_string(),"idempotency_token":id.to_string(),"reply_to":{"message_id":QUESTION},"message_metadata":{"option_picker":{"selection":1}}})
                    );
                    observed = Some(id);
                    json!({"id":"received-native-message","room_id":ROOM,"account_id":WORKSPACE,"account_user_id":"fixture-human","request_id":id.to_string(),"idempotency_token":id.to_string(),"reply_to":{"message_id":QUESTION},"reply_root_message_id":ROOT,"content":{"text":LITERAL},"message_metadata":{"option_picker":{"selection":1}}})
                } else {
                    assert_eq!(length, 0);
                    response
                };
                if post && let Some(marker) = challenge {
                    let field = if marker {
                        "cf-mitigated: challenge\r\n"
                    } else {
                        ""
                    };
                    write!(stream, "HTTP/1.1 403 Forbidden\r\n{field}Content-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                    continue;
                }
                let raw = serde_json::to_vec(&reply).unwrap();
                write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",raw.len()).unwrap();
                stream.write_all(&raw).unwrap();
            }
            assert!(matches!(listener.accept(),Err(e) if e.kind()==std::io::ErrorKind::WouldBlock));
            observed.unwrap()
        });
        (root, server)
    }
    #[::core::prelude::v1::test]
    fn native_direct_option_send_explicit_once_and_stale_review() {
        for retained in [false, true] {
            thread::Builder::new()
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise(retained))
                .unwrap()
                .join()
                .unwrap();
        }
    }
    fn exercise(retained: bool) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut account = Account::new(
            "Choice fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.remote_profile = Some(PROFILE.into());
        account.remote_room = Some(ROOM.into());
        account.dot_account_id = Some(WORKSPACE.into());
        let aid = account.id;
        data.add_account(account.clone()).unwrap();
        if retained {
            for n in 0..600 {
                data.append(
                    aid,
                    Message::new(
                        Role::User,
                        format!("Earlier local row {n}"),
                        None,
                        Delivery::Accepted,
                    )
                    .unwrap(),
                )
                .unwrap();
            }
        }
        let spare = data
            .append(
                aid,
                conclave::dot::verified_message_for_desktop_fixture(
                    &account,
                    &card("fixture-spare", "Spare local question"),
                )
                .unwrap(),
            )
            .unwrap();
        let row = data
            .append(
                aid,
                conclave::dot::verified_message_for_desktop_fixture(
                    &account,
                    &card(QUESTION, "Literal private question"),
                )
                .unwrap(),
            )
            .unwrap();
        let baseline_rows = data.messages(aid).to_vec();
        store.save(&data).unwrap();
        let baseline = std::fs::read(&path).unwrap();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
        let mut app = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        app.update(gpui_kit::init);
        let opening = app.update(move |cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: size(
                            px(if retained { 1024. } else { 1440. }),
                            px(if retained { 768. } else { 900. }),
                        ),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                move |w, cx| {
                    let v = cx.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        app.run_until_parked();
        let window = app.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        let button = SharedString::from(format!("direct-option-send-{row}"));
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.navigate_inner_with_mode(
                    Selection::Account(aid),
                    false,
                    NavigationMode::LocalHistory,
                    w,
                    cx,
                );
                v.dot_pane = DotPane::Chat;
                v.inspector = false;
                if retained {
                    v.toggle_direct_search(aid, w, cx);
                    v.direct_search_query
                        .update(cx, |i, cx| i.set_value("Literal private question", w, cx));
                    v.direct_search_changed(cx);
                }
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(w.find(button.clone()).disabled(), Some(true));
            view.update(cx, |v, cx| {
                v.credentials.set(aid, TOKEN.into()).unwrap();
                v.composer
                    .update(cx, |input, cx| input.set_value("Unsent local draft", w, cx));
                cx.notify();
            });
        })
        .unwrap();
        app.run_until_parked();
        let open = |app: &mut gpui_kit::HeadlessAppContext| {
            app.update_window(window, |_, w, cx| {
                w.set_view_retention(false);
                w.render_frame(cx);
                for _ in 0..12 {
                    if w.try_find(button.clone()).is_some_and(|b| b.visible()) {
                        break;
                    }
                    w.scroll(
                        "messages",
                        ScrollDelta::Pixels(point(px(0.), px(-200.))),
                        cx,
                    );
                    w.render_frame(cx);
                }
                assert_eq!(view.read(cx).virtual_direct.is_some(), retained);
                assert!(w.find(button.clone()).visible());
                assert_ne!(w.find(button.clone()).disabled(), Some(true));
                w.click(button.clone(), cx);
                w.render_frame(cx);
                assert!(matches!(
                    &view.read(cx).direct_option_send.as_ref().unwrap().phase,
                    Phase::Choosing(None)
                ));
                assert_eq!(w.find("option-send-confirm").disabled(), Some(true));
                assert!(view.read(cx).data.option_send_journal().is_empty());
            })
            .unwrap();
            app.run_until_parked();
        };
        open(&mut app);
        app.update_window(window,|_,w,cx|{
            let id=view.read(cx).direct_option_send.as_ref().unwrap().id;
            w.click(SharedString::from(format!("option-send-choice-{id}-0")),cx);
            w.render_frame(cx);
            let old=match &view.read(cx).direct_option_send.as_ref().unwrap().phase{Phase::Choosing(Some(r))=>{assert_eq!(r.literal(),"Alpha");r.id()},_=>panic!("radio did not select")};
            w.click(SharedString::from(format!("option-send-choice-{id}-1")),cx);
            w.render_frame(cx);
            view.update(cx,|v,cx|{
                assert!(matches!(&v.direct_option_send.as_ref().unwrap().phase,Phase::Choosing(Some(r)) if r.literal()==LITERAL&&r.id()!=old));
                assert!(!v.confirm_option_send(id,old,w,cx));
                assert!(v.data.option_send_journal().is_empty());
                assert_eq!(std::fs::read(&path).unwrap(),baseline);
            });
            w.click("option-send-close",cx);
        }).unwrap();
        app.advance_clock(Duration::from_secs(1));
        app.run_until_parked();
        open(&mut app);
        let (root, server) = transport();
        app.update_window(window, |_, w, cx| {
            let id = view.read(cx).direct_option_send.as_ref().unwrap().id;
            w.click(SharedString::from(format!("option-send-choice-{id}-1")), cx);
            w.render_frame(cx);
            let review_id = match &view.read(cx).direct_option_send.as_ref().unwrap().phase {
                Phase::Choosing(Some(r)) => r.id(),
                _ => panic!("no literal review"),
            };
            assert_ne!(w.find("option-send-confirm").disabled(), Some(true));
            view.update(cx, |v, _| v.direct_option_send_test_root = Some(root));
            w.click("option-send-confirm", cx);
            w.render_frame(cx);
            view.update(cx, |v, cx| {
                assert!(matches!(
                    v.direct_option_send.as_ref().unwrap().phase,
                    Phase::Sending
                ));
                assert!(v.proxy_locked(aid) && v.clear_credentials_blocked());
                assert!(v.data.option_send_journal().active_account(aid));
                assert!(Arc::ptr_eq(
                    &v.direct_option_send_worker.as_ref().unwrap().cancel,
                    v.busy.get(&aid).unwrap()
                ));
                assert!(!v.confirm_option_send(id, review_id, w, cx));
                let pending = v.direct_option_send_test_pending.take().unwrap();
                v.finish_option_send(pending.id, pending.route, pending.completion, w, cx);
                assert!(v.busy.is_empty() && v.direct_option_send_worker.is_none());
                assert!(matches!(
                    v.direct_option_send.as_ref().unwrap().phase,
                    Phase::Recorded { receipt: true }
                ));
                assert_eq!(v.data.messages(aid), baseline_rows);
                assert_eq!(v.composer.read(cx).value().as_ref(), "Unsent local draft");
                let durable: Snapshot =
                    serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
                assert_eq!(durable.option_send_journal().len(), 1);
                assert_eq!(
                    durable
                        .option_send_journal()
                        .recorded_state(&account, durable.messages(aid).last().unwrap()),
                    Some(OptionSendState::Unknown)
                );
            });
            w.render_frame(cx);
            assert!(w.find("option-send-status").visible());
            assert!(
                gpui_kit::base::test_support::texts(w)
                    .iter()
                    .any(|t| t.visible()
                        && t.text()
                            == "Submission receipt observed; delivery not verified. No retry.")
            );
            assert!(w.try_find("option-send-confirm").is_none());
            w.click("option-send-close", cx);
        })
        .unwrap();
        let sent = server.join().unwrap();
        assert!(!sent.is_nil());
        app.advance_clock(Duration::from_secs(1));
        app.run_until_parked();
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.try_find(button.clone()).is_none());
            view.update(cx, |v, cx| {
                let pin = v
                    .direct_copy_action(aid, cx)
                    .unwrap()
                    .option_inspect_pin(v.data.messages(aid).last().unwrap(), None)
                    .unwrap();
                assert!(!v.open_direct_option_send(&pin, w, cx));
                assert!(v.data.option_send_journal().len() == 1);
                if retained {
                    v.direct_search_query
                        .update(cx, |i, cx| i.set_value("Spare local question", w, cx));
                    v.direct_search_changed(cx);
                }
                let pin = v
                    .direct_copy_action(aid, cx)
                    .unwrap()
                    .option_inspect_pin(
                        v.data.messages(aid).iter().find(|m| m.id == spare).unwrap(),
                        None,
                    )
                    .unwrap();
                assert!(v.open_direct_option_send(&pin, w, cx));
            });
            w.render_frame(cx);
            let id = view.read(cx).direct_option_send.as_ref().unwrap().id;
            view.update(cx, |v, cx| {
                assert!(v.choose_option_send(id, 1, w, cx));
                let review = match &v.direct_option_send.as_ref().unwrap().phase {
                    Phase::Choosing(Some(r)) => r.id(),
                    _ => panic!("no review"),
                };
                assert!(v.confirm_option_send(id, review, w, cx)); // no root: no transport
                let cancel = v.direct_option_send_worker.as_ref().unwrap().cancel.clone();
                let replacement = if retained {
                    // A controllable settings entry cancels synchronously before
                    // the next draw. A synthetic replacement in-memory pointer
                    // must never be retired by the old completion.
                    v.open_app_settings(w, cx);
                    assert!(cancel.load(Ordering::Acquire));
                    let replacement = Arc::new(AtomicBool::new(false));
                    v.busy.insert(aid, replacement.clone());
                    Some(replacement)
                } else {
                    v.close_option_send(id, w, cx);
                    None
                };
                assert!(cancel.load(Ordering::Acquire));
                let pending = v.direct_option_send_test_pending.take().unwrap();
                v.finish_option_send(pending.id, pending.route, pending.completion, w, cx);
                assert!(v.direct_option_send.is_none());
                if let Some(replacement) = replacement {
                    assert!(Arc::ptr_eq(v.busy.get(&aid).unwrap(), &replacement));
                    assert!(!replacement.load(Ordering::Acquire));
                    v.busy.remove(&aid);
                }
                assert!(v.busy.is_empty() && v.direct_option_send_worker.is_none());
                assert!(!v.data.option_send_journal().active_account(aid));
                assert_eq!(v.data.option_send_journal().len(), 2);
                assert_eq!(v.data.messages(aid), baseline_rows);
                let durable: Snapshot =
                    serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
                assert!(!durable.option_send_journal().active_account(aid));
                assert_eq!(durable.option_send_journal().len(), 2);
                assert_eq!(durable.messages(aid), baseline_rows);
                for target in [row, spare] {
                    assert_eq!(
                        durable.option_send_journal().recorded_state(
                            &account,
                            durable
                                .messages(aid)
                                .iter()
                                .find(|m| m.id == target)
                                .unwrap()
                        ),
                        Some(OptionSendState::Unknown)
                    );
                }
            });
        })
        .unwrap();
    }
    #[::core::prelude::v1::test]
    fn native_option_send_challenge_exact_current_or_unknown_without_hold() {
        // Current exact challenge at both window sizes, plus generic access
        // denied, foreign cover, replacement, failed disk CAS and cancellation.
        for (compact, mode) in [
            (false, 0),
            (true, 0),
            (false, 1),
            (true, 2),
            (false, 3),
            (true, 4),
            (false, 5),
        ] {
            thread::Builder::new()
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise_challenge(compact, mode))
                .unwrap()
                .join()
                .unwrap();
        }
    }
    fn exercise_challenge(compact: bool, mode: u8) {
        use conclave::schedule::Schedule;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut account = Account::new(
            "Challenge fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.remote_profile = Some(PROFILE.into());
        account.remote_room = Some(ROOM.into());
        account.dot_account_id = Some(WORKSPACE.into());
        let aid = account.id;
        data.add_account(account.clone()).unwrap();
        let mut other = Account::new(
            "Independent fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        other.remote_profile = Some("independent-profile".into());
        other.remote_room = Some("independent-room".into());
        let bid = other.id;
        data.add_account(other.clone()).unwrap();
        let now = conclave::now_ms();
        let schedule = data
            .add_schedule(
                Schedule::new(
                    account.clone(),
                    "first",
                    "local prompt",
                    now,
                    120,
                    Some(120),
                )
                .unwrap(),
            )
            .unwrap();
        let other_schedule = data
            .add_schedule(
                Schedule::new(other, "other", "other prompt", now, 120, Some(120)).unwrap(),
            )
            .unwrap();
        let other_before = data
            .schedules
            .iter()
            .find(|s| s.id == other_schedule)
            .unwrap()
            .clone();
        let row = data
            .append(
                aid,
                conclave::dot::verified_message_for_desktop_fixture(
                    &account,
                    &card(QUESTION, "Literal private question"),
                )
                .unwrap(),
            )
            .unwrap();
        let rows = data.messages(aid).to_vec();
        store.save(&data).unwrap();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
        let mut app = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        app.update(gpui_kit::init);
        let opening = app.update(move |cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: if compact {
                            size(px(1024.), px(768.))
                        } else {
                            size(px(1440.), px(900.))
                        },
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                move |w, cx| {
                    let view = cx.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(view.clone());
                    view
                },
            )
        });
        app.run_until_parked();
        let window = app.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        let (root, server) = transport_result(Some(mode != 1));
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.navigate_inner_with_mode(
                    Selection::Account(aid),
                    false,
                    NavigationMode::LocalHistory,
                    w,
                    cx,
                );
                v.dot_pane = DotPane::Chat;
                v.inspector = false;
                v.credentials.set(aid, TOKEN.into()).unwrap();
                v.composer
                    .update(cx, |i, cx| i.set_value("Unsent independent draft", w, cx));
                v.direct_option_send_test_root = Some(root);
                cx.notify();
            });
            w.render_frame(cx);
            let button = SharedString::from(format!("direct-option-send-{row}"));
            assert!(w.find(button.clone()).visible());
            w.click(button, cx);
            w.render_frame(cx);
            let id = view.read(cx).direct_option_send.as_ref().unwrap().id;
            w.click(SharedString::from(format!("option-send-choice-{id}-1")), cx);
            w.render_frame(cx);
            w.click("option-send-confirm", cx);
            w.render_frame(cx);
            assert!(view.read(cx).data.option_send_journal().active_account(aid));
            let cover = if mode == 2 {
                Some(w.open_dialog(cx, |d, _, _| d.title("Synthetic foreign cover")))
            } else {
                None
            };
            view.update(cx, |v, cx| {
                let pending = v.direct_option_send_test_pending.take().unwrap();
                let replacement = Arc::new(AtomicBool::new(false));
                if mode == 3 {
                    v.busy.insert(aid, replacement.clone());
                } else if mode == 4 {
                    let mut newer = v.data.clone();
                    newer.account_mut(bid).unwrap().name = "newer durable snapshot".into();
                    v.store.save(&newer).unwrap();
                } else if mode == 5 {
                    v.close_option_send(id, w, cx);
                    assert!(pending.route.cancellation().load(Ordering::Acquire));
                }
                let before = std::fs::read(&path).unwrap();
                v.finish_option_send(pending.id, pending.route, pending.completion, w, cx);
                assert_eq!(v.data.messages(aid), rows);
                assert_eq!(
                    v.composer.read(cx).value().as_ref(),
                    "Unsent independent draft"
                );
                assert_eq!(
                    v.data
                        .schedules
                        .iter()
                        .find(|s| s.id == other_schedule)
                        .unwrap(),
                    &other_before
                );
                assert!(!v.dot_challenge_holds.blocks_automatic(bid));
                assert!(v.direct_option_send_worker.is_none());
                if mode == 0 {
                    assert!(matches!(
                        v.direct_option_send.as_ref().unwrap().phase,
                        Phase::ChallengeRecorded
                    ));
                    assert!(v.dot_challenge_holds.blocks_automatic(aid));
                    assert!(!v.dot_challenge_holds.schedule_pause_pending(aid));
                    assert!(
                        v.data
                            .schedules
                            .iter()
                            .find(|s| s.id == schedule)
                            .unwrap()
                            .next_at_ms
                            .is_none()
                    );
                } else if mode == 4 {
                    assert!(matches!(
                        v.direct_option_send.as_ref().unwrap().phase,
                        Phase::ChallengePauseUnconfirmed
                    ));
                    assert!(v.dot_challenge_holds.blocks_automatic(aid));
                    assert!(v.dot_challenge_holds.schedule_pause_pending(aid));
                    assert_eq!(std::fs::read(&path).unwrap(), before);
                    assert!(v.data.option_send_journal().active_account(aid));
                } else {
                    assert!(!v.dot_challenge_holds.blocks_schedule(aid));
                    assert!(
                        v.data
                            .schedules
                            .iter()
                            .find(|s| s.id == schedule)
                            .unwrap()
                            .next_at_ms
                            .is_some()
                    );
                    if mode == 1 {
                        assert!(matches!(
                            v.direct_option_send.as_ref().unwrap().phase,
                            Phase::Recorded { receipt: false }
                        ));
                    } else {
                        assert!(v.direct_option_send.is_none());
                    }
                }
                if mode != 4 {
                    assert!(!v.data.option_send_journal().active_account(aid));
                    let durable: Snapshot =
                        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
                    assert_eq!(
                        durable
                            .option_send_journal()
                            .recorded_state(&account, durable.messages(aid).last().unwrap()),
                        Some(OptionSendState::Unknown)
                    );
                    assert_eq!(durable.schedules, v.data.schedules);
                    assert_eq!(durable.messages(aid), rows);
                }
                if mode == 3 {
                    assert!(Arc::ptr_eq(v.busy.get(&aid).unwrap(), &replacement));
                    assert!(!replacement.load(Ordering::Acquire));
                    v.busy.remove(&aid);
                }
                assert!(v.busy.is_empty());
                cx.notify();
            });
            w.render_frame(cx);
            if mode == 0 || mode == 4 {
                assert!(w.find("option-send-status").visible());
                let text = if mode == 0 {
                    "future schedules for this account are paused"
                } else {
                    "before closing or restarting"
                };
                assert!(
                    gpui_kit::base::test_support::texts(w)
                        .iter()
                        .any(|t| t.visible() && t.text().contains(text))
                );
                assert!(w.try_find("option-send-confirm").is_none());
            }
            if let Some(cover) = cover {
                assert!(w.has_active_dialog(cx));
                w.close_dialog_by_id(cover, cx);
            }
        })
        .unwrap();
        assert!(!server.join().unwrap().is_nil());
    }
}
