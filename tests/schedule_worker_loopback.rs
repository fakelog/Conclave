//! Actual private loopback schedule worker; no real account/provider.
use conclave::{
    Account, Credentials, Delivery, Provider, Snapshot, Store,
    schedule::{CalendarRule, Outcome, Schedule},
};
use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    thread,
    time::{Duration, Instant},
};

#[test]
fn schedule_worker_sends_once_and_persists_exact_calendar_claim() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let a = Account::new(
        "fixture",
        Provider::OpenAiCompatible,
        &format!("http://{}/v1", listener.local_addr().unwrap()),
        "fixture-model",
    )
    .unwrap();
    let aid = a.id;
    let mut s = Snapshot::default();
    s.add_account(a.clone()).unwrap();
    let rule = CalendarRule::parse_utc("daily@00:10Z").unwrap();
    let sid = s
        .add_schedule(Schedule::new_calendar(a, "job", "exact fixture prompt", 0, rule).unwrap())
        .unwrap();
    store.save(&s).unwrap();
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
                Err(e) => panic!("expected fixture request: {e}"),
            }
        };
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut r = BufReader::new(&mut socket);
        let mut line = String::new();
        r.read_line(&mut line).unwrap();
        assert_eq!(line.trim(), "POST /v1/chat/completions HTTP/1.1");
        let mut len = 0;
        let mut auth = false;
        loop {
            line.clear();
            r.read_line(&mut line).unwrap();
            if line == "\r\n" {
                break;
            }
            assert!(!line.is_empty());
            auth |= line.eq_ignore_ascii_case("authorization: Bearer fixture-worker-key\r\n");
            if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                len = n.trim().parse().unwrap();
            }
        }
        assert!(auth);
        let mut bytes = vec![0; len];
        r.read_exact(&mut bytes).unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["messages"].as_array().unwrap().len(), 1);
        assert_eq!(body["messages"][0]["content"], "exact fixture prompt");
        let body = r#"{"choices":[{"message":{"content":"one fixture reply"}}]}"#;
        write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
        listener
    });
    let mut credentials = Credentials::default();
    credentials.set(aid, "fixture-worker-key".into()).unwrap();
    let dispatch = store
        .claim_due(&mut s, sid, 600_000, false, true)
        .unwrap()
        .unwrap();
    let run = dispatch.run;
    let next = s.schedules[0].next_at_ms;
    let mut leases = BTreeMap::new();
    let scheduled = store
        .admit_schedule_worker(&mut s, &credentials, &mut leases, dispatch, 600_000)
        .unwrap()
        .unwrap();
    assert!(leases.contains_key(&aid));
    let completion = scheduled.send();
    assert_eq!(
        store
            .complete_schedule_worker(&mut s, &credentials, &mut leases, completion, 600_001)
            .unwrap(),
        Outcome::Accepted
    );
    assert!(leases.is_empty());
    let listener = worker.join().unwrap();
    assert!(listener.accept().is_err());
    let loaded = store.load().unwrap();
    assert_eq!(loaded.schedules[0].next_at_ms, next);
    assert_eq!(loaded.schedules[0].history[0].id, run);
    assert_eq!(loaded.schedules[0].history[0].outcome, Outcome::Accepted);
    assert_eq!(loaded.messages(aid)[0].delivery, Delivery::Accepted);
    assert_eq!(loaded.messages(aid)[1].text, "one fixture reply");
}
