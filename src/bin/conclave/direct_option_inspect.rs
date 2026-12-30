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
    Challenge { pause_pending: bool },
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
            && self.direct_option_send_worker.is_none()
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
                    Phase::Loading | Phase::Challenge { .. } | Phase::Failed => true,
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
            || self.direct_option_send.is_some()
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
                body = body.child(div().text_sm().child("Inspect once reads this question and up to eight pages of its replies, then checks the question again. No answer is sent or changed. A reported challenge may pause local automatic work. No automatic refresh."));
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
            Phase::Challenge { pause_pending } => {
                let text = if *pause_pending {
                    "Dot challenge reported; schedule pause not saved. Complete verification in the official ChatGPT site if requested. Automatic schedules are blocked this session. Explicitly pause enabled schedules before closing or restarting."
                } else {
                    "Dot challenge reported; local automatic observation and future schedules are paused. Complete verification in the official ChatGPT site if requested."
                };
                body = body.child(
                    div()
                        .id("option-inspect-status")
                        .text_sm()
                        .child(text.test_text(text))
                        .test_support(),
                );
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
        let aid = route.account().id;
        let current = same
            && route
                .require_current_callback(&self.data, &self.credentials, self.busy.get(&aid))
                .is_ok()
            && self.option_action_current(id, w, cx)
            && self
                .direct_option_inspect
                .as_ref()
                .is_some_and(|d| matches!(d.phase, Phase::Loading));
        let challenge = if current && matches!(&result, Err(Error::DotChallenge)) {
            // Validate the original lease before installing the hold and
            // attempting the exact same-account durable pause. Never react
            // to a stale, covered or cancelled inspection's result.
            let lease = self.busy.get(&aid).cloned();
            self.record_dot_challenge(&route, lease.as_ref(), &Error::DotChallenge)
        } else {
            false
        };
        let retired = route
            .retire_callback(&self.data, &self.credentials, &mut self.busy)
            .is_some_and(|r| r.is_ok());
        let pause_pending = self.dot_challenge_holds.schedule_pause_pending(aid);
        if !same {
            cx.notify();
            return;
        }
        self.direct_option_worker = None;
        if !current || !retired || !self.option_action_current(id, w, cx) {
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
            _ if challenge => Phase::Challenge { pause_pending },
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
        self.cancel_option_send_if_scope_changed(cx);
        if self
            .direct_option_worker
            .as_ref()
            .is_some_and(|worker| self.resolve_current_option_row(&worker.pin, cx).is_none())
        {
            self.cancel_direct_option_worker();
        }
    }
    pub(super) fn cancel_direct_option_worker(&mut self) {
        self.cancel_direct_option_send_worker();
        if let Some(worker) = self.direct_option_worker.as_ref() {
            worker.cancel.store(true, Ordering::Release);
        }
    }
    pub(super) fn cancel_direct_option_scope(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.cancel_direct_option_send_scope(w, cx);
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
        self.invalidate_direct_option_send_scope(w, cx);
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

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    use serde_json::{Value, json};
    use std::{
        cell::RefCell,
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        rc::Rc,
        thread,
        time::{Duration, Instant},
    };
    const SECRET: &str = "synthetic-option-inspect-token";
    const WORKSPACE: &str = "fixture-option-workspace";
    fn wire() -> Value {
        json!({"id":"fixture-question","room_id":"fixture-room","account_id":WORKSPACE,
            "account_user_id":"fixture-dot-member","created_at":"2026-01-01T00:00:03.000000001Z",
            "updated_at":"2026-01-01T00:00:04.000000001Z","reply_root_message_id":"question-root-private",
            "content":{"text":"Choose a shade"},"message_metadata":{"option_picker":{"options":["Blue","Green"],"selected":null}}})
    }
    fn server(steps: Vec<(&'static str, Value)>) -> (url::Url, thread::JoinHandle<()>) {
        server_result(steps, None)
    }
    fn server_result(
        steps: Vec<(&'static str, Value)>,
        challenge: Option<bool>,
    ) -> (url::Url, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let root = url::Url::parse(&format!(
            "http://{}/backend-api",
            listener.local_addr().unwrap()
        ))
        .unwrap();
        let worker = thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(15);
            for (path, body) in steps {
                let mut stream = loop {
                    match listener.accept() {
                        Ok((stream, _)) => break stream,
                        Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                            assert!(Instant::now() < deadline, "missing fixture request");
                            thread::sleep(Duration::from_millis(2));
                        }
                        Err(err) => panic!("{err}"),
                    }
                };
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut reader = BufReader::new(&mut stream);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                assert_eq!(line.trim(), format!("GET {path} HTTP/1.1"));
                let mut headers = BTreeMap::new();
                loop {
                    line.clear();
                    assert!(reader.read_line(&mut line).unwrap() > 0);
                    if line == "\r\n" {
                        break;
                    }
                    let (name, value) = line.split_once(':').unwrap();
                    assert!(
                        headers
                            .insert(name.to_ascii_lowercase(), value.trim().to_owned())
                            .is_none()
                    );
                }
                assert_eq!(
                    headers.get("authorization").map(String::as_str),
                    Some("Bearer synthetic-option-inspect-token")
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
                assert!(headers.get("content-length").is_none_or(|v| v == "0"));
                assert!(!headers.contains_key("cookie"));
                if let Some(marker) = challenge {
                    let field = if marker {
                        "cf-mitigated: challenge\r\n"
                    } else {
                        ""
                    };
                    write!(stream,"HTTP/1.1 403 Forbidden\r\n{field}Content-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                    continue;
                }
                let raw = serde_json::to_vec(&body).unwrap();
                write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",raw.len()).unwrap();
                stream.write_all(&raw).unwrap();
            }
            assert!(matches!(listener.accept(),Err(e) if e.kind()==std::io::ErrorKind::WouldBlock));
        });
        (root, worker)
    }
    fn transport(kind: &str) -> (url::Url, [thread::JoinHandle<()>; 1]) {
        const AROUND: &str =
            "/backend-api/messaging/rooms/fixture-room/messages?limit=32&around=fixture-question";
        const REPLIES: &str = "/backend-api/messaging/rooms/fixture-room/messages?limit=32&reply_root_message_id=question-root-private";
        const NEXT: &str = "/backend-api/messaging/rooms/fixture-room/messages?limit=32&reply_root_message_id=question-root-private&before=opaque%2Fnext";
        let mut card = wire();
        if kind == "closed" {
            card["message_metadata"]["option_picker"]["selected"] = json!(-1);
        }
        let mut steps = vec![
            (
                "/backend-api/tbo/fixture-profile",
                json!({"id":"fixture-profile","display_name":"Fixture","messaging_room_id":"fixture-room","status":"active"}),
            ),
            (
                "/backend-api/messaging/rooms/fixture-room",
                json!({"id":"fixture-room","type":"DM","app_source":"chatgpt:messaging","aeon_id":"fixture-profile","members":[{"account_user_id":"fixture-dot-member","aeon_id":"fixture-profile"},{"account_user_id":"fixture-human"}]}),
            ),
            (
                AROUND,
                json!({"room_id":"fixture-room","account_id":WORKSPACE,"items":[card]}),
            ),
        ];
        if kind == "selection" {
            steps.push((REPLIES,json!({"items":[{"id":"reply-id-private","room_id":"fixture-room","account_id":WORKSPACE,
                "account_user_id":"fixture-human","created_at":"2026-01-01T00:00:05Z","reply_root_message_id":"question-root-private",
                "reply_to":{"message_id":"fixture-question"},"content":{"text":"Green"},"message_metadata":{"option_picker":{"selection":1}}}],"prev_cursor":"opaque/next"})));
            steps.push((NEXT,json!({"items":[{"id":"other-reply-private","room_id":"fixture-room","account_user_id":"fixture-human",
                "created_at":"2026-01-01T00:00:06Z","reply_root_message_id":"question-root-private","reply_to":{"message_id":"other-question"},
                "content":{"text":"NEVER DISCLOSE REPLY BODY"}}],"prev_cursor":null})));
            steps.push((AROUND, json!({"items":[wire()]})));
        } else if kind == "negative" {
            steps.push((REPLIES, json!({"items":[],"prev_cursor":null})));
            steps.push((AROUND, json!({"items":[wire()]})));
        } else if kind == "incomplete" {
            steps.push((REPLIES, json!({"items":[]})));
        }
        let (root, worker) = server(steps);
        (root, [worker])
    }
    #[::core::prelude::v1::test]
    fn native_direct_option_inspect_exact_review_and_cancel_at_both_sizes() {
        for retained in [false, true] {
            thread::Builder::new()
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise(retained, false))
                .unwrap()
                .join()
                .unwrap();
        }
    }
    #[::core::prelude::v1::test]
    fn native_direct_option_previous_attempt_never_reopens_choose_after_negative_read() {
        for retained in [false, true] {
            thread::Builder::new()
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise(retained, true))
                .unwrap()
                .join()
                .unwrap();
        }
    }
    fn exercise(retained: bool, historical_attempt: bool) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let mut store = Store::new(path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut account = Account::new(
            "Question fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.remote_profile = Some("fixture-profile".into());
        account.remote_room = Some("fixture-room".into());
        account.dot_account_id = Some(WORKSPACE.into());
        let aid = account.id;
        data.add_account(account.clone()).unwrap();
        let other = Account::new(
            "Other local",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let other_id = other.id;
        data.add_account(other).unwrap();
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
        let mut ambiguous = wire();
        ambiguous["id"] = json!("fixture-terminal-question");
        ambiguous["content"]["text"] = json!("Terminal question");
        ambiguous["message_metadata"]["option_picker"]["selected"] = json!(-1);
        let ambiguous = data
            .append(
                aid,
                conclave::dot::verified_message_for_desktop_fixture(&account, &ambiguous).unwrap(),
            )
            .unwrap();
        let unverified = data
            .append(
                aid,
                Message::new(
                    Role::Assistant,
                    "Ordinary assistant".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        let row = conclave::dot::verified_message_for_desktop_fixture(&account, &wire()).unwrap();
        assert!(conclave::dot_option_inspect::option_inspect_candidate(
            &account, &row
        ));
        let row_id = data.append(aid, row).unwrap();
        store.save(&data).unwrap();
        if historical_attempt {
            use conclave::dot_option_send::{OptionSendReview, OptionSendState};
            let mut creds = Credentials::default();
            creds.set(aid, SECRET.into()).unwrap();
            let review = OptionSendReview::prepare(&data, &creds, aid, row_id, 1).unwrap();
            let id = review.id();
            let claim = store
                .claim_option_selection(&mut data, &creds, review, id, true, &BTreeSet::new())
                .unwrap();
            store
                .finish_option_selection_unknown(&mut data, &creds, claim)
                .unwrap();
            drop(store);
            store = Store::new(path.clone()).lock().unwrap();
            data = store.load().unwrap();
            assert_eq!(
                data.option_send_journal()
                    .recorded_state(&account, data.messages(aid).last().unwrap()),
                Some(OptionSendState::Unknown)
            );
        }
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
        let button = SharedString::from(format!("direct-option-inspect-{row_id}"));
        let capture_pin = |v: &View, cx: &Context<View>| {
            v.direct_copy_action(aid, cx)
                .unwrap()
                .option_inspect_pin(
                    v.data
                        .messages(aid)
                        .iter()
                        .find(|m| m.id == row_id)
                        .unwrap(),
                    None,
                )
                .unwrap()
        };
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
                        .update(cx, |i, cx| i.set_value("Choose a shade", w, cx));
                    v.direct_search_changed(cx);
                }
                cx.notify();
            });
            w.render_frame(cx);
            // Credential-less candidate is not actionable.
            assert_eq!(w.find(button.clone()).disabled(), Some(true));
            view.update(cx, |v, cx| {
                v.credentials.set(aid, SECRET.into()).unwrap();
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
                if retained && !w.try_find(button.clone()).is_some_and(|b| b.visible()) {
                    view.update(cx, |v, cx| {
                        if v.direct_search.is_none() {
                            v.toggle_direct_search(aid, w, cx);
                        }
                        v.direct_search_query
                            .update(cx, |i, cx| i.set_value("Choose a shade", w, cx));
                        v.direct_search_changed(cx);
                        v.scroll_direct_search(None, cx);
                    });
                    w.render_frame(cx);
                }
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
                assert!(w.find(button.clone()).visible());
                assert_eq!(view.read(cx).virtual_direct.is_some(), retained);
                assert!(
                    w.try_find(SharedString::from(format!(
                        "direct-option-inspect-{ambiguous}"
                    )))
                    .is_none()
                );
                assert!(
                    w.try_find(SharedString::from(format!(
                        "direct-option-inspect-{unverified}"
                    )))
                    .is_none()
                );
                assert_ne!(w.find(button.clone()).disabled(), Some(true));
                if historical_attempt {
                    assert!(w.try_find(SharedString::from(format!("direct-option-send-{row_id}"))).is_none());
                    assert!(gpui_kit::base::test_support::texts(w).iter().any(|t|t.visible()&&t.text()=="Previous attempt unconfirmed; this question can’t be sent again here."));
                }
                w.click(button.clone(), cx);
                let v = view.read(cx);
                assert!(matches!(
                    v.direct_option_inspect.as_ref().map(|d| &d.phase),
                    Some(Phase::Review(_))
                ));
                assert!(
                    v.busy.is_empty()
                        && v.direct_option_worker.is_none()
                        && v.direct_option_test_pending.is_none()
                );
                w.render_frame(cx);
                assert!(w.find("option-inspect-confirm").visible());
                assert!(w.try_find("option-inspect-status").is_none());
            })
            .unwrap();
            app.run_until_parked();
        };
        for (kind, expected) in [
            ("selection", "Selection observed"),
            (
                "negative",
                "No matching selection observed in checked replies",
            ),
            ("closed", "Closed (observed on card)"),
            (
                "incomplete",
                "Unable to verify this question or complete the reply check.",
            ),
        ] {
            if historical_attempt && kind != "negative" {
                continue;
            }
            open(&mut app);
            let (root, servers) = transport(kind);
            app.update_window(window, |_, w, cx| {
                let (draft, scroll_generation) = {
                    let v = view.read(cx);
                    (v.composer.read(cx).value(), v.direct_scroll_generation)
                };
                view.update(cx, |v, _| v.direct_option_test_root = Some(root));
                w.click("option-inspect-confirm", cx);
                w.render_frame(cx);
                assert!(w.find("option-inspect-close").visible());
                assert!(w.try_find("option-inspect-status").is_none());
                view.update(cx, |v, cx| {
                    assert!(matches!(
                        v.direct_option_inspect.as_ref().map(|d| &d.phase),
                        Some(Phase::Loading)
                    ));
                    let worker = v.direct_option_worker.as_ref().unwrap();
                    assert!(Arc::ptr_eq(&worker.cancel, v.busy.get(&aid).unwrap()));
                    assert!(!worker.cancel.load(Ordering::Acquire));
                    assert!(v.proxy_locked(aid));
                    assert!(!v.verified_dot_read_allowed(aid));
                    assert!(v.clear_credentials_blocked());
                    assert!(!v.direct_task_inspect_admission(aid));
                    v.toggle_dot_watch(aid, cx);
                    assert!(v.dot_watch.is_none());
                    v.refresh_history(aid, cx);
                    let pending = v.direct_option_test_pending.take().unwrap();
                    assert_eq!(pending.result.is_err(), kind == "incomplete");
                    assert!(!v.confirm_option_inspect(pending.id, w, cx));
                    v.finish_option_inspect(pending.id, pending.route, pending.result, w, cx);
                    assert!(v.busy.is_empty() && v.direct_option_worker.is_none());
                    assert_eq!(v.composer.read(cx).value(), draft);
                    assert_eq!(v.direct_scroll_generation, scroll_generation);
                    let phase = &v.direct_option_inspect.as_ref().unwrap().phase;
                    assert_eq!(matches!(phase, Phase::Failed), kind == "incomplete");
                });
                w.render_frame(cx);
                assert!(w.find("option-inspect-status").visible());
                let painted = gpui_kit::base::test_support::texts(w);
                assert!(
                    painted
                        .iter()
                        .any(|text| text.visible() && text.text() == expected)
                );
                for private in [
                    "reply-id-private",
                    "question-root-private",
                    "other-reply-private",
                    "NEVER DISCLOSE REPLY BODY",
                    "synthetic-option-inspect-token",
                    "fixture-option-workspace",
                    "opaque/next",
                ] {
                    assert!(
                        !painted
                            .iter()
                            .any(|text| text.visible() && text.text().contains(private))
                    );
                }
                assert!(w.try_find("option-inspect-confirm").is_none());
                w.click("option-inspect-close", cx);
            })
            .unwrap();
            for worker in servers {
                worker.join().unwrap();
            }
            app.run_until_parked();
        }
        if historical_attempt {
            open(&mut app);
            app.update_window(window, |_, w, cx| {
                w.click("option-inspect-close", cx);
                view.update(cx, |v, cx| {
                    let pin = capture_pin(v, cx);
                    assert!(!v.open_direct_option_send(&pin, w, cx));
                    assert!(v.direct_option_send.is_none());
                    assert_eq!(v.data.option_send_journal().len(), 1);
                });
            })
            .unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), baseline);
            return;
        }
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                assert_eq!(v.composer.read(cx).value().as_ref(), "Unsent local draft");
                // Navigation correctly refuses an unsent draft. Clear the
                // fixture explicitly only after proving the read preserves it.
                v.composer
                    .update(cx, |input, cx| input.set_value("", w, cx));
                cx.notify();
            });
        })
        .unwrap();
        app.advance_clock(Duration::from_secs(1));
        app.run_until_parked();
        open(&mut app);
        app.update_window(window, |_, w, cx| {
            let cover = w.open_dialog(cx, |d, _, _| d.title("Synthetic cover before confirm"));
            w.render_frame(cx);
            view.update(cx, |v, cx| {
                let id = v.direct_option_inspect.as_ref().unwrap().id;
                assert!(!v.confirm_option_inspect(id, w, cx));
                assert!(
                    v.busy.is_empty()
                        && v.direct_option_worker.is_none()
                        && v.direct_option_test_pending.is_none()
                );
                v.close_option_inspect(id, w, cx);
            });
            w.close_dialog_by_id(cover, cx);
        })
        .unwrap();
        // Each later confirmation uses the test-only no-roots error path.
        // The callback remains parked to exercise cancellation before it.
        for scenario in [
            "cancel",
            "settings",
            "find-filter",
            "find-query",
            "navigate",
            "cover",
            "stale-row",
            "stale-credential",
            "replacement",
        ] {
            if scenario.starts_with("find-") {
                app.update_window(window, |_, w, cx| {
                    view.update(cx, |v, cx| {
                        if v.direct_search.is_none() {
                            v.toggle_direct_search(aid, w, cx);
                        }
                        v.direct_search_query
                            .update(cx, |i, cx| i.set_value("Choose a shade", w, cx));
                        v.direct_search_changed(cx);
                    })
                })
                .unwrap();
                app.run_until_parked();
            }
            open(&mut app);
            app.update_window(window, |_, w, cx| {
                w.click("option-inspect-confirm", cx);
                let cancel = view
                    .read(cx)
                    .direct_option_worker
                    .as_ref()
                    .unwrap()
                    .cancel
                    .clone();
                let old = view.read(cx).direct_option_inspect.as_ref().unwrap().id;
                let mut cover = None;
                let mut replacement = None;
                view.update(cx, |v, cx| match scenario {
                    "cancel" => v.close_option_inspect(old, w, cx),
                    "settings" => v.open_app_settings(w, cx),
                    "find-filter" => v.toggle_direct_search_filter(cx),
                    "find-query" => {
                        v.direct_search_query
                            .update(cx, |i, cx| i.set_value("Different search", w, cx));
                        v.direct_search_changed(cx);
                    }
                    "navigate" => v.navigate_inner_with_mode(
                        Selection::Account(other_id),
                        false,
                        NavigationMode::LocalHistory,
                        w,
                        cx,
                    ),
                    "cover" => {}
                    "stale-row" => {
                        v.data
                            .conversations
                            .get_mut(&aid)
                            .unwrap()
                            .messages
                            .last_mut()
                            .unwrap()
                            .text
                            .push_str(" different");
                        v.invalidate_direct_option_scope(w, cx);
                    }
                    "stale-credential" => {
                        v.credentials
                            .set(aid, "rotated-synthetic-token".into())
                            .unwrap();
                        v.invalidate_direct_option_scope(w, cx);
                    }
                    "replacement" => {
                        let token = Arc::new(AtomicBool::new(false));
                        v.busy.insert(aid, token.clone());
                        replacement = Some(token);
                        v.close_option_inspect(old, w, cx);
                    }
                    _ => unreachable!(),
                });
                if scenario == "cover" {
                    cover = Some(w.open_dialog(cx, |d, _, _| d.title("Synthetic cover")));
                    w.render_frame(cx);
                }
                assert!(cancel.load(Ordering::Acquire), "scenario {scenario}");
                view.update(cx, |v, cx| {
                    let pending = v.direct_option_test_pending.take().unwrap();
                    v.finish_option_inspect(pending.id, pending.route, pending.result, w, cx);
                    assert!(v.direct_option_inspect.is_none() && v.direct_option_worker.is_none());
                    if let Some(token) = replacement {
                        assert!(Arc::ptr_eq(v.busy.get(&aid).unwrap(), &token));
                        v.busy.remove(&aid);
                    }
                    assert!(v.busy.is_empty());
                    // Restore only local test fixture mutations, no durable writes.
                    if scenario == "stale-row" {
                        let row = v
                            .data
                            .conversations
                            .get_mut(&aid)
                            .unwrap()
                            .messages
                            .last_mut()
                            .unwrap();
                        row.text = "Choose a shade".into();
                    }
                    if scenario == "stale-credential" {
                        v.credentials.set(aid, SECRET.into()).unwrap();
                    }
                    if scenario == "settings" {
                        v.leave_app_settings(w, cx);
                    }
                    if scenario == "navigate" {
                        v.navigate_inner_with_mode(
                            Selection::Account(aid),
                            false,
                            NavigationMode::LocalHistory,
                            w,
                            cx,
                        );
                        v.dot_pane = DotPane::Chat;
                        v.inspector = false;
                    }
                    if v.direct_search.is_some() {
                        v.toggle_direct_search(aid, w, cx);
                    }
                    cx.notify();
                });
                if let Some(handle) = cover {
                    w.close_dialog_by_id(handle, cx);
                }
            })
            .unwrap();
            app.advance_clock(Duration::from_secs(1));
            app.run_until_parked();
        }
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                let pin = capture_pin(v, cx);
                v.navigate_inner_with_mode(
                    Selection::Account(other_id),
                    false,
                    NavigationMode::LocalHistory,
                    w,
                    cx,
                );
                assert!(v.selection == Selection::Account(other_id));
                v.navigate_inner_with_mode(
                    Selection::Account(aid),
                    false,
                    NavigationMode::LocalHistory,
                    w,
                    cx,
                );
                assert!(v.selection == Selection::Account(aid));
                v.dot_pane = DotPane::Chat;
                assert!(!v.open_direct_option_inspect(&pin, w, cx));
                assert!(
                    v.direct_option_inspect.is_none()
                        && v.direct_option_worker.is_none()
                        && v.busy.is_empty()
                );
            })
        })
        .unwrap();
        assert_eq!(std::fs::read(path).unwrap(), baseline);
    }
    #[::core::prelude::v1::test]
    fn native_option_inspect_challenge_exact_current_pause_and_stale() {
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
            "Inspect challenge fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.remote_profile = Some("fixture-profile".into());
        account.remote_room = Some("fixture-room".into());
        account.dot_account_id = Some(WORKSPACE.into());
        let aid = account.id;
        data.add_account(account.clone()).unwrap();
        let mut other = Account::new(
            "Independent",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        other.remote_profile = Some("other-profile".into());
        other.remote_room = Some("other-room".into());
        let bid = other.id;
        data.add_account(other.clone()).unwrap();
        let now = conclave::now_ms();
        let schedule = data
            .add_schedule(
                Schedule::new(account.clone(), "first", "saved text", now, 120, Some(120)).unwrap(),
            )
            .unwrap();
        let other_schedule = data
            .add_schedule(Schedule::new(other, "other", "other text", now, 120, Some(120)).unwrap())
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
                conclave::dot::verified_message_for_desktop_fixture(&account, &wire()).unwrap(),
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
        let (root, server) = server_result(
            vec![("/backend-api/tbo/fixture-profile", Value::Null)],
            Some(mode != 1),
        );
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
                v.credentials.set(aid, SECRET.into()).unwrap();
                v.composer
                    .update(cx, |i, cx| i.set_value("Independent local draft", w, cx));
                v.direct_option_test_root = Some(root);
                cx.notify();
            });
            w.render_frame(cx);
            let button = SharedString::from(format!("direct-option-inspect-{row}"));
            assert!(w.find(button.clone()).visible());
            w.click(button, cx);
            w.render_frame(cx);
            w.click("option-inspect-confirm", cx);
            let cover = if mode == 2 {
                Some(w.open_dialog(cx, |d, _, _| d.title("Synthetic cover")))
            } else {
                None
            };
            view.update(cx, |v, cx| {
                let pending = v.direct_option_test_pending.take().unwrap();
                assert!(if mode == 1 {
                    matches!(&pending.result, Err(Error::Http(403)))
                } else {
                    matches!(&pending.result, Err(Error::DotChallenge))
                });
                let replacement = Arc::new(AtomicBool::new(false));
                if mode == 3 {
                    v.busy.insert(aid, replacement.clone());
                } else if mode == 4 {
                    let mut newer = v.data.clone();
                    newer.account_mut(bid).unwrap().name = "newer durable snapshot".into();
                    v.store.save(&newer).unwrap();
                } else if mode == 5 {
                    v.close_option_inspect(pending.id, w, cx);
                    assert!(pending.route.cancellation().load(Ordering::Acquire));
                }
                let before = std::fs::read(&path).unwrap();
                v.finish_option_inspect(pending.id, pending.route, pending.result, w, cx);
                assert_eq!(v.data.messages(aid), rows);
                assert_eq!(
                    v.composer.read(cx).value().as_ref(),
                    "Independent local draft"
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
                assert!(v.direct_option_worker.is_none());
                if mode == 0 {
                    assert!(matches!(
                        v.direct_option_inspect.as_ref().unwrap().phase,
                        Phase::Challenge {
                            pause_pending: false
                        }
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
                    let durable: Snapshot =
                        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
                    assert_eq!(durable.schedules, v.data.schedules);
                    assert_eq!(durable.messages(aid), rows);
                } else {
                    assert!(
                        v.data
                            .schedules
                            .iter()
                            .find(|s| s.id == schedule)
                            .unwrap()
                            .next_at_ms
                            .is_some()
                    );
                    assert_eq!(std::fs::read(&path).unwrap(), before);
                    if mode == 4 {
                        assert!(matches!(
                            v.direct_option_inspect.as_ref().unwrap().phase,
                            Phase::Challenge {
                                pause_pending: true
                            }
                        ));
                        assert!(v.dot_challenge_holds.blocks_automatic(aid));
                        assert!(v.dot_challenge_holds.schedule_pause_pending(aid));
                    } else {
                        assert!(!v.dot_challenge_holds.blocks_schedule(aid));
                        if mode == 1 {
                            assert!(matches!(
                                v.direct_option_inspect.as_ref().unwrap().phase,
                                Phase::Failed
                            ));
                        } else {
                            assert!(v.direct_option_inspect.is_none());
                        }
                    }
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
                assert!(w.find("option-inspect-status").visible());
                let text = if mode == 0 {
                    "future schedules are paused"
                } else {
                    "before closing or restarting"
                };
                assert!(
                    gpui_kit::base::test_support::texts(w)
                        .iter()
                        .any(|t| t.visible() && t.text().contains(text))
                );
                assert!(w.try_find("option-inspect-confirm").is_none());
            }
            if let Some(cover) = cover {
                assert!(w.has_active_dialog(cx));
                w.close_dialog_by_id(cover, cx);
            }
        })
        .unwrap();
        server.join().unwrap();
    }
}
