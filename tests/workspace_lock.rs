use conclave::{Snapshot, Store};
use std::process::Command;
#[test]
fn cli_refuses_to_write_while_another_process_holds_workspace() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("workspace.json");
    let owner = Store::new(path.clone()).lock().unwrap();
    owner.save(&Snapshot::default()).unwrap();
    let before = std::fs::read(&path).unwrap();
    let blocked = Command::new(env!("CARGO_BIN_EXE_conclavectl"))
        .env("CONCLAVE_DATA_PATH", &path)
        .args([
            "add",
            "hermes",
            "fixture",
            "http://127.0.0.1:8642",
            "hermes",
        ])
        .output()
        .unwrap();
    assert!(!blocked.status.success());
    assert!(String::from_utf8_lossy(&blocked.stderr).contains("locked"));
    assert_eq!(std::fs::read(&path).unwrap(), before);
    drop(owner);
    let accepted = Command::new(env!("CARGO_BIN_EXE_conclavectl"))
        .env("CONCLAVE_DATA_PATH", &path)
        .args([
            "add",
            "hermes",
            "fixture",
            "http://127.0.0.1:8642",
            "hermes",
        ])
        .output()
        .unwrap();
    assert!(accepted.status.success(), "{:?}", accepted.stderr);
    assert_eq!(
        Store::new(path)
            .lock()
            .unwrap()
            .load()
            .unwrap()
            .accounts
            .len(),
        1
    );
}
