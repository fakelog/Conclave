use conclave::{Account, Delivery, Message, Provider, Role, Snapshot, Store};
use std::{
    path::Path,
    process::{Command, Output},
};
fn cli(path: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_conclavectl"))
        .env("CONCLAVE_DATA_PATH", path)
        .env_remove("CONCLAVE_API_KEY")
        .args(args)
        .output()
        .unwrap()
}
#[test]
fn actual_cli_local_view_and_archive_never_send() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("workspace.json");
    let store = Store::new(path.clone()).lock().unwrap();
    let mut s = Snapshot::default();
    let mut a = Account::new("fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    a.remote_profile = Some("dot-fixture".into());
    a.remote_room = Some("room-fixture".into());
    let id = a.id;
    s.add_account(a).unwrap();
    let m = Message::new(
        Role::User,
        "interrupted text".into(),
        None,
        Delivery::Sending,
    )
    .unwrap();
    let mid = m.id;
    s.append(id, m).unwrap();
    let mut reply = Message::new(
        Role::Assistant,
        "not an ACK".into(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    reply.remote_id = Some("actual-reply".into());
    s.append(id, reply).unwrap();
    store.save(&s).unwrap();
    drop(store);
    let before = std::fs::read(&path).unwrap();
    let aid = id.to_string();
    let mid = mid.to_string();
    let out = cli(&path, &["dot-outbox", &aid]);
    assert!(out.status.success(), "{:?}", out.stderr);
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["records"][0]["state"], "unknown");
    assert_eq!(json["records"].as_array().unwrap().len(), 1);
    assert_eq!(json["assistant_rows_omitted"], 1);
    assert!(!String::from_utf8_lossy(&out.stdout).contains("not an ACK"));
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert!(
        !cli(&path, &["dot-outbox-archive", &aid, &mid, "bad-confirm"])
            .status
            .success()
    );
    assert_eq!(std::fs::read(&path).unwrap(), before);
    let result = cli(
        &path,
        &["dot-outbox-archive", &aid, &mid, "confirm-local-review"],
    );
    assert!(result.status.success(), "{:?}", result.stderr);
    let archived = cli(&path, &["dot-outbox", &aid]);
    let json: serde_json::Value = serde_json::from_slice(&archived.stdout).unwrap();
    assert_eq!(json["records"][0]["state"], "archived_unknown");
    assert_eq!(json["records"][0]["text"], "interrupted text");
    assert!(json["records"][0]["remote_id"].is_null());
    assert!(json["records"][0]["reviewed_at_ms"].is_u64());
    let store = Store::new(path).lock().unwrap();
    assert_eq!(
        store.load().unwrap().messages(id)[0].delivery,
        Delivery::Unknown
    );
}
