//! Real local file/store regression tests for BotArk v1 prompt transfer.
//! No credentials or provider contact.
use conclave::{
    Error, Snapshot, Store,
    prompts::{
        MAX_PROMPT_JSON_BYTES, PromptDraft, PromptExportReview, PromptImportReview, PromptLibrary,
    },
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn fixture() -> (tempfile::TempDir, Store, Snapshot, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let store = Store::new(root.join("workspace.json")).lock().unwrap();
    let state = Snapshot::default();
    store.save(&state).unwrap();
    (dir, store, state, root)
}
fn write(path: &Path, doc: Value) {
    fs::write(path, serde_json::to_vec(&doc).unwrap()).unwrap();
}
fn incoming(id: &str, title: &str, body: &str, alias: &str) -> Value {
    json!({"id":id,"title":title,"body":body,"trigger":alias})
}

#[cfg(target_os = "linux")]
#[test]
fn canonical_export_and_import_use_real_local_files() {
    use std::os::unix::fs::PermissionsExt;
    let (_d, store, mut state, root) = fixture();
    let draft = PromptDraft::new(
        "Local template",
        "{{topic}}\n\\{{literal}} {{ clipboard }}",
        Some("Plain text description".into()),
        Some("Research".into()),
        Some("/Example".into()),
    )
    .unwrap();
    let id = state.prompts.create(draft.clone(), 1234).unwrap();
    state.prompts.pin(id, true, 1250).unwrap();
    state.prompts.copy_into_empty_draft(id, "").unwrap();
    store.save(&state).unwrap();
    let stored = fs::read(store.path()).unwrap();
    let out = root.join("botark-prompts.json");
    let preview = PromptExportReview::prepare(&state.prompts, &out).unwrap();
    assert_eq!(preview.summary().destination, out);
    assert_eq!(preview.summary().template_count, 1);
    assert_eq!(preview.summary().approval_sha256.len(), 64);
    assert_eq!(preview.summary().library_sha256.len(), 64);
    assert!(!out.exists(), "review must never write destination");
    let digest = preview.summary().approval_sha256.clone();
    let expected = preview.summary().bytes;
    let content_sha = preview.summary().export_sha256.clone();
    preview.confirm(&state.prompts, &digest).unwrap();
    let bytes = fs::read(&out).unwrap();
    assert_eq!(bytes.len(), expected);
    let sha: String = ring::digest::digest(&ring::digest::SHA256, &bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(sha, content_sha);
    assert_eq!(
        fs::metadata(&out).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let doc: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        doc,
        json!({"version":1,"templates":[{
            "id":id,"title":draft.title,"body":draft.body,"description":draft.description,
            "category":draft.category,"trigger":draft.trigger,"pinned":true,"usageCount":1,
            "createdAt":1234,"updatedAt":1250
        }]})
    );
    assert_eq!(fs::read(store.path()).unwrap(), stored);
    assert!(PromptExportReview::prepare(&state.prompts, &out).is_err());
    assert!(
        PromptImportReview::prepare(&state.prompts, &out).is_err(),
        "must not overwrite existing source ID/title/trigger"
    );

    let (_fresh, target_store, mut target, _root) = fixture();
    let baseline = fs::read(target_store.path()).unwrap();
    let import = PromptImportReview::prepare(&target.prompts, &out).unwrap();
    assert_eq!(import.summary().source_sha256, content_sha);
    assert_eq!(import.summary().existing_count, 0);
    assert_eq!(import.summary().additions, 1);
    assert_eq!(import.summary().skipped, 0);
    assert_eq!(import.drafts(), std::slice::from_ref(&draft));
    assert!(target.prompts.is_empty());
    assert_eq!(fs::read(target_store.path()).unwrap(), baseline);
    let review_sha = import.summary().approval_sha256.clone();
    assert_eq!(
        import
            .confirm(&target_store, &mut target, &review_sha, 9999)
            .unwrap(),
        1
    );
    let imported = target.prompts.search("").unwrap()[0];
    assert_ne!(imported.id, id);
    assert_eq!(imported.draft, draft);
    assert!(!imported.pinned);
    assert_eq!(imported.usage_count, 0);
    assert_eq!(imported.created_at_ms, 9999);
    assert_eq!(imported.updated_at_ms, 9999);
    let reloaded = target_store.load().unwrap();
    assert_eq!(target.prompts, reloaded.prompts);
    assert_eq!(
        fs::read(&out).unwrap(),
        bytes,
        "import is read-only for source"
    );
}

#[test]
fn upstream_legacy_array_and_content_alias_are_accepted_only_as_new_drafts() {
    let (_d, store, mut state, root) = fixture();
    let src = root.join("legacy.json");
    write(
        &src,
        json!([
            {"id":"starter-plan","title":" Plan ","content":"{{date}} plan","trigger":"/PLAN","pinned":true,"builtIn":true,"usageCount":50,"createdAt":1,"updatedAt":2},
            {"title":"Second","body":"line1\nline2","description":" optional ","category":" work "}
        ]),
    );
    let review = PromptImportReview::prepare(&state.prompts, &src).unwrap();
    assert_eq!(review.drafts()[0].title, "Plan");
    assert_eq!(review.drafts()[0].trigger.as_deref(), Some("plan"));
    assert_eq!(review.drafts()[1].body, "line1\nline2");
    assert_eq!(review.drafts()[1].description.as_deref(), Some("optional"));
    assert_eq!(review.drafts()[1].category.as_deref(), Some("work"));
    let approved = review.summary().approval_sha256.clone();
    assert_eq!(
        review.confirm(&store, &mut state, &approved, 77).unwrap(),
        2
    );
    assert_eq!(state.prompts.search("").unwrap().len(), 2);
    assert!(
        state
            .prompts
            .search("")
            .unwrap()
            .iter()
            .all(|t| !t.pinned && t.usage_count == 0 && t.created_at_ms == 77)
    );
}

#[test]
fn invalid_inputs_and_conflicts_are_rejected_as_whole_files() {
    let (_d, store, mut state, root) = fixture();
    let old = state
        .prompts
        .create(
            PromptDraft::new(
                "Existing",
                "private existing body",
                None,
                None,
                Some("used".into()),
            )
            .unwrap(),
            1,
        )
        .unwrap();
    store.save(&state).unwrap();
    let baseline = fs::read(store.path()).unwrap();
    let src = root.join("input.json");
    for value in [
        json!({"version":2,"templates":[incoming("x","a","b","x")]}),
        json!({"version":1,"templates":[]}),
        json!([incoming("x", "New", "b", "used")]),
        json!([incoming("x", " EXISTING ", "b", "unused")]),
        json!([incoming(&old.to_string(), "Different", "b", "unused")]),
        json!([
            incoming("x", "First", "b", "first"),
            incoming("x", "Second", "b", "second")
        ]),
        json!([
            incoming("x", "First", "b", "first"),
            incoming("y", "FIRST", "different", "second")
        ]),
        json!([
            incoming("x", "First", "b", "/same"),
            incoming("y", "Second", "b", "SAME")
        ]),
        json!([{"id":"\u{202e}bad","title":"title","body":"body"}]),
        json!([{"id":"id","title":"title","body":"body","content":"different"}]),
        json!([{"id":"id","title":"title","body":"body","pinned":"yes"}]),
        json!([{"id":"id","title":"title","body":"body","usageCount":-1}]),
        json!([{"id":"id","title":"title","body":"body","usageCount":9007199254740992u64}]),
        json!([{"id":"id","title":"title","body":"\0"}]),
        json!([{"id":"id","title":"title","body":"x".repeat(16*1024+1)}]),
        json!([{"id":"id","title":"title","body":"body","unknown":"data"}]),
        json!(
            (0..200)
                .map(|n| incoming(
                    &format!("id-{n}"),
                    &format!("Title {n}"),
                    "body",
                    &format!("alias-{n}")
                ))
                .collect::<Vec<_>>()
        ),
    ] {
        write(&src, value);
        assert!(PromptImportReview::prepare(&state.prompts, &src).is_err());
        assert_eq!(fs::read(store.path()).unwrap(), baseline);
        assert_eq!(state.prompts.search("").unwrap().len(), 1);
    }
    for raw in [
        br#"{"version":1,"version":1,"templates":[]}"#.as_slice(),
        br#"[{"id":"x","title":"first","title":"second","body":"body"}]"#,
        br#"[{"id":"x","title":"first","body":"body"}] true"#,
        &[0xff, 0xfe],
    ] {
        fs::write(&src, raw).unwrap();
        assert!(PromptImportReview::prepare(&state.prompts, &src).is_err());
    }
    write(
        &src,
        json!(
            (0..201)
                .map(|n| incoming(
                    &format!("id-{n}"),
                    &format!("Title {n}"),
                    "body",
                    &format!("alias-{n}")
                ))
                .collect::<Vec<_>>()
        ),
    );
    assert!(matches!(
        PromptImportReview::prepare(&PromptLibrary::default(), &src),
        Err(Error::Limit)
    ));
    fs::write(&src, vec![b' '; MAX_PROMPT_JSON_BYTES + 1]).unwrap();
    assert!(matches!(
        PromptImportReview::prepare(&state.prompts, &src),
        Err(Error::Limit)
    ));
    let bad_variables = (0..21).map(|n| format!("{{{{v{n}}}}}")).collect::<String>();
    write(
        &src,
        json!([incoming("x", "variables", &bad_variables, "variables")]),
    );
    assert!(matches!(
        PromptImportReview::prepare(&state.prompts, &src),
        Err(Error::Limit)
    ));
    let good_variables = (0..20).map(|n| format!("{{{{v{n}}}}}")).collect::<String>()
        + "{{date}}{{bot}}{{clipboard}}{{cursor}}\\{{escape}}{{broken{{v0}}";
    write(
        &src,
        json!([incoming("x", "variables", &good_variables, "variables")]),
    );
    assert!(PromptImportReview::prepare(&state.prompts, &src).is_ok());
    assert_eq!(fs::read(store.path()).unwrap(), baseline);
}

#[test]
fn stale_source_library_wrong_digest_and_store_failure_do_not_mutate() {
    let (_d, store, mut state, root) = fixture();
    let src = root.join("import.json");
    let doc = json!([incoming("one", "New prompt", "plain body", "new")]);
    write(&src, doc.clone());
    let baseline = fs::read(store.path()).unwrap();
    let review = PromptImportReview::prepare(&state.prompts, &src).unwrap();
    assert!(review.confirm(&store, &mut state, "bad", 10).is_err());
    assert!(state.prompts.is_empty());
    assert_eq!(fs::read(store.path()).unwrap(), baseline);
    let review = PromptImportReview::prepare(&state.prompts, &src).unwrap();
    let digest = review.summary().approval_sha256.clone();
    write(
        &src,
        json!([incoming("two", "Changed", "different", "changed")]),
    );
    assert!(matches!(
        review.confirm(&store, &mut state, &digest, 10),
        Err(Error::Conflict)
    ));
    assert_eq!(fs::read(store.path()).unwrap(), baseline);
    assert!(state.prompts.is_empty());
    write(&src, doc);
    let review = PromptImportReview::prepare(&state.prompts, &src).unwrap();
    let digest = review.summary().approval_sha256.clone();
    state
        .prompts
        .create(
            PromptDraft::new("Other local", "local", None, None, None).unwrap(),
            5,
        )
        .unwrap();
    assert!(matches!(
        review.confirm(&store, &mut state, &digest, 10),
        Err(Error::Conflict)
    ));
    assert_eq!(state.prompts.search("").unwrap().len(), 1);
    assert_eq!(fs::read(store.path()).unwrap(), baseline);
    let review = PromptImportReview::prepare(&state.prompts, &src).unwrap();
    let digest = review.summary().approval_sha256.clone();
    let unlocked = Store::new(root.join("unlocked.json"));
    let before = state.prompts.clone();
    assert!(review.confirm(&unlocked, &mut state, &digest, 10).is_err());
    assert_eq!(state.prompts, before);
    assert!(!unlocked.path().exists());
}

#[cfg(target_os = "linux")]
#[test]
fn exclusive_output_and_pinned_paths_reject_stale_targets_or_symlinks() {
    use std::os::unix::fs::symlink;
    let (_d, _store, state, root) = fixture();
    let src = root.join("input.json");
    write(
        &src,
        json!([incoming("x", "New prompt", "body", "example")]),
    );
    let link = root.join("link.json");
    symlink(&src, &link).unwrap();
    assert!(PromptImportReview::prepare(&state.prompts, &link).is_err());
    let outside = root.join("outside");
    fs::create_dir(&outside).unwrap();
    let ancestor = root.join("ancestor");
    symlink(&outside, &ancestor).unwrap();
    write(
        &outside.join("input.json"),
        json!([incoming("x", "New prompt", "body", "example")]),
    );
    assert!(PromptImportReview::prepare(&state.prompts, &ancestor.join("input.json")).is_err());
    assert!(PromptImportReview::prepare(&state.prompts, Path::new("input.json")).is_err());
    let out = root.join("export.json");
    let preview = PromptExportReview::prepare(&state.prompts, &out).unwrap();
    assert!(preview.confirm(&state.prompts, "wrong").is_err());
    assert!(!out.exists());
    let preview = PromptExportReview::prepare(&state.prompts, &out).unwrap();
    let digest = preview.summary().approval_sha256.clone();
    fs::write(&out, b"existing marker").unwrap();
    assert!(preview.confirm(&state.prompts, &digest).is_err());
    assert_eq!(fs::read(&out).unwrap(), b"existing marker");
    let stale = root.join("stale.json");
    let preview = PromptExportReview::prepare(&state.prompts, &stale).unwrap();
    let digest = preview.summary().approval_sha256.clone();
    let mut changed: PromptLibrary = state.prompts.clone();
    changed
        .create(
            PromptDraft::new("Other", "text", None, None, None).unwrap(),
            10,
        )
        .unwrap();
    assert!(matches!(
        preview.confirm(&changed, &digest),
        Err(Error::Conflict)
    ));
    assert!(!stale.exists());
    let parent = root.join("original");
    fs::create_dir(&parent).unwrap();
    let dest = parent.join("export.json");
    let preview = PromptExportReview::prepare(&state.prompts, &dest).unwrap();
    let digest = preview.summary().approval_sha256.clone();
    let moved = root.join("moved");
    fs::rename(&parent, &moved).unwrap();
    fs::create_dir(&parent).unwrap();
    assert!(matches!(
        preview.confirm(&state.prompts, &digest),
        Err(Error::Conflict)
    ));
    assert!(!dest.exists());
    assert!(!moved.join("export.json").exists());
}
