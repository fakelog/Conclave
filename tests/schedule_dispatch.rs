use conclave::{
    Account, Delivery, Provider, Snapshot, Store,
    schedule::{Outcome, Schedule},
};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    process::Command,
    thread,
    time::{Duration, Instant},
};
#[test]
fn cli_tick_claims_exactly_once_and_persists_reply_with_same_run_id() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
    let account = Account::new("fixture", Provider::OpenAiCompatible, &endpoint, "test").unwrap();
    let aid = account.id;
    let mut state = Snapshot::default();
    state.add_account(account.clone()).unwrap();
    let mut job = Schedule::new(
        account,
        "due",
        "scheduled fixture prompt",
        conclave::now_ms(),
        1,
        None,
    )
    .unwrap();
    job.next_at_ms = Some(conclave::now_ms());
    state.add_schedule(job).unwrap();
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
    let tick = || {
        Command::new(env!("CARGO_BIN_EXE_conclavectl"))
            .env("CONCLAVE_DATA_PATH", &path)
            .env("CONCLAVE_API_KEY", "fixture-key")
            .args(["schedule-tick", &aid.to_string()])
            .output()
            .unwrap()
    };
    let first = tick();
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    assert!(String::from_utf8_lossy(&first.stdout).contains("Accepted"));
    let listener = worker.join().unwrap();
    let second = tick();
    assert!(second.status.success());
    assert!(second.stdout.is_empty());
    assert!(listener.accept().is_err());
    let persisted = Store::new(path).lock().unwrap().load().unwrap();
    assert_eq!(persisted.schedules[0].history.len(), 1);
    let run = &persisted.schedules[0].history[0];
    assert_eq!(run.outcome, Outcome::Accepted);
    assert_eq!(persisted.messages(aid)[0].id, run.id);
    assert_eq!(persisted.messages(aid)[0].delivery, Delivery::Accepted);
    assert_eq!(persisted.messages(aid)[1].text, "scheduled reply");
}
