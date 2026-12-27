use conclave::prompts::{MAX_BODY_BYTES, MAX_TEMPLATES, PromptDraft, PromptLibrary};
use conclave::{Account, Provider, Snapshot, Store};

fn draft(title: &str, body: &str, alias: &str) -> PromptDraft {
    PromptDraft::new(title, body, None, Some("Work".into()), Some(alias.into())).unwrap()
}

#[test]
fn library_persist_edit_pin_and_insert_literal_without_conversation_changes() {
    let mut state = Snapshot::default();
    let account = Account::new(
        "fixture",
        Provider::OpenAiCompatible,
        "http://127.0.0.1:1/v1",
        "mock",
    )
    .unwrap();
    let aid = account.id;
    state.add_account(account).unwrap();
    let id = state
        .prompts
        .create(
            draft(
                "Review",
                "  Read {{clipboard}} {{name}}\n{{cursor}}  ",
                "/Review",
            ),
            100,
        )
        .unwrap();
    let other = state
        .prompts
        .create(draft("Other", "review this", "other"), 100)
        .unwrap();
    assert_eq!(state.prompts.search("/REVIEW").unwrap()[0].id, id);
    state.prompts.pin(other, true, 101).unwrap();
    assert_eq!(state.prompts.search("").unwrap()[0].id, other);
    assert_eq!(state.prompts.search("work").unwrap().len(), 2);
    assert!(state.prompts.search(&"a".repeat(513)).is_err());
    let before = state.prompts.clone();
    assert!(
        state
            .prompts
            .update(other, draft("Bad", "bad", "/review"), 200)
            .is_err()
    );
    assert!(
        state
            .prompts
            .copy_into_empty_draft(id, "existing draft")
            .is_err()
    );
    assert_eq!(state.prompts, before);
    let body = state.prompts.copy_into_empty_draft(id, "").unwrap();
    assert_eq!(body, "  Read {{clipboard}} {{name}}\n{{cursor}}  ");
    assert!(state.messages(aid).is_empty());
    assert!(state.schedules.is_empty());
    assert_eq!(state.prompts.get(id).unwrap().usage_count, 1);
    state
        .prompts
        .update(id, draft("Updated", "new literal", "new"), 50)
        .unwrap();
    assert_eq!(state.prompts.get(id).unwrap().updated_at_ms, 100);
    assert_eq!(state.prompts.get(id).unwrap().created_at_ms, 100);
    assert_eq!(state.prompts.get(id).unwrap().usage_count, 1);
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("state.json")).lock().unwrap();
    store.save(&state).unwrap();
    let mut restored = store.load().unwrap();
    assert_eq!(restored.prompts, state.prompts);
    assert!(restored.messages(aid).is_empty());
    restored.prompts.delete(id).unwrap();
    store.save(&restored).unwrap();
    assert!(store.load().unwrap().prompts.get(id).is_err());
}

#[test]
fn validates_bounds_and_corrupt_persisted_duplicate_ids_and_aliases() {
    let old = serde_json::to_value(Snapshot::default()).unwrap();
    assert!(old.get("prompts").is_none());
    let old: Snapshot = serde_json::from_value(old).unwrap();
    assert!(old.prompts.is_empty());
    for (title, body, alias) in [
        ("", "body", "valid"),
        ("bad\u{202e}", "body", "valid"),
        ("valid", "zero\0", "valid"),
        ("valid", " ", "valid"),
        ("valid", "body", "bad alias"),
        (&"x".repeat(121), "body", "valid"),
        ("valid", &"x".repeat(MAX_BODY_BYTES + 1), "valid"),
    ] {
        assert!(PromptDraft::new(title, body, None, None, Some(alias.into())).is_err());
    }
    let mut state = Snapshot::default();
    let first = state
        .prompts
        .create(draft("One", "text", "one"), 0)
        .unwrap();
    let second = state
        .prompts
        .create(draft("Two", "text", "two"), 0)
        .unwrap();
    let valid = serde_json::to_value(&state).unwrap();
    for field in ["id", "trigger"] {
        let mut corrupt = valid.clone();
        if field == "id" {
            corrupt["prompts"]["templates"][1]["id"] = serde_json::json!(first);
        } else {
            corrupt["prompts"]["templates"][1]["draft"]["trigger"] = serde_json::json!("one");
        }
        let bad: Snapshot = serde_json::from_value(corrupt).unwrap();
        assert!(bad.validate().is_err());
    }
    assert_ne!(first, second);
    let mut library = PromptLibrary::default();
    for _ in 0..MAX_TEMPLATES {
        library
            .create(
                PromptDraft::new("title", "body", None, None, None).unwrap(),
                0,
            )
            .unwrap();
    }
    assert!(library.create(draft("full", "body", "alias"), 0).is_err());
    library.validate().unwrap();
}

#[test]
fn cli_crud_is_local_and_requires_delete_confirmation() {
    use std::{net::TcpListener, process::Command};
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut state = Snapshot::default();
    let account = Account::new(
        "fixture",
        Provider::OpenAiCompatible,
        &format!("http://{}/v1", listener.local_addr().unwrap()),
        "mock",
    )
    .unwrap();
    let aid = account.id;
    state.add_account(account).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.json");
    {
        Store::new(path.clone())
            .lock()
            .unwrap()
            .save(&state)
            .unwrap();
    }
    let cmd = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_conclavectl"))
            .env("CONCLAVE_DATA_PATH", &path)
            .env("CONCLAVE_API_KEY", "only-local-fixture")
            .args(args)
            .output()
            .unwrap()
    };
    let created = cmd(&[
        "prompt-add",
        "Review",
        "/Review",
        "Work",
        "literal {{clipboard}}",
    ]);
    assert!(
        created.status.success(),
        "{}",
        String::from_utf8_lossy(&created.stderr)
    );
    let id = String::from_utf8(created.stdout).unwrap();
    let id = id.trim();
    assert_eq!(cmd(&["prompt-show", id]).stdout, b"literal {{clipboard}}");
    let found = cmd(&["prompts", "/review"]);
    assert!(found.status.success());
    let found: serde_json::Value = serde_json::from_slice(&found.stdout).unwrap();
    assert_eq!(found[0]["id"], id);
    assert!(cmd(&["prompt-pin", id, "yes"]).status.success());
    assert!(
        cmd(&["prompt-edit", id, "Edited", "-", "-", "new"])
            .status
            .success()
    );
    assert!(!cmd(&["prompt-delete", id]).status.success());
    assert!(
        cmd(&["prompt-delete", id, "confirm-delete"])
            .status
            .success()
    );
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    let state = Store::new(path).lock().unwrap().load().unwrap();
    assert!(state.prompts.is_empty());
    assert!(state.messages(aid).is_empty());
    assert!(state.schedules.is_empty());
}
