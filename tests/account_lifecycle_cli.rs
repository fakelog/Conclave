//! Private lifecycle integration: real CLI subprocesses, entirely synthetic
//! local records. A rejecting loopback proxy witnesses zero provider I/O.
use conclave::{
    Account, Credentials, Delivery, Error, Id, Message, Provider, Role, Snapshot, Store,
    account_lifecycle::{LifecycleReview, LifecycleState},
    active_route::{RouteUse, preflight_cli_route},
    dot_native_journal::NativeMode,
    room_dispatch_fence::dot_alias,
    schedule::{Outcome, Schedule, ScheduleDeleteReview},
};
use serde_json::Value;
use std::{
    collections::BTreeSet,
    io::ErrorKind,
    net::TcpListener,
    path::Path,
    process::{Command, Output, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

fn command(db: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_conclavectl"));
    command
        .env_clear()
        .env("CONCLAVE_DATA_PATH", db)
        // An invalid synthetic credential. The exact conflict boundary
        // must run before any credential read, file open or Adapter.
        .env("CONCLAVE_API_KEY", "fixture-only\ninvalid")
        .args(args);
    command
}
fn assert_conflict(label: &str, out: Output) {
    assert!(!out.status.success(), "{label}: unexpected success");
    assert_eq!(
        String::from_utf8_lossy(&out.stderr).trim(),
        "operation would violate workspace state",
        "{label}: wrong boundary"
    );
    assert!(out.stdout.is_empty(), "{label}: unexpected output");
}
fn successful(db: &Path, args: &[&str]) -> Output {
    let out = command(db, args).output().unwrap();
    assert!(out.status.success(), "{}: {:?}", args[0], out);
    out
}
fn dot(name: &str) -> Account {
    let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    a.remote_profile = Some(format!("profile-{name}"));
    a.remote_room = Some(format!("room-{name}"));
    a
}
fn set_lifecycle(store: &Store, state: &mut Snapshot, id: Id, target: LifecycleState) {
    let credentials = Credentials::default();
    let busy = BTreeSet::new();
    let review = LifecycleReview::prepare(state, &credentials, id, target, &busy).unwrap();
    let review_id = review.id();
    store
        .confirm_account_lifecycle(state, &credentials, review, review_id, &busy)
        .unwrap();
}

#[test]
fn archived_cli_operational_branches_refuse_before_io_and_restore_never_rearms() {
    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join("workspace.json");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let proxy = format!("http://{}", listener.local_addr().unwrap());
    let attempts = Arc::new(AtomicUsize::new(0));
    let stopped = Arc::new(AtomicBool::new(false));
    let count = attempts.clone();
    let stop = stopped.clone();
    let observer = thread::spawn(move || {
        while !stop.load(Ordering::Acquire) {
            match listener.accept() {
                Ok((socket, _)) => {
                    count.fetch_add(1, Ordering::AcqRel);
                    drop(socket);
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(3))
                }
                Err(e) => panic!("Rejecting local proxy: {e}"),
            }
        }
        while let Ok((socket, _)) = listener.accept() {
            count.fetch_add(1, Ordering::AcqRel);
            drop(socket);
        }
    });
    let mut state = Snapshot::default();
    let mut archived = dot("Retired");
    archived.set_proxy(&proxy).unwrap();
    let aid = archived.id.to_string();
    state.add_account(archived.clone()).unwrap();
    state
        .append(
            archived.id,
            Message::new(
                Role::Assistant,
                "Retained private transcript".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
    let unknown_id = state
        .append(
            archived.id,
            Message::new(
                Role::User,
                "Unknown prior send".into(),
                None,
                Delivery::Unknown,
            )
            .unwrap(),
        )
        .unwrap();
    let schedule = state
        .add_schedule(
            Schedule::new(
                archived.clone(),
                "Retained recurring",
                "Never execute",
                0,
                1,
                Some(10),
            )
            .unwrap(),
        )
        .unwrap();
    let claim = state
        .claim_schedule(schedule, 60_000, false, true)
        .unwrap()
        .unwrap();
    assert_eq!(
        state
            .finish_schedule(schedule, claim.run, Err(Error::Protocol), 60_001)
            .unwrap(),
        Outcome::Unknown
    );
    state.pause_schedule(schedule).unwrap();
    let once = state
        .add_schedule(
            Schedule::new(
                archived.clone(),
                "Retained once",
                "Never execute",
                0,
                5,
                None,
            )
            .unwrap(),
        )
        .unwrap();
    state.pause_schedule(once).unwrap();
    let sid = schedule.to_string();
    let once_id = once.to_string();
    let unknown_arg = unknown_id.to_string();
    let stale_owner = dot("CurrentDifferentRoute");
    state.add_account(stale_owner.clone()).unwrap();
    let mut old_alias = stale_owner;
    old_alias.remote_profile = archived.remote_profile.clone();
    let mut historical =
        Schedule::new(old_alias, "Historical alias", "Kept", 0, 1, Some(10)).unwrap();
    historical.pause();
    let alias_schedule = historical.id;
    state.schedules.push(historical);
    let alias_schedule_arg = alias_schedule.to_string();
    let stale_delete = ScheduleDeleteReview::prepare(&state, schedule).unwrap();
    // Native export is local-only but its historical API intentionally
    // requires a supported native route (no proxy/workspace); keep a
    // distinct archived native fixture, never invoke its provider commands.
    let native = dot("RetiredNative");
    state.add_account(native.clone()).unwrap();
    let native_record = state
        .native_journal
        .claim(
            &native,
            "native-thread",
            NativeMode::ExistingThread,
            "fixture-model",
            "medium",
            "Retained native prompt",
            10,
        )
        .unwrap()
        .id();
    let native_record_arg = native_record.to_string();
    state.native_journal.recover_after_restart(20);
    let native_id = native.id.to_string();

    let store = Store::new(db.clone()).lock().unwrap();
    store.save(&state).unwrap();
    set_lifecycle(&store, &mut state, archived.id, LifecycleState::Archived);
    set_lifecycle(&store, &mut state, native.id, LifecycleState::Archived);
    let archived_revision = state
        .account_lifecycle_revision(archived.id)
        .unwrap()
        .unwrap();
    let before = std::fs::read(&db).unwrap();
    // Direct state-scoped mutation boundaries, not only CLI preflight.
    assert!(!stale_delete.current(&state));
    let mut candidate = state.clone();
    assert!(
        store
            .confirm_schedule_delete(&mut candidate, stale_delete, true)
            .is_err()
    );
    assert!(
        store
            .archive_dot_unknown(&mut candidate, archived.id, unknown_id, true)
            .is_err()
    );
    for id in [schedule, once, alias_schedule] {
        assert!(candidate.pause_schedule(id).is_err());
        assert!(candidate.delete_schedule(id).is_err());
        assert!(ScheduleDeleteReview::prepare(&candidate, id).is_err());
    }
    assert!(
        candidate
            .remove_native_journal_record(native.id, native_record)
            .is_err()
    );
    assert_eq!(
        serde_json::to_vec(&candidate).unwrap(),
        serde_json::to_vec(&state).unwrap()
    );
    // New or staged aliases cannot bypass archived profile or room.
    for same_profile in [true, false] {
        let mut alias = dot("Alias");
        if same_profile {
            alias.remote_profile = archived.remote_profile.clone();
        } else {
            alias.remote_room = archived.remote_room.clone();
        }
        assert!(dot_alias(&archived, &alias));
        let mut malformed = state.clone();
        assert!(malformed.add_account(alias.clone()).is_err());
        malformed.accounts.push(alias.clone());
        assert!(
            malformed
                .active_account(alias.id, RouteUse::Direct)
                .is_err()
        );
        assert!(
            malformed
                .active_account(alias.id, RouteUse::Management)
                .is_err()
        );
        assert!(
            preflight_cli_route(&malformed, &["send", &alias.id.to_string(), "Never"]).is_err()
        );
        assert!(store.save(&malformed).is_err());
    }
    assert_eq!(std::fs::read(&db).unwrap(), before);
    drop(store);

    let missing = tmp.path().join("must-not-open-or-write");
    let root = tmp.path().to_str().unwrap();
    let path = missing.to_str().unwrap();
    // Explicit account/schedule branches of active_route::preflight_cli_route,
    // including deferred-provider command names and verified history export.
    let commands: Vec<Vec<&str>> = vec![
        vec!["dot-workspace", &aid, "workspace"],
        vec!["dot-download", &aid, "fixture-old", "file_id", path],
        vec!["dots", &aid],
        vec!["dot-profile-create", &aid, "name"],
        vec!["dot-rate-limits", &aid],
        vec!["dot-model-roster", &aid],
        vec!["dot-delete", &aid, "profile", "profile-Retired"],
        vec!["dot-select", &aid, "profile-Retired"],
        vec!["dot-library-download", &aid, "node", "file", path],
        vec!["dot-memory-snapshot", &aid, path, "confirm-private-export"],
        vec![
            "dot-memory-snapshot-verified",
            &aid,
            path,
            "confirm-verified-read",
        ],
        vec!["dot-memory-export", &aid],
        vec!["dot-runtime-status", &aid],
        vec![
            "dot-runtime-change",
            &aid,
            "profile-Retired",
            "running",
            "pause",
        ],
        vec!["dot-library", &aid],
        vec!["dot-page-create", &aid, "document", "fixture"],
        vec!["dot-threads", &aid],
        vec!["dot-goal", &aid],
        vec!["dot-goal-set", &aid, "thread", "sha", "goal"],
        vec!["dot-goal-clear", &aid, "thread", "sha"],
        vec!["dot-celsius", &aid],
        vec!["dot-live", &aid],
        vec!["dot-history", &aid],
        vec!["chat-new", &aid, "fixture"],
        vec!["chat-select", &aid, "default"],
        vec!["schedule-add", &aid, "new", "1", "10", "Never"],
        vec!["schedule-calendar", &aid, "new", "daily@00:00Z", "Never"],
        vec!["schedule-run-now", &sid],
        vec!["schedule-tick", &aid],
        vec!["schedule-resume", &sid],
        vec!["schedule-edit", &sid, "new", "Never"],
        vec!["schedule-rearm-once", &once_id, "1"],
        vec![
            "dot-outbox-archive",
            &aid,
            &unknown_arg,
            "confirm-local-review",
        ],
        vec!["schedule-pause", &sid],
        vec!["schedule-delete", &sid, "confirm-delete"],
        vec!["schedule-pause", &alias_schedule_arg],
        vec!["schedule-delete", &alias_schedule_arg, "confirm-delete"],
        vec![
            "dot-native-forget",
            &native_id,
            &native_record_arg,
            "confirm-delete",
        ],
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
            "Never",
            path,
            "inert.txt",
            "text/plain",
        ],
        vec![
            "dot-send-files",
            &aid,
            root,
            "bad-sha",
            "Never",
            path,
            "inert.txt",
            "text/plain",
        ],
        vec![
            "send-files",
            &aid,
            root,
            "bad-sha",
            "Never",
            path,
            "inert.txt",
            "text/plain",
        ],
        vec!["send-image", &aid, root, path, "bad-sha", "Never"],
        vec!["send", &aid, "Never"],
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
            "Never",
        ],
    ];
    let mut outcomes = Vec::new();
    for args in &commands {
        outcomes.push((
            args[0],
            command(&db, args).output().unwrap(),
            std::fs::read(&db).unwrap(),
        ));
    }
    // Keep stdin open and unwritten; the actual import parser would block.
    let mut process = command(&db, &["dot-auth-status", &aid, "inspect-import-stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let finished = loop {
        if process.try_wait().unwrap().is_some() {
            break true;
        }
        if Instant::now() >= deadline {
            process.kill().unwrap();
            break false;
        }
        thread::sleep(Duration::from_millis(5));
    };
    let auth = process.wait_with_output().unwrap();
    stopped.store(true, Ordering::Release);
    observer.join().unwrap();
    assert_eq!(
        attempts.load(Ordering::Acquire),
        0,
        "A provider path reached the rejecting proxy"
    );
    for (label, out, bytes) in outcomes {
        assert_conflict(label, out);
        assert_eq!(bytes, before, "{label}: changed state");
    }
    assert!(finished, "Credential stdin consumed before archive gate");
    assert_conflict("dot-auth-status", auth);
    assert!(!missing.exists());
    assert_eq!(std::fs::read(&db).unwrap(), before);

    for args in [
        vec!["status"],
        vec!["search", "Retained private transcript"],
        vec!["schedules"],
        vec!["schedule-history", &sid],
        vec!["dot-outbox", &aid],
        vec!["dot-native-journal", &native_id, "native-thread"],
    ] {
        let _ = successful(&db, &args);
    }
    let out = successful(&db, &["dot-outbox", &aid]);
    let outbox: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(
        outbox["records"]
            .as_array()
            .unwrap()
            .iter()
            .any(|record| record["state"] == "unknown")
    );
    let history = successful(&db, &["schedule-history", &sid]);
    let rows: Value = serde_json::from_slice(&history.stdout).unwrap();
    assert_eq!(rows[0]["outcome"], "unknown");

    // Exact explicit local JSON export remains usable while archived.
    let json_path = tmp.path().join("archived.json");
    let out_path = json_path.to_str().unwrap();
    let preview = successful(&db, &["transcript-json-preview", "account", &aid, out_path]);
    let summary: Value = serde_json::from_slice(&preview.stdout).unwrap();
    let stamp = summary["exported_at_ms"].as_u64().unwrap().to_string();
    let sha = summary["approval_sha256"].as_str().unwrap();
    assert!(!json_path.exists());
    let _ = successful(
        &db,
        &[
            "transcript-json-export",
            "account",
            &aid,
            out_path,
            &stamp,
            sha,
        ],
    );
    let json = std::fs::read_to_string(&json_path).unwrap();
    assert!(json.contains("Retained private transcript"));
    assert!(!json.contains("fixture-only"));
    // Native private export also retains Unknown state, without touching a
    // provider or needing a current running turn.
    let md_path = tmp.path().join("archived-native.md");
    let out_path = md_path.to_str().unwrap();
    let preview = successful(
        &db,
        &[
            "dot-native-export-preview",
            &native_id,
            "native-thread",
            out_path,
        ],
    );
    let summary: Value = serde_json::from_slice(&preview.stdout).unwrap();
    let sha = summary["approval_sha256"].as_str().unwrap();
    assert!(!md_path.exists());
    let _ = successful(
        &db,
        &[
            "dot-native-export",
            &native_id,
            "native-thread",
            out_path,
            sha,
            "confirm-private-export",
        ],
    );
    assert!(
        std::fs::read_to_string(&md_path)
            .unwrap()
            .contains("Unknown")
    );
    assert_eq!(std::fs::read(&db).unwrap(), before);

    let store = Store::new(db.clone()).lock().unwrap();
    let mut recovered = store.load().unwrap();
    assert!(recovered.is_account_archived(archived.id));
    assert_eq!(recovered.account(archived.id).unwrap(), &archived);
    let schedules = serde_json::to_vec(&recovered.schedules).unwrap();
    let history = serde_json::to_vec(&recovered.conversations).unwrap();
    set_lifecycle(&store, &mut recovered, archived.id, LifecycleState::Active);
    assert!(!recovered.is_account_archived(archived.id));
    assert_ne!(
        recovered.account_lifecycle_revision(archived.id).unwrap(),
        Some(archived_revision)
    );
    assert_eq!(serde_json::to_vec(&recovered.schedules).unwrap(), schedules);
    assert_eq!(
        serde_json::to_vec(&recovered.conversations).unwrap(),
        history
    );
    assert!(
        recovered
            .schedules
            .iter()
            .all(|s| s.next_at_ms.is_none() && !s.pending())
    );
    let restored = std::fs::read(&db).unwrap();
    drop(store);
    // A restored account without an explicitly resumed schedule has no due
    // work. No transport, no claim, no implicit rearm on actual CLI tick.
    let result = command(&db, &["schedule-tick", &aid])
        .env_remove("CONCLAVE_API_KEY")
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    assert!(result.stdout.is_empty());
    assert_eq!(std::fs::read(&db).unwrap(), restored);

    // Existing explicit local maintenance is available again only after
    // restoration; the lifecycle commit itself never performs these writes.
    let _ = successful(&db, &["schedule-pause", &sid]);
    let _ = successful(&db, &["schedule-delete", &once_id, "confirm-delete"]);
    let _ = successful(
        &db,
        &["schedule-delete", &alias_schedule_arg, "confirm-delete"],
    );
    let _ = successful(
        &db,
        &[
            "dot-outbox-archive",
            &aid,
            &unknown_arg,
            "confirm-local-review",
        ],
    );
    let store = Store::new(db.clone()).lock().unwrap();
    let mut current = store.load().unwrap();
    assert!(
        current
            .schedules
            .iter()
            .all(|s| s.id != once && s.id != alias_schedule)
    );
    assert!(current.schedules.iter().all(|s| s.next_at_ms.is_none()));
    let row = current
        .messages(archived.id)
        .iter()
        .find(|m| m.id == unknown_id)
        .unwrap();
    assert_eq!(row.delivery, Delivery::Unknown);
    assert!(row.outbox_reviewed_at_ms.is_some());
    assert!(current.is_account_archived(native.id));
    assert_eq!(current.native_journal.records().len(), 1);
    set_lifecycle(&store, &mut current, native.id, LifecycleState::Active);
    drop(store);
    let _ = successful(
        &db,
        &[
            "dot-native-forget",
            &native_id,
            &native_record_arg,
            "confirm-delete",
        ],
    );
    let final_state = Store::new(db).lock().unwrap().load().unwrap();
    assert!(final_state.native_journal.records().is_empty());
}
