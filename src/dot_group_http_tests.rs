//! End-to-end native Dot transport and local exclusive-owner journal fixture.
//! Only the private DotHttp test constructor can address loopback; there is
//! no production endpoint override or real provider credential.
use super::*;
use crate::{
    Room, RoomMode, Store,
    room_async_projection::RoomProjection,
    room_dot_dispatch::{DotRoomCompletion, DotRoomDispatch},
};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};

fn make_account(suffix: &str) -> Account {
    let mut a = Account::new(suffix, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    a.set_dot_account_id(&format!("workspace-{suffix}"))
        .unwrap();
    a.remote_room = Some(format!("room-{suffix}"));
    a.remote_profile = Some(format!("profile-{suffix}"));
    a
}
fn room(s: &Snapshot, owner: Id) -> &Room {
    s.rooms.iter().find(|r| r.id == owner).unwrap()
}
fn room_mut(s: &mut Snapshot, owner: Id) -> &mut Room {
    s.rooms.iter_mut().find(|r| r.id == owner).unwrap()
}
fn pin(s: &Snapshot, owner: Id, member: Id) -> RoomProjection {
    RoomProjection::capture(
        s,
        member,
        owner,
        room(s, owner).member_epoch(member).unwrap().joined_at_ms,
    )
    .unwrap()
}
fn claim(st: &Store, s: &mut Snapshot, owner: Id, member: Id, text: &str) -> DotRoomDispatch {
    room_mut(s, owner).submit(text.into(), &[member]).unwrap();
    let dispatch = st.claim_dot_room_turn(s, owner, true).unwrap().unwrap();
    assert_eq!(dispatch.account().id, member);
    assert_eq!(dispatch.message().text, text);
    // Read the actual durable JSON before the socket request. Store::load
    // intentionally recovers Sending as Unknown; raw snapshot proves claim.
    let durable: Snapshot = serde_json::from_slice(&std::fs::read(st.path()).unwrap()).unwrap();
    assert_eq!(durable.messages(member).last().unwrap(), dispatch.message());
    assert_eq!(dispatch.message().delivery, Delivery::Sending);
    dispatch
}
fn send(root: &url::Url, dispatch: DotRoomDispatch, token: &str) -> DotRoomCompletion {
    dispatch.send_via_fixture(|account, message| {
        let adapter = Adapter::for_account(account)?;
        let http = DotHttp {
            adapter: &adapter,
            account,
            secret: Some(token),
            root: root.clone(),
        };
        http.send_text(message, message.id, &AtomicBool::new(false))
    })
}
fn history(root: &url::Url, a: &Account, token: &str, after: &str) -> HistoryPage {
    let adapter = Adapter::for_account(a).unwrap();
    DotHttp {
        adapter: &adapter,
        account: a,
        secret: Some(token),
        root: root.clone(),
    }
    .history_page(Some(after), 32)
    .unwrap()
}
#[derive(Debug)]
struct Request {
    line: String,
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
}
fn read_request(s: &mut TcpStream) -> Request {
    s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    let mut reader = BufReader::new(s);
    let mut raw = String::new();
    reader.read_line(&mut raw).unwrap();
    let line = raw.trim_end().to_owned();
    let mut headers = BTreeMap::new();
    loop {
        raw.clear();
        assert_ne!(reader.read_line(&mut raw).unwrap(), 0);
        if raw == "\r\n" {
            break;
        }
        let (k, v) = raw.split_once(':').unwrap();
        assert!(
            headers
                .insert(k.to_ascii_lowercase(), v.trim().to_owned())
                .is_none()
        );
    }
    let len = headers
        .get("content-length")
        .map_or(0, |s| s.parse::<usize>().unwrap());
    assert!(len <= MAX_TEXT + 4096);
    let mut body = vec![0; len];
    reader.read_exact(&mut body).unwrap();
    Request {
        line,
        headers,
        body,
    }
}
fn write_response(s: &mut TcpStream, body: Value) {
    let b = body.to_string();
    write!(s,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}",b.len()).unwrap();
}
fn accept_bounded(listener: &TcpListener) -> TcpStream {
    let start = Instant::now();
    loop {
        match listener.accept() {
            Ok((s, _)) => return s,
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    && start.elapsed() < Duration::from_secs(8) =>
            {
                thread::sleep(Duration::from_millis(5))
            }
            Err(e) => panic!("fixture accept: {e}"),
        }
    }
}
fn assert_scope(req: &Request, suffix: &str) {
    assert_eq!(
        req.headers["authorization"],
        format!("Bearer fixture-{suffix}-token")
    );
    assert_eq!(
        req.headers["chatgpt-account-id"],
        format!("workspace-{suffix}")
    );
    assert_eq!(
        req.headers["x-openai-expected-account-id"],
        format!("workspace-{suffix}")
    );
    assert_eq!(req.headers["origin"], "https://chatgpt.com");
    assert_eq!(req.headers["referer"], "https://chatgpt.com/dots");
    assert!(!req.headers.contains_key("cookie"));
}
fn accept_body(req: &Request, suffix: &str, text: &str, remote_id: &str) -> Value {
    assert_scope(req, suffix);
    assert_eq!(
        req.line,
        format!("POST /backend-api/messaging/rooms/room-{suffix}/messages HTTP/1.1")
    );
    let body: Value = serde_json::from_slice(&req.body).unwrap();
    let rid = body["request_id"].as_str().unwrap();
    assert!(Id::parse_str(rid).is_ok());
    assert_eq!(
        body,
        json!({"content":{"text":text,"attachments":[]},"request_id":rid,"idempotency_token":rid})
    );
    assert!(!String::from_utf8_lossy(&req.body).contains("PRIVATE-"));
    json!({"id":remote_id,"role":"user","room_id":format!("room-{suffix}"),"request_id":rid,"idempotency_token":rid})
}
fn history_req(req: &Request, suffix: &str, after: &str) {
    assert_scope(req, suffix);
    assert_eq!(
        req.line,
        format!(
            "GET /backend-api/messaging/rooms/room-{suffix}/messages?limit=32&after={after} HTTP/1.1"
        )
    );
    assert!(req.body.is_empty());
}
const INITIAL: &str = "Group user asks A only";
const A_REPLY: &str = "[FINAL] A observed contribution @b";
const B_PROMPT: &str = "User explicitly selects A contribution: [FINAL] A observed contribution @b";
const B_REPLY: &str = "B observed contribution";
const LATE_PROMPT: &str = "Group user explicitly asks A again";

#[test]
fn group_native_http_ack_observe_explicit_next_and_epoch_fences() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut state = Snapshot::default();
    let a = make_account("a");
    let b = make_account("b");
    let aid = a.id;
    let bid = b.id;
    for account in [&a, &b] {
        state.add_account(account.clone()).unwrap();
        let mut private = Message::new(
            Role::Assistant,
            format!("PRIVATE-{}-prior", account.name),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        private.remote_id = Some(format!("private-{}", account.name));
        private.created_at_ms = 1_000;
        state.append(account.id, private).unwrap();
    }
    let owner = state
        .create_owned_room("group", vec![aid, bid], RoomMode::Manual)
        .unwrap();
    assert!(state.require_direct_owner(aid).is_err());
    assert!(state.require_direct_owner(bid).is_err());
    assert!(room(&state, owner).messages.is_empty());
    store.save(&state).unwrap();
    let a_pin = pin(&state, owner, aid);
    let b_pin = pin(&state, owner, bid);
    let future_ms = crate::now_ms() + 10_000;
    let date =
        OffsetDateTime::from_unix_timestamp_nanos(i128::from(future_ms) * 1_000_000).unwrap();
    let timestamp = format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        date.year(),
        u8::from(date.month()),
        date.day(),
        date.hour(),
        date.minute(),
        date.second()
    );

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let root = url::Url::parse(&format!(
        "http://{}/backend-api",
        listener.local_addr().unwrap()
    ))
    .unwrap();
    let worker = thread::spawn(move || {
        let mut requests = Vec::new();
        for step in 0..7 {
            let mut socket = accept_bounded(&listener);
            let req = read_request(&mut socket);
            let body = match step {
                0 => accept_body(&req, "a", INITIAL, "ack-a"),
                1 | 2 => {
                    history_req(&req, "a", "ack-a");
                    json!({"room_id":"room-a","has_more":false,"items":[
                        {"id":"same-id-across-members","role":"assistant","room_id":"room-a","created_at":timestamp,"text":A_REPLY},
                        {"id":"private-a","role":"assistant","room_id":"room-a","created_at":"1970-01-01T00:00:01Z","text":"PRIVATE-a-prior"}
                    ]})
                }
                3 => accept_body(&req, "b", B_PROMPT, "ack-b"),
                4 => {
                    history_req(&req, "b", "ack-b");
                    json!({"room_id":"room-b","items":[{"id":"same-id-across-members","role":"assistant","room_id":"room-b","created_at":timestamp,"text":B_REPLY}]})
                }
                5 => {
                    history_req(&req, "a", "ack-a");
                    json!({"room_id":"room-a","items":[{"id":"stale-a","role":"assistant","room_id":"room-a","created_at":timestamp,"text":"From previous membership"}]})
                }
                _ => accept_body(&req, "a", LATE_PROMPT, "ack-after-restart"),
            };
            write_response(&mut socket, body);
            requests.push(req);
        }
        assert!(
            listener.accept().is_err(),
            "unexpected automatic relay/retry"
        );
        requests
    });

    let dispatch = claim(&store, &mut state, owner, aid, INITIAL);
    let mid_a = dispatch.turn();
    let ack = store
        .finish_dot_room_dispatch(&mut state, send(&root, dispatch, "fixture-a-token"))
        .unwrap();
    assert_eq!(ack.turn, mid_a);
    assert_eq!(ack.remote_id, "ack-a");
    assert_eq!(room(&state, owner).messages.len(), 1);
    assert_eq!(room(&state, owner).messages[0].role, Role::User);
    assert!(room(&state, owner).queue.is_empty());
    assert_eq!(
        state.messages(aid).last().unwrap().remote_id.as_deref(),
        Some("ack-a")
    );

    let page = history(&root, &a, "fixture-a-token", "ack-a");
    let merge = a_pin.merge_page(&mut state, page).unwrap();
    assert_eq!(merge.group.added, 1);
    store.save(&state).unwrap();
    let first_reply = room(&state, owner).messages.last().unwrap().clone();
    assert_eq!(first_reply.member, Some(aid));
    assert_eq!(first_reply.text, A_REPLY);
    // [FINAL] and @mention in uncorrelated observation cannot drive the group.
    assert!(!first_reply.final_deliverable);
    assert!(room(&state, owner).queue.is_empty());
    assert!(room(&state, owner).active.is_none());
    let merge = a_pin
        .merge_page(&mut state, history(&root, &a, "fixture-a-token", "ack-a"))
        .unwrap();
    assert_eq!(merge.group.added, 0);
    assert_eq!(merge.group.updated, 0);
    assert_eq!(
        room(&state, owner).messages.last().unwrap().id,
        first_reply.id
    );
    assert_eq!(room(&state, owner).messages.len(), 2);

    // Only a fresh explicit user selection creates B's next turn.
    let selected = format!(
        "User explicitly selects A contribution: {}",
        first_reply.text
    );
    assert_eq!(selected, B_PROMPT);
    let dispatch = claim(&store, &mut state, owner, bid, &selected);
    let mid_b = dispatch.turn();
    let ack = store
        .finish_dot_room_dispatch(&mut state, send(&root, dispatch, "fixture-b-token"))
        .unwrap();
    assert_eq!(ack.turn, mid_b);
    assert_eq!(ack.remote_id, "ack-b");
    assert_eq!(room(&state, owner).messages.len(), 3);
    let result = b_pin
        .merge_page(&mut state, history(&root, &b, "fixture-b-token", "ack-b"))
        .unwrap();
    assert_eq!(result.group.added, 1);
    store.save(&state).unwrap();
    assert_eq!(room(&state, owner).messages.len(), 4);
    assert_eq!(
        room(&state, owner).messages.last().unwrap().member,
        Some(bid)
    );
    assert_eq!(
        room(&state, owner)
            .messages
            .iter()
            .filter(|m| m.remote_id.as_deref() == Some("same-id-across-members"))
            .count(),
        2
    );
    assert!(
        !room(&state, owner)
            .messages
            .iter()
            .any(|m| m.text.contains("PRIVATE-"))
    );
    assert_eq!(
        state
            .messages(bid)
            .iter()
            .filter(|m| m.text == A_REPLY)
            .count(),
        0
    );

    // A history request completed under the previous ownership epoch.
    let old_epoch = room(&state, owner).member_epoch(aid).unwrap();
    let stale = history(&root, &a, "fixture-a-token", "ack-a");
    state.remove_owned_member(owner, aid).unwrap();
    assert!(state.require_direct_owner(aid).is_ok());
    state.add_owned_member(owner, aid).unwrap();
    assert_ne!(
        room(&state, owner).member_epoch(aid).unwrap().id,
        old_epoch.id
    );
    store.save(&state).unwrap();
    let before = serde_json::to_vec(&state).unwrap();
    assert!(matches!(
        a_pin.merge_page(&mut state, stale),
        Err(Error::Conflict)
    ));
    assert_eq!(serde_json::to_vec(&state).unwrap(), before);
    assert!(
        !state
            .messages(aid)
            .iter()
            .any(|m| m.remote_id.as_deref() == Some("stale-a"))
    );

    // Another real ACK is received after durable claim, but its local callback
    // is delayed through restart and another leave/rejoin. Never revive the
    // Unknown journal or infer new membership authority.
    let dispatch = claim(&store, &mut state, owner, aid, LATE_PROMPT);
    let late_mid = dispatch.turn();
    let completion = send(&root, dispatch, "fixture-a-token");
    assert!(state.remove_owned_member(owner, aid).is_err());
    let mut restarted = store.load().unwrap();
    for (member, mid, remote) in [(aid, mid_a, "ack-a"), (bid, mid_b, "ack-b")] {
        let row = restarted
            .messages(member)
            .iter()
            .find(|m| m.id == mid)
            .unwrap();
        assert_eq!(row.delivery, Delivery::Accepted);
        assert_eq!(row.remote_id.as_deref(), Some(remote));
    }
    assert_eq!(
        restarted
            .messages(aid)
            .iter()
            .find(|m| m.id == late_mid)
            .unwrap()
            .delivery,
        Delivery::Unknown
    );
    let old_epoch = room(&restarted, owner).member_epoch(aid).unwrap();
    restarted.remove_owned_member(owner, aid).unwrap();
    restarted.add_owned_member(owner, aid).unwrap();
    assert_ne!(
        room(&restarted, owner).member_epoch(aid).unwrap().id,
        old_epoch.id
    );
    store.save(&restarted).unwrap();
    let durable = std::fs::read(store.path()).unwrap();
    assert!(matches!(
        store.finish_dot_room_dispatch(&mut restarted, completion),
        Err(Error::Conflict)
    ));
    assert_eq!(std::fs::read(store.path()).unwrap(), durable);
    assert_eq!(
        restarted
            .messages(aid)
            .iter()
            .find(|m| m.id == late_mid)
            .unwrap()
            .delivery,
        Delivery::Unknown
    );
    assert!(
        !restarted
            .messages(aid)
            .iter()
            .any(|m| m.remote_id.as_deref() == Some("ack-after-restart"))
    );
    let requests = worker.join().unwrap();
    assert_eq!(requests.len(), 7);
    for (step, id) in [(0, mid_a), (3, mid_b), (6, late_mid)] {
        let body: Value = serde_json::from_slice(&requests[step].body).unwrap();
        assert_eq!(body["request_id"], id.to_string());
    }
}

#[test]
fn reviewed_unsent_queue_exact_http_once_and_ambiguous_ack() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("queue.json")).lock().unwrap();
    let mut state = Snapshot::default();
    let a = make_account("queue");
    state.add_account(a.clone()).unwrap();
    let mut credentials = crate::Credentials::default();
    credentials.set(a.id, "fixture-queue-token".into()).unwrap();
    let first = store
        .enqueue_dot_unsent(&mut state, a.id, &credentials, "first queue text".into())
        .unwrap();
    let second = store
        .enqueue_dot_unsent(&mut state, a.id, &credentials, "second queue text".into())
        .unwrap();
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let root = url::Url::parse(&format!(
        "http://{}/backend-api",
        listener.local_addr().unwrap()
    ))
    .unwrap();
    // Queue and review perform no socket action.
    let review = state.preview_dot_unsent(a.id, &credentials).unwrap();
    assert!(listener.accept().is_err());
    assert_eq!(review.item().id(), first);
    let server = thread::spawn(move || {
        for (id, text, remote) in [
            (first, "first queue text", "queue-remote"),
            (second, "second queue text", "ambiguous-remote"),
        ] {
            let mut stream = accept_bounded(&listener);
            let req = read_request(&mut stream);
            let body: Value = serde_json::from_slice(&req.body).unwrap();
            assert_eq!(body["request_id"], id.to_string());
            let mut ack = accept_body(&req, "queue", text, remote);
            if id == second {
                // Idempotency token still matches; missing request echo is ambiguous.
                ack.as_object_mut().unwrap().remove("request_id");
            }
            write_response(&mut stream, ack);
        }
        // Any repeat, including ambiguous second ACK, would be a bug.
        let deadline = Instant::now() + Duration::from_millis(300);
        while Instant::now() < deadline {
            assert!(listener.accept().is_err(), "unexpected third request");
            thread::sleep(Duration::from_millis(10));
        }
    });
    for (id, expected) in [(first, Delivery::Accepted), (second, Delivery::Unknown)] {
        let review = state.preview_dot_unsent(a.id, &credentials).unwrap();
        let claim = store
            .claim_dot_unsent(
                &mut state,
                &credentials,
                &review,
                review.approval_sha256(),
                false,
            )
            .unwrap();
        let persisted: Snapshot =
            serde_json::from_slice(&std::fs::read(store.path()).unwrap()).unwrap();
        let row = persisted
            .messages(a.id)
            .iter()
            .find(|m| m.id == id)
            .unwrap();
        assert_eq!(row.delivery, Delivery::Sending);
        assert_eq!(claim.message_id(), id);
        let adapter = Adapter::for_account(claim.target()).unwrap();
        let result = DotHttp {
            adapter: &adapter,
            account: claim.target(),
            secret: Some("fixture-queue-token"),
            root: root.clone(),
        }
        .send_text(row, id, &AtomicBool::new(false));
        assert_eq!(
            store
                .finish_dot_unsent_claim(&mut state, &credentials, claim, result)
                .unwrap(),
            expected
        );
    }
    assert!(state.dot_unsent.is_empty());
    assert_eq!(state.messages(a.id).len(), 2);
    server.join().unwrap();
}
