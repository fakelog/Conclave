use conclave::{
    Account, Delivery, Message, Provider, Role, Snapshot, Store,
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
fn cli_switches_persisted_chats_and_sends_only_selected_history() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut state = Snapshot::default();
    let a = Account::new(
        "fixture",
        Provider::OpenAiCompatible,
        &format!("http://{}/v1", listener.local_addr().unwrap()),
        "fixture",
    )
    .unwrap();
    let aid = a.id;
    state.add_account(a.clone()).unwrap();
    state
        .append(
            aid,
            Message::new(
                Role::User,
                "default history marker".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
    let now = conclave::now_ms();
    let mut job = Schedule::new(a, "default target", "must not leak", now, 1, None).unwrap();
    job.next_at_ms = Some(now);
    state.add_schedule(job).unwrap();
    Store::new(path.clone())
        .lock()
        .unwrap()
        .save(&state)
        .unwrap();
    let worker = thread::spawn(move || {
        for expected in [
            vec!["named prompt"],
            vec!["default history marker", "default prompt"],
        ] {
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
                    Err(e) => panic!("expected request: {e}"),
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
            loop {
                line.clear();
                r.read_line(&mut line).unwrap();
                if line == "\r\n" {
                    break;
                }
                assert!(!line.is_empty());
                if let Some(raw) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    len = raw.trim().parse().unwrap();
                }
            }
            let mut bytes = vec![0; len];
            r.read_exact(&mut bytes).unwrap();
            let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            let actual: Vec<_> = body["messages"]
                .as_array()
                .unwrap()
                .iter()
                .map(|m| m["content"].as_str().unwrap())
                .collect();
            assert_eq!(actual, expected);
            let reply = r#"{"choices":[{"message":{"content":"fixture answer"}}]}"#;
            write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",reply.len(),reply).unwrap();
        }
        listener
    });
    let id = aid.to_string();
    let cli = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_conclavectl"))
            .env("CONCLAVE_DATA_PATH", &path)
            .env("CONCLAVE_API_KEY", "fixture-key")
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    let named = cli(&["chat-new", &id, "Research"]);
    let roster: serde_json::Value = serde_json::from_str(&cli(&["chats", &id])).unwrap();
    assert_eq!(roster["active"], named);
    // A due schedule pinned to default must not send into Research.
    cli(&["schedule-tick", &id]);
    cli(&["send", &id, "named prompt"]);
    cli(&["chat-select", &id, "default"]);
    cli(&["send", &id, "default prompt"]);
    let listener = worker.join().unwrap();
    assert!(listener.accept().is_err());
    cli(&["chat-select", &id, &named]);
    let restored = Store::new(path).lock().unwrap().load().unwrap();
    assert_eq!(restored.local_title(aid).unwrap(), "Research");
    assert_eq!(restored.messages(aid).len(), 2);
    assert_eq!(restored.messages(aid)[0].text, "named prompt");
    assert_eq!(
        restored.schedules[0].history[0].outcome,
        Outcome::TargetChanged
    );
    assert_eq!(
        restored.saved_sessions[&conclave::sessions::key(aid, None)]
            .messages
            .len(),
        3
    );
}
