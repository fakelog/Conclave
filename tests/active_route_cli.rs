//! Real CLI process fixture: a legacy ambiguous Dot owner is rejected before
//! provider transport, credential parsing, local file opens or mutation.
//! No actual provider, real account or real secret is used.
use conclave::{
    Account, Delivery, Message, Provider, Role, Room, RoomMode, Snapshot, Store, schedule::Schedule,
};
use std::{
    io::{ErrorKind, Write},
    net::TcpListener,
    process::{Command, Output, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
fn exact_conflict(command: &str, out: Output) {
    assert!(!out.status.success(), "{command}: unexpectedly succeeded");
    assert_eq!(
        String::from_utf8_lossy(&out.stderr).trim(),
        "operation would violate workspace state",
        "{command}: wrong boundary"
    );
    assert!(out.stdout.is_empty(), "{command}: unexpected data");
}
#[test]
fn every_operational_cli_branch_refuses_ambiguous_route_before_transport_and_preserves_history() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("workspace.json");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let proxy = format!("http://{}", listener.local_addr().unwrap());
    let attempts = Arc::new(AtomicUsize::new(0));
    let stopped = Arc::new(AtomicBool::new(false));
    let count = attempts.clone();
    let stop = stopped.clone();
    let worker = thread::spawn(move || {
        while !stop.load(Ordering::Acquire) {
            match listener.accept() {
                Ok((socket, _)) => {
                    count.fetch_add(1, Ordering::AcqRel);
                    drop(socket);
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(3))
                }
                Err(e) => panic!("rejecting local proxy: {e}"),
            }
        }
        while let Ok((socket, _)) = listener.accept() {
            count.fetch_add(1, Ordering::AcqRel);
            drop(socket);
        }
    });
    let mut state = Snapshot::default();
    let mut account = Account::new(
        "synthetic historical Dot",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    account.remote_profile = Some("fixture-profile".into());
    account.remote_room = Some("fixture-room".into());
    account.set_proxy(&proxy).unwrap();
    let id = account.id;
    let aid = id.to_string();
    state.add_account(account.clone()).unwrap();
    state
        .append(
            id,
            Message::new(
                Role::Assistant,
                "retained local history".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
    let schedule = Schedule::new(
        account,
        "fixture schedule",
        "never execute",
        conclave::now_ms(),
        1,
        Some(10),
    )
    .unwrap();
    let sid = state.add_schedule(schedule).unwrap().to_string();
    let _ = state
        .create_owned_room("first", vec![id], RoomMode::Manual)
        .unwrap();
    // Valid legacy metadata, ambiguous active owner; no silent migration.
    state
        .rooms
        .push(Room::new("legacy duplicate", vec![id], RoomMode::Manual).unwrap());
    state.validate().unwrap();
    let store = Store::new(db.clone()).lock().unwrap();
    store.save(&state).unwrap();
    drop(store);
    let before = std::fs::read(&db).unwrap();
    let missing = dir.path().join("must-not-open");
    let root = dir.path().to_str().unwrap();
    let path = missing.to_str().unwrap();
    let cmd = |args: &[&str]| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_conclavectl"));
        command
            .env_clear()
            .env("CONCLAVE_DATA_PATH", &db)
            // Intentionally invalid synthetic credential, never consumed.
            .env("CONCLAVE_API_KEY", "fixture-only\ninvalid")
            .args(args);
        command
    };
    let commands: Vec<Vec<&str>> = vec![
        vec!["dot-workspace", &aid, "workspace"],
        vec!["dot-download", &aid, "fixture-old", "file_id", path],
        vec!["dots", &aid],
        vec!["dot-profile-create", &aid, "name"],
        vec!["dot-rate-limits", &aid],
        vec!["dot-model-roster", &aid],
        vec!["dot-delete", &aid, "profile", "fixture-profile"],
        vec!["dot-select", &aid, "fixture-profile"],
        vec!["dot-library-download", &aid, "node", "file", path],
        vec!["dot-memory-snapshot", &aid, path, "confirm-private-export"],
        vec!["dot-memory-export", &aid],
        vec!["dot-runtime-status", &aid],
        vec![
            "dot-runtime-change",
            &aid,
            "fixture-profile",
            "running",
            "pause",
        ],
        vec!["dot-library", &aid],
        vec!["dot-page-create", &aid, "document", "fixture"],
        vec!["dot-threads", &aid],
        vec!["dot-goal", &aid],
        vec!["dot-goal-set", &aid, "fixture-thread", "sha", "goal"],
        vec!["dot-goal-clear", &aid, "fixture-thread", "sha"],
        vec!["dot-celsius", &aid],
        vec!["dot-live", &aid],
        vec!["dot-history", &aid],
        vec!["chat-new", &aid, "fixture"],
        vec!["chat-select", &aid, "default"],
        vec!["schedule-add", &aid, "new", "1", "10", "never"],
        vec!["schedule-calendar", &aid, "new", "daily@00:00Z", "never"],
        vec!["schedule-run-now", &sid],
        vec!["schedule-tick", &aid],
        vec!["schedule-resume", &sid],
        vec!["schedule-edit", &sid, "new", "never"],
        vec!["schedule-rearm-once", &sid, "1"],
        vec!["gemweb-list", &aid],
        vec!["gemweb-history", &aid],
        vec!["gemweb-select", &aid, "c"],
        vec!["agy-list", &aid],
        vec!["agy-history", &aid],
        vec!["agy-select", &aid, "c"],
        vec!["orca-bots", &aid],
        vec!["orca-chats", &aid, "bot"],
        vec!["orca-history", &aid],
        vec!["orca-select", &aid, "bot", "session"],
        vec!["cue-agents", &aid],
        vec!["cue-history", &aid],
        vec!["cue-stop", &aid],
        vec!["cue-select", &aid, "agent"],
        vec!["ds-targets", &aid],
        vec!["ds-history", &aid],
        vec!["ds-select", &aid, "bot:fixture"],
        vec!["settings", &aid, "model", "default", "system"],
        vec!["models", &aid],
        vec!["proxy", &aid, "direct"],
        vec![
            "dot-files-preview",
            &aid,
            root,
            "never",
            path,
            "inert.txt",
            "text/plain",
        ],
        vec![
            "dot-send-files",
            &aid,
            root,
            "bad-sha",
            "never",
            path,
            "inert.txt",
            "text/plain",
        ],
        vec![
            "send-files",
            &aid,
            root,
            "bad-sha",
            "never",
            path,
            "inert.txt",
            "text/plain",
        ],
        vec!["send-image", &aid, root, path, "bad-sha", "never"],
        vec!["send", &aid, "never"],
        vec!["dot-native-thread-read", &aid, "native"],
        vec!["dot-native-thread-start", &aid, "model"],
        vec!["dot-native-thread-resume", &aid, "native", "model"],
        vec![
            "dot-native-turn",
            &aid,
            "native",
            "existing",
            "model",
            "medium",
            "never",
        ],
    ];
    let mut outcomes = Vec::new();
    for args in &commands {
        outcomes.push((
            args[0],
            cmd(args).output().unwrap(),
            std::fs::read(&db).unwrap(),
        ));
    }
    // Keep stdin open and unwritten. Completion must not wait for credential
    // bytes; a regression into the import parser would block.
    let mut child = cmd(&["dot-auth-status", &aid, "inspect-import-stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let finished = loop {
        if child.try_wait().unwrap().is_some() {
            break true;
        }
        if Instant::now() >= deadline {
            child.kill().unwrap();
            break false;
        }
        thread::sleep(Duration::from_millis(5));
    };
    let auth = child.wait_with_output().unwrap();
    stopped.store(true, Ordering::Release);
    worker.join().unwrap();
    assert_eq!(
        attempts.load(Ordering::Acquire),
        0,
        "provider route reached rejecting proxy"
    );
    for (command, out, bytes) in outcomes {
        exact_conflict(command, out);
        assert_eq!(bytes, before, "{command}: changed state")
    }
    assert!(finished, "credential stdin was read before the route gate");
    exact_conflict("dot-auth-status", auth);
    assert_eq!(std::fs::read(&db).unwrap(), before);
    assert!(!missing.exists());
    // Current local queries remain distinct from active operations.
    for args in [
        vec!["status"],
        vec!["search", "retained"],
        vec!["schedule-history", &sid],
    ] {
        let out = cmd(&args).output().unwrap();
        assert!(out.status.success(), "{}: {:?}", args[0], out);
    }
    assert_eq!(std::fs::read(&db).unwrap(), before);
    let recovered = Store::new(db).lock().unwrap().load().unwrap();
    assert_eq!(
        recovered.account(id).unwrap().name,
        "synthetic historical Dot"
    );
    assert_eq!(recovered.messages(id)[0].text, "retained local history");
}
#[test]
fn valid_group_owner_preserves_non_network_account_management() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("workspace.json");
    let mut state = Snapshot::default();
    let mut account = Account::new(
        "managed grouped fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    account.set_dot_account_id("fixture-workspace").unwrap();
    let id = account.id;
    let aid = id.to_string();
    state.add_account(account).unwrap();
    state
        .create_owned_room("valid group", vec![id], RoomMode::Manual)
        .unwrap();
    let store = Store::new(db.clone()).lock().unwrap();
    store.save(&state).unwrap();
    drop(store);
    let before = std::fs::read(&db).unwrap();
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    let token=format!("{}.{}.fake",URL_SAFE_NO_PAD.encode(b"{}"),URL_SAFE_NO_PAD.encode(br#"{"exp":5,"https://api.openai.com/auth":{"chatgpt_account_id":"fixture-workspace"}}"#));
    let input =
        serde_json::json!({"accessToken":token,"chatgptAccountId":"fixture-workspace"}).to_string();
    let mut child = Command::new(env!("CARGO_BIN_EXE_conclavectl"))
        .env_clear()
        .env("CONCLAVE_DATA_PATH", &db)
        .args(["dot-auth-status", &aid, "inspect-import-stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["remote_authentication"], "not_checked");
    assert!(!String::from_utf8_lossy(&out.stdout).contains(&token));
    assert_eq!(std::fs::read(&db).unwrap(), before);
}
#[test]
fn cli_has_no_raw_adapter_or_environment_credential_lookup_bypass() {
    // Structural regression tripwire in addition to actual subprocess
    // tests. CLI must use active route adapter/credential seams.
    for src in [
        include_str!("../src/bin/conclavectl.rs"),
        include_str!("../src/dot_native_cli.rs"),
    ] {
        assert!(!src.contains("Adapter::for_account("));
        assert!(!src.contains("Adapter::new("));
        assert!(!src.contains("api_key_from_env("));
    }
    let cli = include_str!("../src/bin/conclavectl.rs");
    assert!(cli.contains("preflight_cli_route(&data, &native_args)?;"));
    assert!(cli.contains("collect_active("));
    assert!(cli.contains("active_account_for(&a, RouteUse::Direct)"));
}
