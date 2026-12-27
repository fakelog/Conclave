//! Local-only integration witness for the real CLI's direct-owner guard.
//! The synthetic Dot account is pinned to a local rejecting proxy, not
//! an actual account or external endpoint. A regression reaching any HTTP
//! transport attempts a loopback connection, which the witness rejects.
use conclave::{
    Account, Delivery, Message, Provider, Role, RoomMode, Snapshot, Store, schedule::Schedule,
};
use std::{
    io::ErrorKind,
    net::TcpListener,
    process::{Command, Output},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

fn assert_conflict(command: &str, out: Output) {
    assert!(!out.status.success(), "{command}: unexpectedly succeeded");
    assert_eq!(
        String::from_utf8_lossy(&out.stderr).trim(),
        "operation would violate workspace state",
        "{command}: must reject at ownership fence, not a network/filesystem/credential failure",
    );
    assert!(out.stdout.is_empty(), "{command}: unexpected output");
}

#[test]
fn grouped_dot_cli_direct_routes_are_blocked_before_transport_or_local_mutation() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("workspace.json");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let attempts = Arc::new(AtomicUsize::new(0));
    let stopped = Arc::new(AtomicBool::new(false));
    let worker_attempts = attempts.clone();
    let worker_stopped = stopped.clone();
    let proxy = format!("http://{}", listener.local_addr().unwrap());
    let worker = thread::spawn(move || {
        while !worker_stopped.load(Ordering::Acquire) {
            match listener.accept() {
                Ok((socket, _)) => {
                    worker_attempts.fetch_add(1, Ordering::AcqRel);
                    drop(socket); // Never forward to a real endpoint.
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5))
                }
                Err(e) => panic!("local rejecting proxy failed: {e}"),
            }
        }
        while let Ok((socket, _)) = listener.accept() {
            worker_attempts.fetch_add(1, Ordering::AcqRel);
            drop(socket);
        }
    });

    let now = conclave::now_ms();
    let mut snapshot = Snapshot::default();
    let mut a = Account::new(
        "synthetic owned Dot",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    a.remote_profile = Some("fixture-profile".into());
    a.remote_room = Some("fixture-room".into());
    a.set_proxy(&proxy).unwrap();
    let id = a.id;
    let aid = id.to_string();
    snapshot.add_account(a.clone()).unwrap();
    let mut old = Message::new(
        Role::Assistant,
        "old private local history".into(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    old.remote_id = Some("fixture-old-message".into());
    old.dot_attachments.push(conclave::dot::RemoteAttachment {
        file_id: Some("file-old".into()),
        attachment_id: None,
        name: Some("old.txt".into()),
        mime_type: Some("text/plain".into()),
    });
    let old_id = snapshot.append(id, old).unwrap();
    let mut due = Schedule::new(a.clone(), "legacy due", "never send", now, 1, Some(10)).unwrap();
    due.next_at_ms = Some(now);
    let sid = snapshot.add_schedule(due).unwrap().to_string();
    let mut paused = Schedule::new(a, "once", "never send once", now, 1, None).unwrap();
    paused.pause();
    let once = snapshot.add_schedule(paused).unwrap().to_string();
    let owner = snapshot
        .create_owned_room("exclusive fixture", vec![id], RoomMode::Manual)
        .unwrap();
    {
        let store = Store::new(db.clone()).lock().unwrap();
        store.save(&snapshot).unwrap(); // deliberate legacy enabled schedule
    }
    let original = std::fs::read(&db).unwrap();
    let missing = dir.path().join("must-not-open.txt");
    let root = dir.path().to_str().unwrap();
    let missing = missing.to_str().unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_conclavectl"))
            .env("CONCLAVE_DATA_PATH", &db)
            // Synthetic non-secret, explicit local rejecting proxy prevents
            // any real account access even if an HTTP guard regresses.
            .env("CONCLAVE_API_KEY", "fixture-proxy-only-not-real")
            .args(args)
            .output()
            .unwrap()
    };
    let tests: Vec<Vec<&str>> = vec![
        vec!["send", &aid, "never send"],
        vec!["dot-history", &aid],
        vec!["dot-history", &aid, "fixture-old-message"],
        vec!["dot-live", &aid],
        vec!["dot-celsius", &aid],
        vec![
            "dot-download",
            &aid,
            "fixture-old-message",
            "file-old",
            missing,
        ],
        vec!["dot-select", &aid, "foreign-profile"],
        vec![
            "dot-files-preview",
            &aid,
            root,
            "never inspect",
            missing,
            "inert.txt",
            "text/plain",
        ],
        vec![
            "dot-send-files",
            &aid,
            root,
            "bad-sha",
            "never upload",
            missing,
            "inert.txt",
            "text/plain",
        ],
        vec![
            "send-files",
            &aid,
            root,
            "bad-sha",
            "never upload",
            missing,
            "inert.txt",
            "text/plain",
        ],
        vec!["send-image", &aid, root, missing, "bad-sha", "never upload"],
        vec!["schedule-add", &aid, "new", "1", "10", "never schedule"],
        vec![
            "schedule-calendar",
            &aid,
            "daily",
            "daily@09:30Z",
            "never schedule",
        ],
        vec!["schedule-run-now", &sid],
        vec!["schedule-resume", &sid],
        vec!["schedule-rearm-once", &once, "1"],
    ];
    // Record all outcomes before asserting, so even a failed assertion
    // cannot leave the local proxy thread active.
    let results: Vec<_> = tests
        .iter()
        .map(|args| (args[0], run(args), std::fs::read(&db).unwrap()))
        .collect();
    let tick = run(&["schedule-tick", &aid]);
    stopped.store(true, Ordering::Release);
    worker.join().unwrap();
    assert_eq!(
        attempts.load(Ordering::Acquire),
        0,
        "direct command attempted network"
    );
    for (command, out, state) in results {
        assert_conflict(command, out);
        assert_eq!(
            state, original,
            "{command}: rejected operation modified snapshot"
        );
    }
    assert!(
        tick.status.success(),
        "{}",
        String::from_utf8_lossy(&tick.stderr)
    );
    assert!(!String::from_utf8_lossy(&tick.stdout).contains("Accepted"));
    assert!(!std::path::Path::new(missing).exists());
    let state = Store::new(db).lock().unwrap().load().unwrap();
    assert!(state.require_group_owner(owner, id).is_ok());
    assert_eq!(state.messages(id).len(), 1);
    assert_eq!(state.messages(id)[0].id, old_id);
    assert_eq!(state.schedules.len(), 2);
    assert!(
        state
            .schedules
            .iter()
            .all(|job| job.next_at_ms.is_none() && job.history.is_empty())
    );
}
