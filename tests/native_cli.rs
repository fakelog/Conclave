use conclave::{Account, Provider, Snapshot, Store, dot_native_journal::NativeMode};
use std::process::Command;

#[test]
fn cli_requires_review_and_local_journal_is_account_scoped() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.json");
    let mut state = Snapshot::default();
    let account = Account::new(
        "fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        Provider::Dot.default_model(),
    )
    .unwrap();
    let other = Account::new(
        "other",
        Provider::Dot,
        Provider::Dot.default_url(),
        Provider::Dot.default_model(),
    )
    .unwrap();
    let id = account.id.to_string();
    let other_id = other.id.to_string();
    state.add_account(account.clone()).unwrap();
    state.add_account(other.clone()).unwrap();
    let recorded = state
        .native_journal
        .claim(
            &account,
            "native-a",
            NativeMode::ExistingThread,
            "m",
            "low",
            "private fixture one",
            0,
        )
        .unwrap()
        .id();
    state.native_journal.recover_after_restart(1);
    let other_record = state
        .native_journal
        .claim(
            &other,
            "native-b",
            NativeMode::ExistingThread,
            "m",
            "low",
            "other fixture private",
            0,
        )
        .unwrap()
        .id();
    state.native_journal.recover_after_restart(1);
    Store::new(path.clone())
        .lock()
        .unwrap()
        .save(&state)
        .unwrap();
    let cmd = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_conclavectl"))
            .env("CONCLAVE_DATA_PATH", &path)
            .env_remove("CONCLAVE_API_KEY")
            .args(args)
            .output()
            .unwrap()
    };
    // No credentials or TTY; these fail before any adapter connection.
    assert!(
        !cmd(&["dot-native-thread-read", &id, "native-a"])
            .status
            .success()
    );
    assert!(!cmd(&["dot-native-thread-start", &id, "m"]).status.success());
    assert!(
        !cmd(&["dot-native-thread-resume", &id, "native-a", "m"])
            .status
            .success()
    );
    assert!(
        !cmd(&[
            "dot-native-turn",
            &id,
            "native-a",
            "existing",
            "m",
            "low",
            "review prompt"
        ])
        .status
        .success()
    );
    let listed = cmd(&["dot-native-journal", &id]);
    assert!(listed.status.success());
    let rows: serde_json::Value = serde_json::from_slice(&listed.stdout).unwrap();
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_eq!(rows[0]["id"], recorded.to_string());
    assert!(!String::from_utf8_lossy(&listed.stdout).contains("other fixture private"));
    let listed = cmd(&["dot-native-journal", &id, "other-thread"]);
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&listed.stdout).unwrap(),
        serde_json::json!([])
    );
    assert!(
        !cmd(&[
            "dot-native-forget",
            &id,
            &other_record.to_string(),
            "confirm-delete"
        ])
        .status
        .success()
    );
    assert!(
        !cmd(&["dot-native-forget", &id, &recorded.to_string()])
            .status
            .success()
    );
    assert!(
        cmd(&[
            "dot-native-forget",
            &id,
            &recorded.to_string(),
            "confirm-delete"
        ])
        .status
        .success()
    );
    let state = Store::new(path).lock().unwrap().load().unwrap();
    assert_eq!(state.native_journal.records().len(), 1);
    assert_eq!(state.native_journal.records()[0].id(), other_record);
    assert!(state.conversations.is_empty());
    assert!(state.schedules.is_empty());
    assert_ne!(id, other_id);
}
