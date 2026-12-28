use conclave::{
    Account, Delivery, DotFileJournal, Error, Message, Provider, Role, SendOutcome, Snapshot,
    Store, dot_upload::FileReceipt,
};
use std::{
    path::Path,
    process::{Command, Output},
};

fn account() -> Account {
    let mut a = Account::new("synthetic", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    a.remote_profile = Some("dot-fixture".into());
    a.remote_room = Some("room-fixture".into());
    a.dot_account_id = Some("workspace-fixture".into());
    a
}
fn receipt(name: &str) -> FileReceipt {
    FileReceipt {
        name: name.into(),
        mime_type: "text/plain".into(),
        bytes: 5,
        sha256: "a".repeat(64),
        sanitized_image: None,
    }
}
fn fixture(dir: &Path) -> (Store, Snapshot, Account) {
    let store = Store::new(dir.join("workspace.json")).lock().unwrap();
    let mut state = Snapshot::default();
    let a = account();
    state.add_account(a.clone()).unwrap();
    store.save(&state).unwrap();
    (store, state, a)
}
fn message(a: &Account) -> Message {
    let mut m = Message::new(Role::User, "inspect files".into(), None, Delivery::Sending).unwrap();
    m.dot_file_upload = Some(
        DotFileJournal::new(
            a,
            &m.text,
            &[receipt("reviewed.txt"), receipt("reviewed2.txt")],
        )
        .unwrap(),
    );
    m
}
#[test]
fn durable_claim_recovery_and_exact_completion() {
    let d = tempfile::tempdir().unwrap();
    let (store, mut state, a) = fixture(d.path());
    let m = message(&a);
    store
        .claim_dot_file_message(&mut state, a.id, m.clone())
        .unwrap();
    let snapshot: serde_json::Value =
        serde_json::from_slice(&std::fs::read(store.path()).unwrap()).unwrap();
    let row = &snapshot["conversations"][a.id.to_string()]["messages"][0];
    assert_eq!(row["delivery"], "sending");
    assert_eq!(row["dot_file_upload"]["room"], "room-fixture");
    assert_eq!(row["dot_file_upload"]["files"].as_array().unwrap().len(), 2);
    assert_eq!(
        store.load().unwrap().messages(a.id)[0].delivery,
        Delivery::Unknown
    );
    // A changed message cannot consume someone else's pending journal.
    let mut different = m.clone();
    different.text = "different".into();
    assert!(
        store
            .finish_dot_file_message(
                &mut state,
                a.id,
                &different,
                Ok(SendOutcome::Accepted {
                    remote_id: Some("wrong".into())
                })
            )
            .is_err()
    );
    assert_eq!(state.messages(a.id)[0].delivery, Delivery::Sending);
    store
        .finish_dot_file_message(
            &mut state,
            a.id,
            &m,
            Ok(SendOutcome::Accepted {
                remote_id: Some("remote-accepted".into()),
            }),
        )
        .unwrap();
    let recovered = store.load().unwrap();
    assert_eq!(recovered.messages(a.id)[0].delivery, Delivery::Accepted);
    assert_eq!(
        recovered.messages(a.id)[0].remote_id.as_deref(),
        Some("remote-accepted")
    );
    assert_eq!(
        recovered.messages(a.id)[0].dot_file_upload,
        m.dot_file_upload
    );
    assert!(
        store
            .finish_dot_file_message(
                &mut state,
                a.id,
                &m,
                Ok(SendOutcome::Accepted {
                    remote_id: Some("remote-accepted".into())
                })
            )
            .is_err()
    );
}
#[test]
fn failure_is_unknown_and_duplicate_remote_is_not_accepted() {
    let d = tempfile::tempdir().unwrap();
    let (store, mut state, a) = fixture(d.path());
    let first = message(&a);
    store
        .claim_dot_file_message(&mut state, a.id, first.clone())
        .unwrap();
    assert!(matches!(
        store.finish_dot_file_message(&mut state, a.id, &first, Err(Error::Transport)),
        Err(Error::Transport)
    ));
    assert_eq!(
        store.load().unwrap().messages(a.id)[0].delivery,
        Delivery::Unknown
    );
    let second = message(&a);
    store
        .claim_dot_file_message(&mut state, a.id, second.clone())
        .unwrap();
    store
        .finish_dot_file_message(
            &mut state,
            a.id,
            &second,
            Ok(SendOutcome::Accepted {
                remote_id: Some("remote".into()),
            }),
        )
        .unwrap();
    let third = message(&a);
    store
        .claim_dot_file_message(&mut state, a.id, third.clone())
        .unwrap();
    assert!(matches!(
        store.finish_dot_file_message(
            &mut state,
            a.id,
            &third,
            Ok(SendOutcome::Accepted {
                remote_id: Some("remote".into())
            })
        ),
        Err(Error::Protocol)
    ));
    assert_eq!(
        store.load().unwrap().messages(a.id)[2].delivery,
        Delivery::Unknown
    );
}
#[test]
fn manifest_pin_receipt_limits_and_legacy_state() {
    let a = account();
    let r = receipt("name.txt");
    let m = DotFileJournal::new(&a, "one", std::slice::from_ref(&r)).unwrap();
    assert!(m.matches(&a, "one", std::slice::from_ref(&r)).unwrap());
    assert!(!m.matches(&a, "two", std::slice::from_ref(&r)).unwrap());
    let mut changed = a.clone();
    changed.remote_room = Some("other-room".into());
    assert!(
        !m.matches(&changed, "one", std::slice::from_ref(&r))
            .unwrap()
    );
    assert!(DotFileJournal::new(&a, "one", &[r.clone(), r.clone()]).is_err());
    let mut oversize = Vec::new();
    for i in 0..3 {
        let mut f = receipt(&format!("{i}.pdf"));
        f.bytes = conclave::dot_upload::MAX_FILE_BYTES;
        oversize.push(f);
    }
    assert!(DotFileJournal::new(&a, "one", &oversize).is_err());
    let ordinary = Message::new(Role::User, "text".into(), None, Delivery::Accepted).unwrap();
    let old = serde_json::to_value(&ordinary).unwrap();
    assert!(old.get("dot_file_upload").is_none());
    assert_eq!(serde_json::from_value::<Message>(old).unwrap(), ordinary);
}
#[test]
fn scoped_history_retains_journal_when_room_changes() {
    let d = tempfile::tempdir().unwrap();
    let (store, mut state, a) = fixture(d.path());
    let m = message(&a);
    store
        .claim_dot_file_message(&mut state, a.id, m.clone())
        .unwrap();
    assert!(
        store
            .finish_dot_file_message(&mut state, a.id, &m, Err(Error::Transport))
            .is_err()
    );
    let profile=conclave::dot::parse_profile(&serde_json::json!({"id":"dot-other","messaging_room_id":"room-other","display_name":"Other"})).unwrap();
    state.choose_dot(a.id, &profile).unwrap();
    store.save(&state).unwrap();
    let restored = store.load().unwrap();
    assert!(restored.messages(a.id).is_empty());
    let key = format!("{}:remote:room-fixture", a.id);
    assert_eq!(
        restored.saved_sessions[&key].messages[0].dot_file_upload,
        m.dot_file_upload
    );
    let mut bad = restored;
    bad.saved_sessions.get_mut(&key).unwrap().messages[0]
        .dot_file_upload
        .as_mut()
        .unwrap()
        .room = "other".into();
    assert!(bad.validate().is_err());
}
fn cli(path: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_conclavectl"))
        .env("CONCLAVE_DATA_PATH", path)
        .env_remove("CONCLAVE_API_KEY")
        .args(args)
        .output()
        .unwrap()
}
#[test]
fn actual_cli_preflight_and_digest_guards_do_not_connect() {
    let d = tempfile::tempdir().unwrap();
    let (store, _, a) = fixture(d.path());
    let path = store.path().to_owned();
    let before = std::fs::read(&path).unwrap();
    drop(store);
    let file = d.path().join("private-local-source.txt");
    std::fs::write(&file, b"sensitive fixture bytes").unwrap();
    let id = a.id.to_string();
    let root = d.path().to_str().unwrap();
    let f = file.to_str().unwrap();
    let preview = cli(
        &path,
        &[
            "dot-files-preview",
            &id,
            root,
            "review",
            f,
            "display.txt",
            "text/plain",
        ],
    );
    assert!(preview.status.success(), "{:?}", preview.stderr);
    let output = String::from_utf8(preview.stdout).unwrap();
    assert!(!output.contains(f));
    assert!(!output.contains("sensitive fixture bytes"));
    let value: serde_json::Value = serde_json::from_str(&output).unwrap();
    assert_eq!(value["journal"]["files"][0]["name"], "display.txt");
    assert_eq!(value["journal"]["files"][0]["bytes"], 23);
    let sha = value["journal"]["approval_sha256"].as_str().unwrap();
    assert_eq!(sha.len(), 64);
    let wrong = cli(
        &path,
        &[
            "dot-send-files",
            &id,
            root,
            sha,
            "different",
            f,
            "display.txt",
            "text/plain",
        ],
    );
    assert!(!wrong.status.success());
    assert!(String::from_utf8_lossy(&wrong.stderr).contains("violate workspace state"));
    let missing = cli(
        &path,
        &[
            "dot-send-files",
            &id,
            root,
            sha,
            "review",
            f,
            "display.txt",
            "text/plain",
        ],
    );
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("credential is missing"));
    std::fs::write(&file, b"same size maybe changed").unwrap();
    let changed = cli(
        &path,
        &[
            "dot-send-files",
            &id,
            root,
            sha,
            "review",
            f,
            "display.txt",
            "text/plain",
        ],
    );
    assert!(!changed.status.success());
    assert!(String::from_utf8_lossy(&changed.stderr).contains("violate workspace state"));
    assert_eq!(std::fs::read(&path).unwrap(), before);
}
