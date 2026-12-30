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
fn serve_proof(listener: &TcpListener, suffix: &str) {
    let mut socket = accept_bounded(listener);
    let req = read_request(&mut socket);
    assert_scope(&req, suffix);
    assert_eq!(
        req.line,
        format!("GET /backend-api/tbo/profile-{suffix} HTTP/1.1")
    );
    assert!(req.body.is_empty());
    write_response(
        &mut socket,
        json!({"id":format!("profile-{suffix}"),"display_name":suffix,"messaging_room_id":format!("room-{suffix}"),"status":"active"}),
    );
    let mut socket = accept_bounded(listener);
    let req = read_request(&mut socket);
    assert_scope(&req, suffix);
    assert_eq!(
        req.line,
        format!("GET /backend-api/messaging/rooms/room-{suffix} HTTP/1.1")
    );
    assert!(req.body.is_empty());
    write_response(
        &mut socket,
        json!({"type":"DM","app_source":"chatgpt:messaging","id":format!("room-{suffix}"),"aeon_id":format!("profile-{suffix}"),"members":[{"account_user_id":"fixture-dot","aeon_id":format!("profile-{suffix}")},{"account_user_id":"fixture-human"}]}),
    );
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
            serve_proof(&listener, if matches!(step, 3 | 4) { "b" } else { "a" });
            let mut socket = accept_bounded(&listener);
            let req = read_request(&mut socket);
            let body = match step {
                0 => accept_body(&req, "a", INITIAL, "ack-a"),
                1 | 2 => {
                    history_req(&req, "a", "ack-a");
                    json!({"room_id":"room-a","has_more":false,"items":[
                        {"id":"same-id-across-members","role":"assistant","account_user_id":"fixture-dot","room_id":"room-a","created_at":timestamp,"text":A_REPLY},
                        {"id":"private-a","role":"assistant","account_user_id":"fixture-dot","room_id":"room-a","created_at":"1970-01-01T00:00:01Z","text":"PRIVATE-a-prior"}
                    ]})
                }
                3 => accept_body(&req, "b", B_PROMPT, "ack-b"),
                4 => {
                    history_req(&req, "b", "ack-b");
                    json!({"room_id":"room-b","items":[{"id":"same-id-across-members","role":"assistant","account_user_id":"fixture-dot","room_id":"room-b","created_at":timestamp,"text":B_REPLY}]})
                }
                5 => {
                    history_req(&req, "a", "ack-a");
                    json!({"room_id":"room-a","items":[{"id":"stale-a","role":"assistant","account_user_id":"fixture-dot","room_id":"room-a","created_at":timestamp,"text":"From previous membership"}]})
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
            serve_proof(&listener, "queue");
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

/// Private synthetic localhost transport only; production Adapter retains its
/// fixed Dot origin. Assert exact opaque query values, no ambient requests.
fn forward_fixture(
    a: &Account,
    generation: Id,
    after: Option<&str>,
    steps: Vec<(Option<String>, Value)>,
) -> Result<crate::dot_history_cursor::HistoryCatchUp> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let root = url::Url::parse(&format!(
        "http://{}/backend-api",
        listener.local_addr().unwrap()
    ))
    .unwrap();
    let worker = thread::spawn(move || {
        serve_proof(&listener, "cursor");
        for (expected, body) in steps {
            let mut stream = accept_bounded(&listener);
            let req = read_request(&mut stream);
            assert_scope(&req, "cursor");
            let parts = req.line.split_whitespace().collect::<Vec<_>>();
            assert_eq!(parts[0], "GET");
            let url = url::Url::parse(&format!("http://fixture{}", parts[1])).unwrap();
            assert_eq!(
                url.path(),
                "/backend-api/messaging/rooms/room-cursor/messages"
            );
            let mut query = url.query_pairs().into_owned().collect::<BTreeMap<_, _>>();
            assert_eq!(query.remove("limit").as_deref(), Some("32"));
            assert_eq!(query.remove("after"), expected);
            assert!(query.is_empty(), "only exact bounded forward query fields");
            assert!(req.body.is_empty());
            write_response(&mut stream, body);
        }
        let deadline = Instant::now() + Duration::from_millis(150);
        while Instant::now() < deadline {
            assert!(
                listener.accept().is_err(),
                "unexpected continuation request"
            );
            thread::sleep(Duration::from_millis(5));
        }
    });
    let adapter = Adapter::for_account(a).unwrap();
    let result = DotHttp {
        adapter: &adapter,
        account: a,
        secret: Some("fixture-cursor-token"),
        root,
    }
    .history_catch_up(after, generation, &AtomicBool::new(false));
    worker.join().unwrap();
    result
}
fn cursor_row(id: &str, text: &str, time: &str) -> Value {
    json!({"id":id,"room_id":"room-cursor","role":"assistant","account_user_id":"fixture-dot","text":text,"created_at":time})
}
#[test]
fn opaque_next_only_empty_page_overlap_and_tombstone_forward_merge() {
    use crate::{Credentials, dot_history_cursor::HistoryCredential};
    let a = make_account("cursor");
    let mut credentials = Credentials::default();
    credentials
        .set(a.id, "fixture-cursor-token".into())
        .unwrap();
    let mut state = Snapshot::default();
    state.add_account(a.clone()).unwrap();
    let generation = HistoryCredential::capture(
        &state,
        &credentials,
        a.id,
        crate::active_route::RouteUse::Direct,
    )
    .unwrap()
    .for_account(&a)
    .unwrap()
    .1;
    let mut anchor = Message::new(Role::User, "anchor".into(), None, Delivery::Accepted).unwrap();
    anchor.remote_id = Some("anchor".into());
    anchor.created_at_ms = 1;
    state.append(a.id, anchor).unwrap();
    let scan=forward_fixture(&a,generation,Some("anchor"),vec![
        (Some("anchor".into()),json!({"room_id":"room-cursor","next_cursor":"opaque+/=? space","prev_cursor":"older-token","items":[cursor_row("second","two","2026-01-01T00:00:02Z"),cursor_row("first","one","2026-01-01T00:00:01Z")]})),
        (Some("opaque+/=? space".into()),json!({"items":[],"next_cursor":"opaque:second&"})),
        (Some("opaque:second&".into()),json!({"items":[cursor_row("third","three","2026-01-01T00:00:03Z"),cursor_row("second","two updated","2026-01-01T00:00:02Z"),json!({"id":"first","room_id":"room-cursor","deleted_at":"2026-01-01T00:01:00Z"})],"has_more":false,"prev_cursor":"never-follow-this"})),
    ]).unwrap();
    let report = scan.report();
    assert_eq!(
        (
            report.pages,
            report.observed_ids,
            report.empty_pages,
            report.duplicate_ids
        ),
        (3, 3, 1, 2)
    );
    assert!(!report.has_more && report.has_previous_cursor && report.gaps.is_empty());
    assert_eq!(scan.observed_deletions()[0].remote_id, "first");
    let merge = scan.merge_direct(&mut state, &credentials).unwrap();
    assert_eq!(merge.added, 3);
    assert!(merge.updated >= 2);
    let visible = state
        .messages(a.id)
        .iter()
        .filter_map(|m| m.remote_id.as_deref())
        .filter(|id| state.dot_message_deleted_at(a.id, id).is_none())
        .collect::<Vec<_>>();
    assert_eq!(visible, vec!["anchor", "second", "third"]);
    assert!(state.dot_message_deleted_at(a.id, "first").is_some());
    assert_eq!(
        state
            .messages(a.id)
            .iter()
            .find(|m| m.remote_id.as_deref() == Some("second"))
            .unwrap()
            .text,
        "two updated"
    );
}
#[test]
fn forward_cursor_loop_empty_budget_repeated_page_and_legacy_gap() {
    use crate::dot_history_cursor::HistoryGap;
    let a = make_account("cursor");
    let generation = Id::new_v4();
    let repeated = forward_fixture(
        &a,
        generation,
        None,
        vec![
            (None, json!({"items":[],"next_cursor":"loop"})),
            (
                Some("loop".into()),
                json!({"items":[],"next_cursor":"loop"}),
            ),
        ],
    )
    .unwrap();
    assert_eq!(repeated.report().pages, 2);
    assert_eq!(repeated.report().gaps, vec![HistoryGap::CursorLoop]);
    let row = cursor_row("same", "same", "2026-01-01T00:00:01Z");
    let repeated = forward_fixture(
        &a,
        generation,
        None,
        vec![
            (None, json!({"items":[row.clone()],"next_cursor":"first"})),
            (
                Some("first".into()),
                json!({"items":[row],"next_cursor":"fresh-token"}),
            ),
        ],
    )
    .unwrap();
    assert_eq!(repeated.report().duplicate_ids, 1);
    assert_eq!(repeated.report().gaps, vec![HistoryGap::RepeatedPage]);
    let budget = forward_fixture(
        &a,
        generation,
        None,
        (0..4)
            .map(|i| {
                (
                    (i > 0).then(|| format!("cursor-{i}")),
                    json!({"items":[],"next_cursor":format!("cursor-{}",i+1)}),
                )
            })
            .collect(),
    )
    .unwrap();
    assert_eq!(budget.report().pages, 4);
    assert_eq!(budget.report().empty_pages, 4);
    assert_eq!(budget.report().gaps, vec![HistoryGap::PageBudget]);
    let legacy = forward_fixture(
        &a,
        generation,
        None,
        vec![(
            None,
            json!({"items":[],"has_more":true,"prev_cursor":"older-only"}),
        )],
    )
    .unwrap();
    assert_eq!(legacy.report().gaps, vec![HistoryGap::MissingForwardCursor]);
    assert!(legacy.report().has_previous_cursor);
    let full_rows = (0..32)
        .map(|n| cursor_row(&format!("full-{n}"), "body", "2026-01-01T00:00:01Z"))
        .collect::<Vec<_>>();
    let full = forward_fixture(
        &a,
        generation,
        None,
        vec![(None, json!({"items":full_rows}))],
    )
    .unwrap();
    assert!(full.report().has_more);
    assert_eq!(full.report().gaps, vec![HistoryGap::MissingForwardCursor]);
    assert_eq!(full.report().observed_ids, 32);

    let explicit_end=forward_fixture(&a,generation,None,vec![(None,json!({"items":[],"has_more":false,"next_cursor":"future-anchor","prev_cursor":"older"}))]).unwrap();
    assert!(explicit_end.report().gaps.is_empty() && !explicit_end.report().has_more);
    let invalid = forward_fixture(
        &a,
        generation,
        None,
        vec![(None, json!({"items":[],"next_cursor":"bad\nvalue"}))],
    );
    assert!(matches!(invalid, Err(Error::Protocol)));
}
#[test]
fn forward_terminal_wholly_repeated_page_is_reported_as_gap() {
    use crate::dot_history_cursor::HistoryGap;
    let a = make_account("cursor");
    let mut credentials = crate::Credentials::default();
    credentials
        .set(a.id, "fixture-cursor-token".into())
        .unwrap();
    let mut state = Snapshot::default();
    state.add_account(a.clone()).unwrap();
    let generation = credentials.generation(a.id).unwrap();
    let row = cursor_row("same", "same", "2026-01-01T00:00:01Z");
    let scan = forward_fixture(
        &a,
        generation,
        None,
        vec![
            (None, json!({"items":[row.clone()],"next_cursor":"first"})),
            (
                Some("first".into()),
                json!({"items":[row],"has_more":false}),
            ),
        ],
    )
    .unwrap();
    // The server explicitly stopped, but did not provide any new record
    // on the wholly repeated continuation. Import its bounded observations,
    // rather than infer that it completed the requested window.
    assert_eq!(scan.report().pages, 2);
    assert_eq!(scan.report().observed_ids, 1);
    assert_eq!(scan.report().duplicate_ids, 1);
    assert!(!scan.report().has_more);
    assert_eq!(scan.report().gaps, vec![HistoryGap::RepeatedPage]);
    assert_eq!(
        scan.merge_direct(&mut state, &credentials).unwrap(),
        Merge {
            added: 1,
            updated: 0
        }
    );
    assert_eq!(state.messages(a.id).len(), 1);
}

#[test]
fn forward_terminal_overlap_with_changed_data_is_not_a_repeated_page() {
    let a = make_account("cursor");
    let mut credentials = crate::Credentials::default();
    credentials
        .set(a.id, "fixture-cursor-token".into())
        .unwrap();
    let mut state = Snapshot::default();
    state.add_account(a.clone()).unwrap();
    let generation = credentials.generation(a.id).unwrap();
    let row = cursor_row("same", "initial", "2026-01-01T00:00:01Z");
    let edited = cursor_row("same", "edited", "2026-01-01T00:00:01Z");
    let scan = forward_fixture(
        &a,
        generation,
        None,
        vec![
            (None, json!({"items":[row],"next_cursor":"first"})),
            (
                Some("first".into()),
                json!({"items":[edited],"has_more":false}),
            ),
        ],
    )
    .unwrap();
    assert_eq!(scan.report().duplicate_ids, 1);
    assert!(!scan.report().has_more);
    assert!(scan.report().gaps.is_empty());
    scan.merge_direct(&mut state, &credentials).unwrap();
    assert_eq!(state.messages(a.id).len(), 1);
    assert_eq!(state.messages(a.id)[0].text, "edited");
}

#[test]
fn terminal_overlap_compares_latest_observation_not_any_older_matching_row() {
    use crate::dot_history_cursor::HistoryGap;
    let a = make_account("cursor");
    let generation = Id::new_v4();
    let initial = cursor_row("same", "initial", "2026-01-01T00:00:01Z");
    let edited = cursor_row("same", "edited", "2026-01-01T00:00:01Z");
    let other = cursor_row("other", "new", "2026-01-01T00:00:02Z");
    for terminal_matches_latest in [false, true] {
        let terminal = if terminal_matches_latest {
            edited.clone()
        } else {
            initial.clone()
        };
        let scan = forward_fixture(
            &a,
            generation,
            None,
            vec![
                (
                    None,
                    json!({"items":[initial.clone()],"next_cursor":"first"}),
                ),
                (
                    Some("first".into()),
                    json!({"items":[edited.clone(),other.clone()],"next_cursor":"second"}),
                ),
                (
                    Some("second".into()),
                    json!({"items":[terminal],"has_more":false}),
                ),
            ],
        )
        .unwrap();
        assert_eq!(scan.report().pages, 3);
        assert_eq!(scan.report().duplicate_ids, 2);
        assert!(!scan.report().has_more);
        assert_eq!(
            scan.report().gaps,
            if terminal_matches_latest {
                vec![HistoryGap::RepeatedPage]
            } else {
                vec![]
            }
        );
    }
}

#[test]
fn forward_scan_rejects_stale_credential_generation_and_exact_account_change() {
    use crate::{Credentials, dot_history_cursor::ForwardScan};
    let a = make_account("cursor");
    let mut credentials = Credentials::default();
    credentials
        .set(a.id, "fixture-cursor-token".into())
        .unwrap();
    let generation = credentials.generation(a.id).unwrap();
    let mut state = Snapshot::default();
    state.add_account(a.clone()).unwrap();
    let scan = forward_fixture(
        &a,
        generation,
        None,
        vec![(
            None,
            json!({"items":[cursor_row("new","new","2026-01-01T00:00:01Z")]}),
        )],
    )
    .unwrap();
    credentials.remove(a.id);
    credentials
        .set(a.id, "fixture-cursor-token".into())
        .unwrap();
    assert!(matches!(
        scan.merge_direct(&mut state, &credentials),
        Err(Error::Conflict)
    ));
    assert!(state.messages(a.id).is_empty());
    let mut tracker = ForwardScan::new(&a, generation, None).unwrap();
    let token = tracker
        .accept(
            parse_page(
                &a,
                None,
                32,
                &json!({"items":[],"next_cursor":"scope-bound"}),
            )
            .unwrap(),
        )
        .unwrap()
        .unwrap();
    assert!(
        token
            .value(&a, credentials.generation(a.id).unwrap())
            .is_err()
    );
    let mut wrong = a.clone();
    wrong.remote_room = Some("other-room".into());
    assert!(token.value(&wrong, generation).is_err());
    // A naked page parsed without the exact returned continuation stamp is
    // never accepted as the next step, even under the same room.
    assert!(
        tracker
            .accept(parse_page(&a, None, 32, &json!({"items":[]})).unwrap())
            .is_err()
    );
}

fn group_history_fixture() -> (
    tempfile::TempDir,
    Store,
    Snapshot,
    crate::Credentials,
    Account,
    Id,
    Id,
    Id,
) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("group-cursors.json"))
        .lock()
        .unwrap();
    let a = make_account("cursor");
    let b = make_account("other");
    let c = make_account("third");
    let (aid, bid, cid) = (a.id, b.id, c.id);
    let mut state = Snapshot::default();
    for account in [&a, &b, &c] {
        state.add_account(account.clone()).unwrap();
    }
    let mut prior = Message::new(
        Role::Assistant,
        "PRIVATE-retained-prior".into(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    prior.remote_id = Some("prior-private".into());
    prior.created_at_ms = 1;
    state.append(aid, prior).unwrap();
    let owner = state
        .create_owned_room(
            "Group history fixture",
            vec![aid, bid, cid],
            RoomMode::Manual,
        )
        .unwrap();
    store.save(&state).unwrap();
    let dispatch = claim(&store, &mut state, owner, aid, "owned request");
    let completion = dispatch.send_via_fixture(|_, _| {
        Ok(crate::SendOutcome::Accepted {
            remote_id: Some("owned-anchor".into()),
        })
    });
    store
        .finish_dot_room_dispatch(&mut state, completion)
        .unwrap();
    let mut credentials = crate::Credentials::default();
    credentials.set(aid, "fixture-cursor-token".into()).unwrap();
    (dir, store, state, credentials, a, owner, bid, cid)
}
fn fixture_stamp(ms: u64) -> String {
    let date = OffsetDateTime::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000).unwrap();
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        date.year(),
        date.month() as u8,
        date.day(),
        date.hour(),
        date.minute(),
        date.second(),
        date.millisecond()
    )
}
#[test]
fn group_forward_cursor_chain_atomically_preserves_ownership_pending_and_active_queue() {
    use crate::dot_history_cursor::GroupHistoryScope;
    let (_dir, store, mut state, credentials, a, owner, bid, cid) = group_history_fixture();
    let aid = a.id;
    // A different member's durable claim and one queued turn stay immutable;
    // no observed reply may finish them or automatically forward anything.
    room_mut(&mut state, owner)
        .submit("next explicit group work".into(), &[bid, cid])
        .unwrap();
    let _pending_dispatch = store
        .claim_dot_room_turn(&mut state, owner, true)
        .unwrap()
        .unwrap();
    assert!(room(&state, owner).active.is_some());
    assert_eq!(room(&state, owner).queue.len(), 1);
    let before = serde_json::to_value(&state).unwrap();
    let (scope, _credential) =
        GroupHistoryScope::capture(&state, &credentials, owner, aid, true).unwrap();
    let anchor = scope.after().map(str::to_owned);
    assert_eq!(anchor.as_deref(), Some("owned-anchor"));
    let generation = credentials.generation(aid).unwrap();
    let timestamp =
        fixture_stamp(room(&state, owner).member_epoch(aid).unwrap().joined_at_ms + 1000);
    let unknown = |id: &str, text: &str| json!({"id":id,"room_id":"room-cursor","role":"assistant","account_user_id":"fixture-dot","text":text});
    let scan=forward_fixture(&a,generation,anchor.as_deref(),vec![
        (Some("owned-anchor".into()),json!({"items":[unknown("first-anchored","[FINAL] observed not causal"),unknown("prior-private","PRIVATE-retained-prior")],"next_cursor":"opaque group+/=?"})),
        (Some("opaque group+/=?".into()),json!({"items":[cursor_row("timed","timestamped contribution",&timestamp),unknown("pending-unsure","[FINAL] not correlated"),unknown("pending-deleted","pending deletion")],"next_cursor":"opaque second"})),
        (Some("opaque second".into()),json!({"items":[cursor_row("timed","timestamped contribution",&timestamp),json!({"id":"pending-deleted","room_id":"room-cursor","deleted_at":"2026-03-01T00:01:00Z"})],"has_more":false})),
    ]).unwrap();
    assert_eq!(scan.report().pages, 3);
    assert_eq!(scan.report().duplicate_ids, 2);
    assert!(scan.report().gaps.is_empty());
    let observed_ms =
        crate::now_ms().max(room(&state, owner).member_epoch(aid).unwrap().joined_at_ms);
    let batch = scan
        .merge_group(&mut state, &credentials, &scope, observed_ms)
        .unwrap();
    assert_eq!(batch.pending.pending_in_epoch, 1);
    assert_eq!(batch.pending.retired, 1);
    assert_eq!(batch.unknown_unanchored, 2);
    let rows = &room(&state, owner).messages;
    assert_eq!(
        rows.iter()
            .filter(|m| m.remote_id.as_deref() == Some("first-anchored"))
            .count(),
        1
    );
    assert_eq!(
        rows.iter()
            .filter(|m| m.remote_id.as_deref() == Some("timed"))
            .count(),
        1
    );
    assert!(!rows.iter().any(|m| matches!(
        m.remote_id.as_deref(),
        Some("pending-unsure" | "pending-deleted" | "prior-private")
    )));
    assert!(rows.iter().all(|m| !m.final_deliverable));
    assert!(
        state
            .messages(aid)
            .iter()
            .any(|m| m.remote_id.as_deref() == Some("pending-unsure"))
    );
    assert!(
        state
            .dot_message_deleted_at(aid, "pending-deleted")
            .is_some()
    );
    let after = serde_json::to_value(&state).unwrap();
    for field in [
        "active",
        "queue",
        "turns",
        "visits",
        "max_depth",
        "paused",
        "mode",
        "caps",
        "member_deliveries",
        "members",
        "member_epochs",
    ] {
        assert_eq!(
            before["rooms"][0][field], after["rooms"][0][field],
            "group coordination {field} changed"
        );
    }
    assert_eq!(before["accounts"], after["accounts"]);
    assert_eq!(
        before["conversations"][bid.to_string()],
        after["conversations"][bid.to_string()]
    );
    assert_eq!(
        before["conversations"][cid.to_string()],
        after["conversations"][cid.to_string()]
    );
    store.save(&state).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&std::fs::read(store.path()).unwrap()).unwrap(),
        after
    );
}
#[test]
fn group_forward_rejects_stale_epoch_revoked_credential_and_late_page_conflict() {
    use crate::dot_history_cursor::GroupHistoryScope;
    let (_dir, store, state, credentials, a, owner, bid, _) = group_history_fixture();
    let aid = a.id;
    let generation = credentials.generation(aid).unwrap();
    let (scope, _credential) =
        GroupHistoryScope::capture(&state, &credentials, owner, aid, true).unwrap();
    let anchor = scope.after().map(str::to_owned);
    let one = || {
        vec![(
            anchor.clone(),
            json!({"items":[{"id":"observed","room_id":"room-cursor","role":"assistant","account_user_id":"fixture-dot","text":"first"}]}),
        )]
    };
    // Changing a sibling membership also invalidates the group/epoch pin;
    // same exact member and remote room alone do not authorize this batch.
    let scan = forward_fixture(&a, generation, anchor.as_deref(), one()).unwrap();
    let mut changed = state.clone();
    changed.remove_owned_member(owner, bid).unwrap();
    changed.add_owned_member(owner, bid).unwrap();
    let before = serde_json::to_value(&changed).unwrap();
    assert!(matches!(
        scan.merge_group(&mut changed, &credentials, &scope, crate::now_ms()),
        Err(Error::Conflict)
    ));
    assert_eq!(serde_json::to_value(&changed).unwrap(), before);

    let scan = forward_fixture(&a, generation, anchor.as_deref(), one()).unwrap();
    let mut changed = state.clone();
    let mut rekeyed = credentials.clone();
    rekeyed.remove(aid);
    rekeyed.set(aid, "fixture-cursor-token".into()).unwrap();
    let before = serde_json::to_value(&changed).unwrap();
    assert!(matches!(
        scan.merge_group(&mut changed, &rekeyed, &scope, crate::now_ms()),
        Err(Error::Conflict)
    ));
    assert_eq!(serde_json::to_value(&changed).unwrap(), before);

    // A valid first page would add source + projected group reply. A later
    // same-ID role conflict rejects the entire batch, not just that page.
    let scan=forward_fixture(&a,generation,anchor.as_deref(),vec![
        (anchor.clone(),json!({"items":[{"id":"conflict","room_id":"room-cursor","role":"assistant","account_user_id":"fixture-dot","text":"first good"}],"next_cursor":"next"})),
        (Some("next".into()),json!({"items":[{"id":"conflict","room_id":"room-cursor","role":"user","account_user_id":"fixture-human","text":"wrong role"}],"has_more":false})),
    ]).unwrap();
    let original_bytes = std::fs::read(store.path()).unwrap();
    let mut changed = state;
    let before = serde_json::to_value(&changed).unwrap();
    assert!(
        scan.merge_group(&mut changed, &credentials, &scope, crate::now_ms())
            .is_err()
    );
    assert_eq!(serde_json::to_value(&changed).unwrap(), before);
    assert_eq!(std::fs::read(store.path()).unwrap(), original_bytes);
}

#[test]
fn group_forward_watch_stop_and_unproven_continuation_actor_abort_without_merge() {
    use crate::dot_history_cursor::GroupHistoryScope;
    let (_dir, store, state, credentials, a, owner, _, _) = group_history_fixture();
    let aid = a.id;
    let (scope, _credential) =
        GroupHistoryScope::capture(&state, &credentials, owner, aid, true).unwrap();
    let generation = credentials.generation(aid).unwrap();
    let anchor = scope.after().map(str::to_owned);
    let prior = std::fs::read(store.path()).unwrap();
    // The established room proof precedes the first history GET. Cancelling
    // while that GET is in flight must not start an opaque continuation.
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let root = url::Url::parse(&format!(
        "http://{}/backend-api",
        listener.local_addr().unwrap()
    ))
    .unwrap();
    let flag = std::sync::Arc::new(AtomicBool::new(false));
    let server_flag = flag.clone();
    let worker = thread::spawn(move || {
        serve_proof(&listener, "cursor");
        let mut socket = accept_bounded(&listener);
        let req = read_request(&mut socket);
        history_req(&req, "cursor", "owned-anchor");
        server_flag.store(true, Ordering::Release);
        write_response(
            &mut socket,
            json!({"items":[{"id":"cancelled-first","role":"assistant","account_user_id":"fixture-dot","text":"not committed"}],"next_cursor":"never-request"}),
        );
        let deadline = Instant::now() + Duration::from_millis(150);
        while Instant::now() < deadline {
            assert!(
                listener.accept().is_err(),
                "cancelled observation continued"
            );
            thread::sleep(Duration::from_millis(5));
        }
    });
    let adapter = Adapter::for_account(&a).unwrap();
    let result = DotHttp {
        adapter: &adapter,
        account: &a,
        secret: Some("fixture-cursor-token"),
        root,
    }
    .history_catch_up(anchor.as_deref(), generation, &flag);
    worker.join().unwrap();
    assert!(matches!(result, Err(Error::Cancelled)));
    assert_eq!(std::fs::read(store.path()).unwrap(), prior);
    // Later pages must use the same proven participants, never normalize a
    // foreign actor with a heuristic role or merge the valid earlier page.
    let result = forward_fixture(
        &a,
        generation,
        anchor.as_deref(),
        vec![
            (
                anchor.clone(),
                json!({"items":[{"id":"valid-first","role":"assistant","account_user_id":"fixture-dot","text":"valid"}],"next_cursor":"next-verified"}),
            ),
            (
                Some("next-verified".into()),
                json!({"items":[{"id":"foreign","role":"assistant","account_user_id":"unproven-outsider","text":"foreign"}]}),
            ),
        ],
    );
    assert!(result.is_err());
    assert_eq!(std::fs::read(store.path()).unwrap(), prior);
    assert!(
        state.rooms[0]
            .messages
            .iter()
            .all(|m| m.remote_id.as_deref() != Some("valid-first"))
    );
}

#[test]
fn direct_watch_stop_during_first_page_prevents_continuation_and_preserves_pending() {
    let a = make_account("cursor");
    let mut credentials = crate::Credentials::default();
    credentials
        .set(a.id, "fixture-cursor-token".into())
        .unwrap();
    let generation = credentials.generation(a.id).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let store = crate::Store::new(dir.path().join("state.json"))
        .lock()
        .unwrap();
    let mut state = Snapshot::default();
    state.add_account(a.clone()).unwrap();
    let pending = Message::new(Role::User, "pending send".into(), None, Delivery::Sending).unwrap();
    state.append(a.id, pending).unwrap();
    store.save(&state).unwrap();
    let before = std::fs::read(store.path()).unwrap();
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let root = url::Url::parse(&format!(
        "http://{}/backend-api",
        listener.local_addr().unwrap()
    ))
    .unwrap();
    let stop = std::sync::Arc::new(AtomicBool::new(false));
    let server_stop = stop.clone();
    let worker = thread::spawn(move || {
        serve_proof(&listener, "cursor");
        let mut socket = accept_bounded(&listener);
        let req = read_request(&mut socket);
        assert_scope(&req, "cursor");
        assert_eq!(
            req.line,
            "GET /backend-api/messaging/rooms/room-cursor/messages?limit=32 HTTP/1.1"
        );
        server_stop.store(true, Ordering::Release);
        write_response(
            &mut socket,
            json!({"items":[cursor_row("observed","uncommitted","2026-01-01T00:00:01Z")],"next_cursor":"no-more-get"}),
        );
        let deadline = Instant::now() + Duration::from_millis(150);
        while Instant::now() < deadline {
            assert!(listener.accept().is_err(), "stopped direct watch continued");
            thread::sleep(Duration::from_millis(5));
        }
    });
    let adapter = Adapter::for_account(&a).unwrap();
    let result = DotHttp {
        adapter: &adapter,
        account: &a,
        secret: Some("fixture-cursor-token"),
        root,
    }
    .history_catch_up(None, generation, &stop);
    worker.join().unwrap();
    assert!(matches!(result, Err(Error::Cancelled)));
    assert_eq!(std::fs::read(store.path()).unwrap(), before);
    assert_eq!(state.messages(a.id).len(), 1);
    assert_eq!(state.messages(a.id)[0].delivery, Delivery::Sending);
}

#[test]
fn direct_after_anchor_guard_refuses_deleted_or_unaccepted_boundary_before_and_after_read() {
    use crate::dot_history_cursor::{check_direct_after_anchor, latest_direct_after_anchor};
    for mode in [
        "accepted-undated",
        "deleted",
        "unknown",
        "duplicate",
        "changed-after-read",
        "deleted-after-read",
        "deleted-in-continuation",
    ] {
        let a = make_account("cursor");
        let mut credentials = crate::Credentials::default();
        credentials
            .set(a.id, "fixture-cursor-token".into())
            .unwrap();
        let generation = credentials.generation(a.id).unwrap();
        let mut state = Snapshot::default();
        state.add_account(a.clone()).unwrap();
        let mut anchor = Message::new(
            Role::User,
            "Exact live anchor".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        let anchor_id = anchor.id;
        anchor.remote_id = Some("anchor".into());
        anchor.created_at_ms = 0;
        state.append(a.id, anchor).unwrap();
        // The latest local row cannot displace a valid observed live anchor.
        let mut invalid = Message::new(
            Role::User,
            "Unknown local row".into(),
            None,
            Delivery::Unknown,
        )
        .unwrap();
        invalid.remote_id = Some("unknown-id".into());
        state.append(a.id, invalid).unwrap();
        assert!(check_direct_after_anchor(&state, a.id, "unknown-id").is_err());
        assert_eq!(
            latest_direct_after_anchor(&state, a.id).as_deref(),
            Some("anchor")
        );
        assert!(check_direct_after_anchor(&state, a.id, "anchor").is_ok());
        if mode == "deleted" {
            let page=parse_page(&a,None,32,&json!({"items":[{"id":"anchor","room_id":"room-cursor","deleted_at":"2026-01-01T00:01:00Z"}]})).unwrap();
            state.merge_dot_page(a.id, page).unwrap();
            assert!(check_direct_after_anchor(&state, a.id, "anchor").is_err());
            assert!(latest_direct_after_anchor(&state, a.id).is_none());
            continue;
        }
        if mode == "unknown" {
            state.conversations.get_mut(&a.id).unwrap().messages[0].delivery = Delivery::Unknown;
            assert!(check_direct_after_anchor(&state, a.id, "anchor").is_err());
            assert!(latest_direct_after_anchor(&state, a.id).is_none());
            continue;
        }
        if mode == "duplicate" {
            let mut row = Message::new(
                Role::Assistant,
                "Duplicate".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap();
            row.remote_id = Some("anchor".into());
            state.append(a.id, row).unwrap();
            assert!(check_direct_after_anchor(&state, a.id, "anchor").is_err());
            assert!(latest_direct_after_anchor(&state, a.id).is_none());
            continue;
        }
        let mut pages = vec![(
            Some("anchor".into()),
            json!({"items":[cursor_row("fresh-after","fresh","2026-01-01T00:00:01Z")],"has_more":false}),
        )];
        if mode == "deleted-in-continuation" {
            pages[0].1["has_more"] = json!(true);
            pages[0].1["next_cursor"] = json!("opaque-next");
            pages.push((Some("opaque-next".into()),json!({"items":[{"id":"anchor","room_id":"room-cursor","deleted_at":"2026-01-01T00:01:00Z"}],"has_more":false})));
        }
        let scan = forward_fixture(&a, generation, Some("anchor"), pages).unwrap();
        if mode == "changed-after-read" {
            state
                .conversations
                .get_mut(&a.id)
                .unwrap()
                .messages
                .iter_mut()
                .find(|m| m.id == anchor_id)
                .unwrap()
                .delivery = Delivery::Unknown;
        }
        if mode == "deleted-after-read" {
            let page=parse_page(&a,None,32,&json!({"items":[{"id":"anchor","room_id":"room-cursor","deleted_at":"2026-01-01T00:01:00Z"}]})).unwrap();
            state.merge_dot_page(a.id, page).unwrap();
        }
        let before = serde_json::to_vec(&state).unwrap();
        let result = scan.merge_direct(&mut state, &credentials);
        if matches!(mode, "accepted-undated" | "deleted-in-continuation") {
            assert_eq!(result.unwrap().added, 1);
            if mode == "deleted-in-continuation" {
                assert!(state.dot_message_deleted_at(a.id, "anchor").is_some());
                assert!(check_direct_after_anchor(&state, a.id, "anchor").is_err());
            }
        } else {
            assert!(result.is_err(), "{mode}");
            assert_eq!(serde_json::to_vec(&state).unwrap(), before, "{mode}");
        }
    }
}

fn workspace_hint_token(workspace: Option<&str>) -> String {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    let payload = workspace.map_or_else(
        || json!({}),
        |id| json!({"https://api.openai.com/auth":{"chatgpt_account_id":id}}),
    );
    format!(
        "{}.{}.synthetic-signature",
        URL_SAFE_NO_PAD.encode("{}"),
        URL_SAFE_NO_PAD.encode(payload.to_string())
    )
}

#[derive(Clone, Copy)]
enum WorkspaceHintRead {
    Roster,
    Profile,
}

/// The private DotHttp fixture exercises the exact generic HTTP sender. An
/// accepted socket must be served so a preflight regression never hangs;
/// completion with no socket is witnessed separately from a failed response.
fn workspace_hint_read(
    account: &Account,
    token: Option<&str>,
    operation: WorkspaceHintRead,
) -> (Result<()>, Option<Request>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let root = url::Url::parse(&format!(
        "http://{}/backend-api",
        listener.local_addr().unwrap()
    ))
    .unwrap();
    let (finished, done) = std::sync::mpsc::channel();
    let worker = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            match listener.accept() {
                Ok((mut socket, _)) => {
                    let request = read_request(&mut socket);
                    let profile = json!({"id":"fixture-profile","display_name":"Fixture","messaging_room_id":"fixture-room","status":"active"});
                    let response = match operation {
                        WorkspaceHintRead::Roster => json!({"items":[profile]}),
                        WorkspaceHintRead::Profile => profile,
                    };
                    write_response(&mut socket, response);
                    return Some(request);
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    // A synchronous request cannot finish its JSON response
                    // before acceptance. Only then may the empty queue count
                    // as evidence that no request reached the listener.
                    if done.try_recv().is_ok() {
                        return None;
                    }
                    assert!(Instant::now() < deadline, "workspace fixture timeout");
                    thread::sleep(Duration::from_millis(2));
                }
                Err(e) => panic!("workspace fixture accept: {e}"),
            }
        }
    });
    let adapter = Adapter::for_account(account).unwrap();
    let http = DotHttp {
        adapter: &adapter,
        account,
        secret: token,
        root,
    };
    let result = match operation {
        WorkspaceHintRead::Roster => http.profile_roster().map(|_| ()),
        WorkspaceHintRead::Profile => http.profile("fixture-profile").map(|_| ()),
    };
    let _ = finished.send(());
    (result, worker.join().unwrap())
}

#[test]
fn workspace_change_after_raw_import_blocks_conflicting_hint_before_http() {
    let token = workspace_hint_token(Some("workspace-a"));
    let mut account =
        Account::new("Fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    let mut keys = crate::Credentials::default();
    // A valid raw token hint never selects a workspace during import.
    crate::dot_credentials::CredentialImport::prepare_access_token(&account, token.as_bytes())
        .unwrap()
        .install(&account, &mut keys, true)
        .unwrap();
    assert!(account.dot_account_id.is_none());
    // The current UI permits explicit workspace selection before profile
    // binding. A session credential can therefore predate the route.
    account.set_dot_account_id("workspace-b").unwrap();
    let secret = keys.get(account.id).unwrap();
    for operation in [WorkspaceHintRead::Roster, WorkspaceHintRead::Profile] {
        let (result, request) = workspace_hint_read(&account, Some(secret.as_str()), operation);
        assert!(
            request.is_none(),
            "conflicting explicit workspace reached the fixture socket"
        );
        assert!(matches!(result, Err(Error::Conflict)));
    }
}

#[test]
fn workspace_hint_http_preflight_preserves_exact_and_unbound_routes() {
    let matching = workspace_hint_token(Some("workspace-a"));
    let missing = workspace_hint_token(None);
    for (workspace, token) in [
        (Some("workspace-a"), matching.as_str()),
        (Some("workspace-b"), missing.as_str()),
        (Some("workspace-b"), "opaque-fixture-access-token"),
        (None, matching.as_str()),
    ] {
        let mut account =
            Account::new("Fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        if let Some(workspace) = workspace {
            account.set_dot_account_id(workspace).unwrap();
        }
        for operation in [WorkspaceHintRead::Roster, WorkspaceHintRead::Profile] {
            let (result, request) = workspace_hint_read(&account, Some(token), operation);
            result.unwrap();
            let request = request.expect("permitted fixture request");
            assert_eq!(
                request.line,
                match operation {
                    WorkspaceHintRead::Roster => "GET /backend-api/tbo?limit=25 HTTP/1.1",
                    WorkspaceHintRead::Profile => "GET /backend-api/tbo/fixture-profile HTTP/1.1",
                }
            );
            assert_eq!(request.headers["authorization"], format!("Bearer {token}"));
            for name in ["chatgpt-account-id", "x-openai-expected-account-id"] {
                assert_eq!(request.headers.get(name).map(String::as_str), workspace);
            }
        }
        let (result, request) = workspace_hint_read(&account, None, WorkspaceHintRead::Roster);
        assert!(request.is_none());
        assert!(matches!(result, Err(Error::MissingCredential)));
    }
}

#[test]
fn exact_group_challenge_from_private_loopback_and_generic_403_control() {
    use crate::{
        Credentials,
        active_route::{RouteUse, WorkerRoutePin},
    };
    for challenge in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut state = Snapshot::default();
        let a = make_account("a");
        let aid = a.id;
        state.add_account(a).unwrap();
        let r = Room::new("group", vec![aid], RoomMode::Autonomous).unwrap();
        let owner = r.id;
        state.rooms.push(r);
        let mut credentials = Credentials::default();
        credentials.set(aid, "fixture-a-token".into()).unwrap();
        let pin =
            WorkerRoutePin::capture(&state, &credentials, aid, RouteUse::Group(owner)).unwrap();
        let lease = pin.cancellation();
        let dispatch = claim(&store, &mut state, owner, aid, "exact user prompt");
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let root = url::Url::parse(&format!(
            "http://{}/backend-api",
            listener.local_addr().unwrap()
        ))
        .unwrap();
        let server = thread::spawn(move || {
            let mut socket = accept_bounded(&listener);
            let req = read_request(&mut socket);
            assert_scope(&req, "a");
            assert_eq!(req.line, "GET /backend-api/tbo/profile-a HTTP/1.1");
            assert!(req.body.is_empty());
            let marker = if challenge {
                "cf-mitigated: challenge\r\n"
            } else {
                ""
            };
            write!(
                socket,
                "HTTP/1.1 403 Forbidden\r\n{marker}Content-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
            drop(socket);
            thread::sleep(Duration::from_millis(50));
            assert!(
                listener.accept().is_err(),
                "unexpected retry or follow-up POST"
            );
        });
        let completion = send(&root, dispatch, "fixture-a-token");
        server.join().unwrap();
        assert_eq!(completion.is_dot_challenge(), challenge);
        assert_eq!(
            completion.current_dot_challenge_account(
                &state,
                &credentials,
                &pin,
                Some(&lease),
                Some(&lease)
            ),
            challenge.then_some(aid)
        );
        if challenge {
            assert_eq!(
                store
                    .finish_dot_room_challenge(
                        &mut state,
                        &credentials,
                        &pin,
                        Some(&lease),
                        Some(&lease),
                        &completion
                    )
                    .unwrap(),
                0
            );
        } else {
            let raw = std::fs::read(store.path()).unwrap();
            assert!(
                store
                    .finish_dot_room_challenge(
                        &mut state,
                        &credentials,
                        &pin,
                        Some(&lease),
                        Some(&lease),
                        &completion
                    )
                    .is_err()
            );
            assert_eq!(std::fs::read(store.path()).unwrap(), raw);
            assert!(matches!(
                store.finish_dot_room_dispatch(&mut state, completion),
                Err(Error::Http(403))
            ));
        }
        assert_eq!(
            state.messages(aid).last().unwrap().delivery,
            Delivery::Unknown
        );
        assert_eq!(
            room(&state, owner).paused,
            Some(crate::room::PauseReason::DeliveryUnknown)
        );
    }
}
