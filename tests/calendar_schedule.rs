use conclave::{
    Account, Delivery, Provider, Snapshot, Store,
    schedule::{CalendarRule, Outcome, Schedule},
};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    process::Command,
    thread,
    time::{Duration, Instant},
};
#[test]
fn calendar_manual_send_preserves_distant_utc_slot_and_reopen_never_replays() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
    let account = Account::new("fixture", Provider::OpenAiCompatible, &endpoint, "test").unwrap();
    let aid = account.id;
    let mut state = Snapshot::default();
    state.add_account(account.clone()).unwrap();
    // Pick an exact UTC minute 2h in the future, safely outside the
    // near-slot manual-run grace even if fixture startup is delayed.
    let now = conclave::now_ms();
    let next_minute = (now / 60_000 + 120) % (24 * 60);
    let rule = CalendarRule::parse_utc(&format!(
        "daily@{:02}:{:02}Z",
        next_minute / 60,
        next_minute % 60
    ))
    .unwrap();
    let job =
        Schedule::new_calendar(account, "calendar", "scheduled fixture prompt", now, rule).unwrap();
    let next = job.next_at_ms;
    let sid = state.add_schedule(job).unwrap();
    {
        let store = Store::new(path.clone()).lock().unwrap();
        store.save(&state).unwrap();
    }
    let worker = thread::spawn(move || {
        let start = Instant::now();
        let mut socket = loop {
            match listener.accept() {
                Ok((s, _)) => break s,
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        && start.elapsed() < Duration::from_secs(8) =>
                {
                    thread::sleep(Duration::from_millis(10))
                }
                Err(e) => panic!("expected schedule request: {e}"),
            }
        };
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut r = BufReader::new(&mut socket);
        let mut line = String::new();
        r.read_line(&mut line).unwrap();
        assert!(line.starts_with("POST /v1/chat/completions "));
        let mut len = 0;
        let mut auth = false;
        loop {
            line.clear();
            r.read_line(&mut line).unwrap();
            if line == "\r\n" {
                break;
            }
            assert!(!line.is_empty());
            if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                len = n.trim().parse().unwrap();
            }
            auth |= line
                .to_ascii_lowercase()
                .contains("authorization: bearer fixture-key");
        }
        assert!(auth);
        let mut bytes = vec![0; len];
        r.read_exact(&mut bytes).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["messages"][0]["content"], "scheduled fixture prompt");
        assert_eq!(json["messages"].as_array().unwrap().len(), 1);
        let body = r#"{"choices":[{"message":{"content":"scheduled reply"}}]}"#;
        write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
        listener
    });
    let run_now = || {
        Command::new(env!("CARGO_BIN_EXE_conclavectl"))
            .env("CONCLAVE_DATA_PATH", &path)
            .env("CONCLAVE_API_KEY", "fixture-key")
            .args(["schedule-run-now", &sid.to_string()])
            .output()
            .unwrap()
    };
    let first = run_now();
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    assert!(String::from_utf8_lossy(&first.stdout).contains("Accepted"));
    let listener = worker.join().unwrap();
    let second = Command::new(env!("CARGO_BIN_EXE_conclavectl"))
        .env("CONCLAVE_DATA_PATH", &path)
        .env("CONCLAVE_API_KEY", "fixture-key")
        .args(["schedule-tick", &aid.to_string()])
        .output()
        .unwrap();
    assert!(second.status.success());
    assert!(second.stdout.is_empty());
    assert!(listener.accept().is_err());
    let persisted = Store::new(path).lock().unwrap().load().unwrap();
    assert_eq!(persisted.schedules[0].history.len(), 1);
    assert_eq!(persisted.schedules[0].next_at_ms, next);
    assert_eq!(persisted.schedules[0].calendar, Some(rule));
    let run = &persisted.schedules[0].history[0];
    assert!(run.manual);
    assert_eq!(run.outcome, Outcome::Accepted);
    assert_eq!(persisted.messages(aid)[0].id, run.id);
    assert_eq!(persisted.messages(aid)[0].delivery, Delivery::Accepted);
    assert_eq!(persisted.messages(aid)[1].text, "scheduled reply");
}

#[test]
fn dot_calendar_refuses_changed_profile_room_or_workspace_before_dispatch() {
    for kind in 0..3 {
        let mut account =
            Account::new("dot", Provider::Dot, "https://chatgpt.com/backend-api", "").unwrap();
        account.set_dot_account_id("workspace-one").unwrap();
        account.remote_profile = Some("dot-one".into());
        account.remote_room = Some("room-one".into());
        let aid = account.id;
        let mut state = Snapshot::default();
        state.add_account(account.clone()).unwrap();
        let rule = CalendarRule::parse_utc("daily@00:01Z").unwrap();
        let sid = state
            .add_schedule(Schedule::new_calendar(account, "dot", "fixture only", 0, rule).unwrap())
            .unwrap();
        assert_eq!(state.schedules[0].next_at_ms, Some(60_000));
        let current = state.account_mut(aid).unwrap();
        match kind {
            0 => current.remote_profile = Some("dot-two".into()),
            1 => current.remote_room = Some("room-two".into()),
            _ => current.dot_account_id = Some("workspace-two".into()),
        }
        assert!(
            state
                .claim_schedule(sid, 60_000, false, true)
                .unwrap()
                .is_none()
        );
        assert_eq!(
            state.schedules[0].history[0].outcome,
            Outcome::TargetChanged
        );
        assert_eq!(state.schedules[0].next_at_ms, None);
        assert!(state.messages(aid).is_empty());
    }
}
