use super::*;
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

const PROFILE: &str = "fixture-option-send-profile";
const ROOM: &str = "fixture-option-send-room";
const WORKSPACE: &str = "fixture-option-send-workspace";
const TOKEN: &str = "synthetic-option-send-token";
const QUESTION: &str = "fixture-question";
const ROOT: &str = "fixture-thread-root";
const GET_PROFILE: &str = "/backend-api/tbo/fixture-option-send-profile";
const GET_ROOM: &str = "/backend-api/messaging/rooms/fixture-option-send-room";
const AROUND: &str = "/backend-api/messaging/rooms/fixture-option-send-room/messages?limit=32&around=fixture-question";
const REPLIES: &str = "/backend-api/messaging/rooms/fixture-option-send-room/messages?limit=32&reply_root_message_id=fixture-thread-root";
const BEFORE: &str = "/backend-api/messaging/rooms/fixture-option-send-room/messages?limit=32&reply_root_message_id=fixture-thread-root&before=opaque%2Fnext";
const POST: &str = "/backend-api/messaging/rooms/fixture-option-send-room/messages";
const LITERAL: &str = "Literal option beta";

fn card() -> Value {
    json!({"id":QUESTION,"room_id":ROOM,"account_id":WORKSPACE,"account_user_id":"fixture-dot-member","created_at":"2026-01-01T00:00:00Z","updated_at":"2026-01-01T00:00:09Z","reply_root_message_id":ROOT,"content":{"text":"Literal private question"},"message_metadata":{"option_picker":{"options":["Alpha",LITERAL],"selected":null}}})
}
fn profile() -> Value {
    json!({"id":PROFILE,"display_name":"Fixture","messaging_room_id":ROOM,"status":"active"})
}
fn room() -> Value {
    json!({"id":ROOM,"type":"DM","app_source":"chatgpt:messaging","aeon_id":PROFILE,"members":[{"account_user_id":"fixture-dot-member","aeon_id":PROFILE},{"account_user_id":"fixture-human"}]})
}
fn reply() -> Value {
    json!({"id":"previous-choice","room_id":ROOM,"account_id":WORKSPACE,"account_user_id":"fixture-human","created_at":"2026-01-01T00:00:10Z","reply_root_message_id":ROOT,"reply_to":{"message_id":QUESTION},"content":{"text":LITERAL},"message_metadata":{"option_picker":{"selection":1}}})
}
fn wire_body(id: Id) -> Value {
    json!({"content":{"text":LITERAL},"request_id":id.to_string(),"idempotency_token":id.to_string(),"reply_to":{"message_id":QUESTION},"message_metadata":{"option_picker":{"selection":1}}})
}
fn ack(id: Id) -> Value {
    json!({"id":"received-native-message","room_id":ROOM,"account_id":WORKSPACE,"account_user_id":"fixture-human","request_id":id.to_string(),"idempotency_token":id.to_string(),"reply_to":{"message_id":QUESTION},"reply_root_message_id":ROOT,"content":{"text":LITERAL},"message_metadata":{"option_picker":{"selection":1}}})
}
struct Fixture {
    _dir: tempfile::TempDir,
    path: PathBuf,
    store: Store,
    state: Snapshot,
    credentials: Credentials,
    account: Id,
    row: Id,
}
impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut a =
            Account::new("Fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some(PROFILE.into());
        a.remote_room = Some(ROOM.into());
        a.dot_account_id = Some(WORKSPACE.into());
        let proof = crate::dot_room_proof::live_fixture(&a);
        let row = crate::dot::verified_live_message(&proof, &card()).unwrap();
        let account = a.id;
        let mut state = Snapshot::default();
        state.add_account(a).unwrap();
        let row = state.append(account, row).unwrap();
        let mut credentials = Credentials::default();
        credentials.set(account, TOKEN.into()).unwrap();
        store.save(&state).unwrap();
        Self {
            _dir: dir,
            path,
            store,
            state,
            credentials,
            account,
            row,
        }
    }
    fn admit(&mut self) -> OptionSendAdmission {
        let review =
            OptionSendReview::prepare(&self.state, &self.credentials, self.account, self.row, 1)
                .unwrap();
        let nonce = review.id();
        let claim = self
            .store
            .claim_option_selection(
                &mut self.state,
                &self.credentials,
                review,
                nonce,
                true,
                &BTreeSet::new(),
            )
            .unwrap();
        self.store
            .admit_option_selection(&self.state, &self.credentials, claim, &BTreeSet::new())
            .unwrap()
    }
    fn finish(
        &mut self,
        outcome: OptionSendTransportCompletion,
        lease: Option<&Arc<AtomicBool>>,
        receipt: bool,
    ) {
        let id = outcome.request_id();
        assert_eq!(outcome.account_id(), self.account);
        let before = self.state.messages(self.account).to_vec();
        let result = self
            .store
            .finish_option_transport(&mut self.state, &self.credentials, outcome, lease)
            .unwrap();
        assert_eq!(result.completion.state, OptionSendState::Unknown);
        assert_eq!(result.receipt_observed(), receipt);
        assert_eq!(self.state.messages(self.account), before);
        assert_eq!(
            self.state.option_send_journal.state_for_request(id),
            Some(OptionSendState::Unknown)
        );
        let persisted: Snapshot =
            serde_json::from_slice(&std::fs::read(&self.path).unwrap()).unwrap();
        assert_eq!(
            persisted.option_send_journal.state_for_request(id),
            Some(OptionSendState::Unknown)
        );
        assert_eq!(persisted.messages(self.account), before);
        assert!(
            OptionSendReview::prepare(&self.state, &self.credentials, self.account, self.row, 1)
                .is_err()
        );
    }
}
struct Step {
    method: &'static str,
    path: &'static str,
    body: Option<Value>,
    response: Vec<u8>,
    status: &'static str,
    extra_headers: &'static str,
    before_response: Option<Box<dyn FnOnce() + Send>>,
}
impl Step {
    fn get(path: &'static str, response: Value) -> Self {
        Self {
            method: "GET",
            path,
            body: None,
            response: serde_json::to_vec(&response).unwrap(),
            status: "200 OK",
            extra_headers: "",
            before_response: None,
        }
    }
    fn post(id: Id, response: Value) -> Self {
        Self {
            method: "POST",
            path: POST,
            body: Some(wire_body(id)),
            response: serde_json::to_vec(&response).unwrap(),
            status: "200 OK",
            extra_headers: "",
            before_response: None,
        }
    }
    fn raw(mut self, raw: impl Into<Vec<u8>>) -> Self {
        self.response = raw.into();
        self
    }
    fn challenge(mut self) -> Self {
        self.status = "403 Forbidden";
        self.extra_headers = "cf-mitigated: challenge\r\n";
        self.response = b"synthetic challenge body not retained".to_vec();
        self
    }
}
fn prefix() -> Vec<Step> {
    vec![
        Step::get(GET_PROFILE, profile()),
        Step::get(GET_ROOM, room()),
        Step::get(AROUND, json!({"items":[card()]})),
    ]
}
fn preflight() -> Vec<Step> {
    let mut steps = prefix();
    steps.extend([
        Step::get(REPLIES, json!({"items":[],"prev_cursor":null})),
        Step::get(AROUND, json!({"items":[card()]})),
    ]);
    steps
}
fn server(steps: Vec<Step>) -> (url::Url, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = url::Url::parse(&format!(
        "http://{}/backend-api",
        listener.local_addr().unwrap()
    ))
    .unwrap();
    let worker = thread::spawn(move || {
        for step in steps {
            let deadline = Instant::now() + Duration::from_secs(8);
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
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut reader = BufReader::new(&mut stream);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert_eq!(
                line.trim(),
                format!("{} {} HTTP/1.1", step.method, step.path)
            );
            let mut headers = std::collections::BTreeMap::new();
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
            let len = headers
                .get("content-length")
                .map(|s| s.parse::<usize>().unwrap())
                .unwrap_or(0);
            let mut bytes = vec![0; len];
            reader.read_exact(&mut bytes).unwrap();
            match step.body {
                Some(expected) => {
                    assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), expected)
                }
                None => assert!(bytes.is_empty()),
            }
            if let Some(hook) = step.before_response {
                hook();
            }
            write!(stream,"HTTP/1.1 {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n{}\r\n",step.status,step.response.len(),step.extra_headers).unwrap();
            stream.write_all(&step.response).unwrap();
        }
        thread::sleep(Duration::from_millis(50));
        assert!(
            matches!(listener.accept(),Err(e) if e.kind()==std::io::ErrorKind::WouldBlock),
            "unexpected retry or follow-up"
        );
    });
    (url, worker)
}
fn run(
    admission: OptionSendAdmission,
    steps: Vec<Step>,
    cancel: Arc<AtomicBool>,
) -> OptionSendTransportCompletion {
    let (root, worker) = server(steps);
    let result = admission.send_for_desktop_fixture(Some(root), cancel);
    worker.join().unwrap();
    result
}

fn challenge_schedules(f: &mut Fixture) -> (Id, Id) {
    let account = f.state.account(f.account).unwrap().clone();
    let mut other = Account::new("Other", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    other.remote_profile = Some("independent-profile".into());
    other.remote_room = Some("independent-room".into());
    f.state.add_account(other.clone()).unwrap();
    let first = f
        .state
        .add_schedule(
            crate::schedule::Schedule::new(account, "future", "future text", 0, 1, Some(10))
                .unwrap(),
        )
        .unwrap();
    let unrelated = f
        .state
        .add_schedule(
            crate::schedule::Schedule::new(other, "outside", "other text", 0, 1, Some(10)).unwrap(),
        )
        .unwrap();
    f.store.save(&f.state).unwrap();
    (first, unrelated)
}

#[test]
fn exact_option_challenge_at_read_or_post_is_durable_unknown_and_local_pause() {
    for at_post in [false, true] {
        let mut f = Fixture::new();
        let (sid, other) = challenge_schedules(&mut f);
        let before = f.state.messages(f.account).to_vec();
        let a = f.admit();
        let id = a.request_id();
        let cancel = Arc::new(AtomicBool::new(false));
        let steps = if at_post {
            let mut steps = preflight();
            steps.push(Step::post(id, ack(id)).challenge());
            steps
        } else {
            vec![Step::get(GET_PROFILE, profile()).challenge()]
        };
        let completion = run(a, steps, cancel.clone());
        assert_eq!(
            completion.current_dot_challenge_account(&f.state, &f.credentials, Some(&cancel)),
            Some(f.account)
        );
        let report = f
            .store
            .finish_option_transport(&mut f.state, &f.credentials, completion, Some(&cancel))
            .unwrap();
        assert_eq!(report.completion.state, OptionSendState::Unknown);
        assert!(!report.receipt_observed());
        assert_eq!(report.challenge_account(), Some(f.account));
        assert_eq!(f.state.messages(f.account), before);
        assert!(
            f.state
                .schedules
                .iter()
                .find(|s| s.id == sid)
                .unwrap()
                .next_at_ms
                .is_none()
        );
        assert!(
            f.state
                .schedules
                .iter()
                .find(|s| s.id == other)
                .unwrap()
                .next_at_ms
                .is_some()
        );
        assert_eq!(
            f.state.option_send_journal.state_for_request(id),
            Some(OptionSendState::Unknown)
        );
        let raw = std::fs::read(&f.path).unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains("synthetic challenge body"));
        let durable: Snapshot = serde_json::from_slice(&raw).unwrap();
        assert_eq!(durable.schedules, f.state.schedules);
        assert_eq!(durable.messages(f.account), before);
        assert!(OptionSendReview::prepare(&f.state, &f.credentials, f.account, f.row, 1).is_err());
    }
}

#[test]
fn option_challenge_stale_scope_generic_403_or_cancelled_post_guard_never_pauses() {
    for mode in 0..5 {
        let mut f = Fixture::new();
        let (sid, _) = challenge_schedules(&mut f);
        let a = f.admit();
        let id = a.request_id();
        let cancel = Arc::new(AtomicBool::new(false));
        let replacement = Arc::new(AtomicBool::new(false));
        let mut step = Step::get(GET_PROFILE, profile()).challenge();
        if mode == 0 {
            step.extra_headers = "";
        } else if mode == 1 {
            let stop = cancel.clone();
            step.before_response = Some(Box::new(move || stop.store(true, Ordering::Release)));
        }
        let completion = run(a, vec![step], cancel.clone());
        if mode == 2 {
            f.credentials
                .set(f.account, "new-generation".into())
                .unwrap();
        }
        if mode == 3 {
            cancel.store(true, Ordering::Release);
        }
        let live = if mode == 4 {
            Some(&replacement)
        } else {
            Some(&cancel)
        };
        assert_eq!(
            completion.current_dot_challenge_account(&f.state, &f.credentials, live),
            None
        );
        let report = f
            .store
            .finish_option_transport(&mut f.state, &f.credentials, completion, live)
            .unwrap();
        assert_eq!(report.challenge_account(), None);
        assert!(!report.receipt_observed());
        assert_eq!(
            f.state.option_send_journal.state_for_request(id),
            Some(OptionSendState::Unknown)
        );
        assert!(
            f.state
                .schedules
                .iter()
                .find(|s| s.id == sid)
                .unwrap()
                .next_at_ms
                .is_some()
        );
    }
}

#[test]
fn option_challenge_ephemeral_current_proof_not_false_durable_pause_on_stale_prior() {
    let mut f = Fixture::new();
    let (sid, _) = challenge_schedules(&mut f);
    let a = f.admit();
    let id = a.request_id();
    let cancel = Arc::new(AtomicBool::new(false));
    let completion = run(
        a,
        vec![Step::get(GET_PROFILE, profile()).challenge()],
        cancel.clone(),
    );
    let mut newer = f.state.clone();
    newer
        .accounts
        .iter_mut()
        .find(|a| a.id != f.account)
        .unwrap()
        .name = "newer".into();
    f.store.save(&newer).unwrap();
    let before = std::fs::read(&f.path).unwrap();
    // Actual transport completed only after its durable guard; the same
    // UI scope may stop auto work now, but stale full prior cannot commit.
    assert_eq!(
        completion.current_dot_challenge_account(&f.state, &f.credentials, Some(&cancel)),
        Some(f.account)
    );
    assert!(
        f.store
            .finish_option_transport(&mut f.state, &f.credentials, completion, Some(&cancel))
            .is_err()
    );
    assert_eq!(std::fs::read(&f.path).unwrap(), before);
    assert_eq!(
        newer.option_send_journal.state_for_request(id),
        Some(OptionSendState::Claimed)
    );
    assert!(
        newer
            .schedules
            .iter()
            .find(|s| s.id == sid)
            .unwrap()
            .next_at_ms
            .is_some()
    );
}

#[test]
fn option_transport_exact_once_and_durable_unknown_even_with_echo() {
    let mut f = Fixture::new();
    let admission = f.admit();
    let id = admission.request_id();
    let cancel = Arc::new(AtomicBool::new(false));
    let mut steps = prefix();
    // Bounded source-defined backward pagination, only exact returned cursor.
    let mut irrelevant = reply();
    irrelevant["id"] = json!("other-reply");
    irrelevant["reply_to"]["message_id"] = json!("other-question");
    steps.extend([
        Step::get(
            REPLIES,
            json!({"items":[irrelevant],"prev_cursor":"opaque/next"}),
        ),
        Step::get(BEFORE, json!({"items":[],"prev_cursor":null})),
        Step::get(AROUND, json!({"items":[card()]})),
        Step::post(id, ack(id)),
    ]);
    let result = run(admission, steps, cancel.clone());
    f.finish(result, Some(&cancel), true);
}

#[test]
fn option_transport_missing_or_contradictory_echo_is_unknown_no_replay() {
    for mode in [
        "missing-relation",
        "missing-index",
        "missing-literal",
        "missing-human",
        "missing-room",
        "missing-workspace",
        "wrong-request",
        "wrong-actor",
        "wrong-index",
        "wrong-root",
        "duplicate",
        "http-error",
    ] {
        let mut f = Fixture::new();
        let a = f.admit();
        let id = a.request_id();
        let cancel = Arc::new(AtomicBool::new(false));
        let mut result = ack(id);
        match mode {
            "missing-relation" => {
                result.as_object_mut().unwrap().remove("reply_to");
            }
            "missing-index" => {
                result.as_object_mut().unwrap().remove("message_metadata");
            }
            "missing-literal" => {
                result.as_object_mut().unwrap().remove("content");
            }
            "missing-human" => {
                result.as_object_mut().unwrap().remove("account_user_id");
            }
            "missing-room" => {
                result.as_object_mut().unwrap().remove("room_id");
            }
            "missing-workspace" => {
                result.as_object_mut().unwrap().remove("account_id");
            }
            "wrong-request" => result["request_id"] = json!(Id::new_v4().to_string()),
            "wrong-actor" => result["account_user_id"] = json!("fixture-dot-member"),
            "wrong-index" => result["message_metadata"]["option_picker"]["selection"] = json!(0),
            "wrong-root" => result["reply_root_message_id"] = json!("other-root"),
            _ => {}
        }
        let mut post = Step::post(id, result);
        if mode == "duplicate" {
            post = post.raw(format!(
                r#"{{"id":"duplicate","id":"different","request_id":"{id}"}}"#
            ));
        }
        if mode == "http-error" {
            post.status = "503 Service Unavailable";
        }
        let mut steps = preflight();
        steps.push(post);
        let result = run(a, steps, cancel.clone());
        f.finish(result, Some(&cancel), false);
    }
}

#[test]
fn option_transport_fresh_card_and_complete_scan_fences_before_post() {
    for mode in [
        "duplicate-profile",
        "duplicate-room-member",
        "terminal",
        "missing-selected",
        "new-revision",
        "mixed-card",
        "duplicate-card-key",
        "incomplete",
        "malformed-reply",
        "alternate-picker",
        "camel-picker",
        "targetless-picker",
        "nonhuman-picker",
        "contradictory-role",
        "contradictory-author",
        "observed-answer",
        "repeated-cursor",
        "changed-final-card",
    ] {
        let mut f = Fixture::new();
        let a = f.admit();
        let cancel = Arc::new(AtomicBool::new(false));
        let mut steps = prefix();
        match mode {
            "duplicate-profile" => {
                steps.truncate(1);
                steps[0].response=format!(r#"{{"id":"{PROFILE}","messaging_room_id":"{ROOM}","messaging_room_id":"wrong","status":"active"}}"#).into_bytes();
            }
            "duplicate-room-member" => {
                steps.truncate(2);
                steps[1].response=format!(r#"{{"id":"{ROOM}","type":"DM","app_source":"chatgpt:messaging","aeon_id":"{PROFILE}","members":[{{"account_user_id":"fixture-dot-member","account_user_id":"fixture-dot-member","aeon_id":"{PROFILE}"}},{{"account_user_id":"fixture-human"}}]}}"#).into_bytes();
            }
            "terminal" | "missing-selected" | "new-revision" | "mixed-card" => {
                let mut changed = card();
                match mode {
                    "terminal" => {
                        changed["message_metadata"]["option_picker"]["selected"] = json!(-1)
                    }
                    "missing-selected" => {
                        changed["message_metadata"]["option_picker"]
                            .as_object_mut()
                            .unwrap()
                            .remove("selected");
                    }
                    "new-revision" => changed["updated_at"] = json!("2026-01-01T00:00:11Z"),
                    "mixed-card" => changed["content"]["elicitation"] = Value::Null,
                    _ => unreachable!(),
                }
                steps[2] = Step::get(AROUND, json!({"items":[changed]}));
            }
            "duplicate-card-key" => {
                let raw = serde_json::to_string(&card())
                    .unwrap()
                    .replace(r#""selected":null"#, r#""selected":0,"selected":null"#);
                steps[2].response = format!(r#"{{"items":[{raw}]}}"#).into_bytes();
            }
            "incomplete" => steps.push(Step::get(REPLIES, json!({"items":[]}))),
            "malformed-reply" => {
                let mut r = reply();
                r["message_metadata"]["option_picker"]["selection"] = json!(8);
                steps.push(Step::get(REPLIES, json!({"items":[r],"prev_cursor":null})));
            }
            "alternate-picker"
            | "camel-picker"
            | "targetless-picker"
            | "nonhuman-picker"
            | "contradictory-role"
            | "contradictory-author" => {
                let mut r = reply();
                match mode {
                    "alternate-picker" => {
                        r.as_object_mut().unwrap().remove("message_metadata");
                        r["metadata"] = json!({"option_picker":{"selection":1}});
                    }
                    "camel-picker" => {
                        r.as_object_mut().unwrap().remove("message_metadata");
                        r["metadata"] = json!({"optionPicker":{"selection":1}});
                    }
                    "targetless-picker" => {
                        r.as_object_mut().unwrap().remove("reply_to");
                        r["message_metadata"]["option_picker"] = json!({});
                    }
                    "nonhuman-picker" => {
                        r["account_user_id"] = json!("fixture-dot-member");
                        r["message_metadata"]["option_picker"] = Value::Null;
                    }
                    "contradictory-role" => r["role"] = json!("assistant"),
                    "contradictory-author" => r["author"] = json!("bot"),
                    _ => unreachable!(),
                }
                steps.push(Step::get(REPLIES, json!({"items":[r],"prev_cursor":null})));
            }
            "observed-answer" => steps.push(Step::get(
                REPLIES,
                json!({"items":[reply()],"prev_cursor":null}),
            )),
            "repeated-cursor" => {
                let mut r = reply();
                r["id"] = json!("first");
                r["reply_to"]["message_id"] = json!("other-question");
                steps.push(Step::get(
                    REPLIES,
                    json!({"items":[r.clone()],"prev_cursor":"opaque/next"}),
                ));
                r["id"] = json!("next");
                steps.push(Step::get(
                    BEFORE,
                    json!({"items":[r],"prev_cursor":"opaque/next"}),
                ));
            }
            "changed-final-card" => {
                steps.push(Step::get(REPLIES, json!({"items":[],"prev_cursor":null})));
                let mut changed = card();
                changed["content"]["text"] = json!("Changed after review");
                steps.push(Step::get(AROUND, json!({"items":[changed]})));
            }
            _ => unreachable!(),
        }
        let result = run(a, steps, cancel.clone());
        f.finish(result, Some(&cancel), false);
    }
}

#[test]
fn option_transport_cancel_each_boundary_and_replacement_callback() {
    for boundary in 0..=5 {
        let mut f = Fixture::new();
        let a = f.admit();
        let id = a.request_id();
        let cancel = Arc::new(AtomicBool::new(false));
        let mut steps = preflight();
        steps.push(Step::post(id, ack(id)));
        steps.truncate(boundary + 1);
        let stop = cancel.clone();
        steps[boundary].before_response =
            Some(Box::new(move || stop.store(true, Ordering::Release)));
        let result = run(a, steps, cancel.clone());
        assert!(cancel.load(Ordering::Acquire));
        f.finish(result, Some(&cancel), false);
    }
    let mut f = Fixture::new();
    let a = f.admit();
    let id = a.request_id();
    let cancel = Arc::new(AtomicBool::new(false));
    let mut steps = preflight();
    steps.push(Step::post(id, ack(id)));
    let result = run(a, steps, cancel);
    let replacement = Arc::new(AtomicBool::new(false));
    f.finish(result, Some(&replacement), false);
    let mut f = Fixture::new();
    let a = f.admit();
    let cancel = Arc::new(AtomicBool::new(false));
    // Missing fixture root never accesses any network, even without cancellation.
    let result = a.send_for_desktop_fixture(None, cancel.clone());
    f.finish(result, Some(&cancel), false);
}

#[test]
fn option_transport_persisted_row_change_with_unchanged_journal_blocks_followup() {
    let mut f = Fixture::new();
    let a = f.admit();
    let cancel = Arc::new(AtomicBool::new(false));
    let original = std::fs::read(&f.path).unwrap();
    let mut changed: Snapshot = serde_json::from_slice(&original).unwrap();
    changed.conversations.get_mut(&f.account).unwrap().messages[0]
        .text
        .push_str(" (tampered local row)");
    let path = f.path.clone();
    let tampered = serde_json::to_vec(&changed).unwrap();
    let mut step = Step::get(GET_PROFILE, profile());
    // Simulate an uncooperative local writer to our private synthetic
    // workspace; exact journal remains unchanged, but the row no longer
    // matches its durable reservation. No later GET/POST is admitted.
    step.before_response = Some(Box::new(move || std::fs::write(path, tampered).unwrap()));
    let result = run(a, vec![step], cancel.clone());
    std::fs::write(&f.path, original).unwrap();
    f.finish(result, Some(&cancel), false);
}
