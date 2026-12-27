use conclave::{Account, Provider, Snapshot, Store, dot_native_journal::NativeMode};
use std::process::Command;
#[test]
fn native_cli_preview_hash_binds_private_new_file_and_no_network() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.json");
    let output = dir.path().join("native.md");
    let other = dir.path().join("other.md");
    let mut state = Snapshot::default();
    let a = Account::new("fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    let id = a.id.to_string();
    state.add_account(a.clone()).unwrap();
    state
        .native_journal
        .claim(
            &a,
            "native-thread",
            NativeMode::ExistingThread,
            "m",
            "low",
            "hello https://private.invalid/signed",
            0,
        )
        .unwrap();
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
    let result = cmd(&[
        "dot-native-export-preview",
        &id,
        "native-thread",
        output.to_str().unwrap(),
    ]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(!output.exists());
    let value: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    let hash = value["approval_sha256"].as_str().unwrap();
    let md = value["redacted_markdown"].as_str().unwrap();
    assert!(!md.contains("https://"));
    assert!(md.contains("Unknown"));
    assert!(
        !cmd(&[
            "dot-native-export",
            &id,
            "native-thread",
            other.to_str().unwrap(),
            hash,
            "confirm-private-export"
        ])
        .status
        .success()
    );
    assert!(!other.exists());
    assert!(
        !cmd(&[
            "dot-native-export",
            &id,
            "native-thread",
            output.to_str().unwrap(),
            hash
        ])
        .status
        .success()
    );
    assert!(
        cmd(&[
            "dot-native-export",
            &id,
            "native-thread",
            output.to_str().unwrap(),
            hash,
            "confirm-private-export"
        ])
        .status
        .success()
    );
    assert_eq!(std::fs::read_to_string(output).unwrap(), md);
    let reopened = Store::new(path).lock().unwrap().load().unwrap();
    assert_eq!(reopened.native_journal.records().len(), 1);
    assert!(reopened.conversations.is_empty());
}
