#![cfg(target_os = "linux")]
use conclave::{
    Account, Delivery, Message, Provider, Role, RoomMode, Snapshot, Store,
    export_html::TranscriptTarget, export_json::JsonExportReview,
};
use serde_json::Value;
use std::{
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Command, Output},
};

fn account(state: &mut Snapshot, name: &str, suffix: &str) -> conclave::Id {
    let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    a.remote_profile = Some(format!("private-profile-{suffix}"));
    a.remote_room = Some(format!("private-room-{suffix}"));
    let id = a.id;
    state.add_account(a).unwrap();
    id
}
fn fixture() -> (Snapshot, conclave::Id, conclave::Id, conclave::Id) {
    let mut state = Snapshot::default();
    let direct = account(&mut state, "Direct bot", "direct");
    let member = account(&mut state, "Group bot", "member");
    let mut text = Message::new(
        Role::User,
        "Visible JSON text: https://example.invalid ordinary text\nUnicode: Привет".into(),
        None,
        Delivery::Unknown,
    )
    .unwrap();
    text.created_at_ms = 1_700_000_000_123;
    state.append(direct, text).unwrap();
    let mut reply = Message::new(
        Role::Assistant,
        "[FINAL] Visible final answer".into(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    reply.created_at_ms = 0;
    reply.remote_id = Some("private-message-id".into());
    reply.dot_attachments.push(conclave::dot::RemoteAttachment {
        attachment_id: Some("private-attachment-id".into()),
        file_id: Some("private-file-id".into()),
        name: Some("report.pdf".into()),
        mime_type: Some("application/pdf".into()),
    });
    state.append(direct, reply).unwrap();
    state
        .append(
            member,
            Message::new(
                Role::Assistant,
                "PRIVATE DM only".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
    let group = state
        .create_owned_room("Group fixture", vec![member], RoomMode::Manual)
        .unwrap();
    state
        .rooms
        .iter_mut()
        .find(|r| r.id == group)
        .unwrap()
        .messages
        .push(
            Message::new(
                Role::Assistant,
                "GROUP visible text".into(),
                Some(member),
                Delivery::Accepted,
            )
            .unwrap(),
        );
    state.validate().unwrap();
    (state, direct, member, group)
}
#[test]
fn whole_v2_direct_and_group_literal_bytes_remain_exact() {
    let (mut state, direct, _, group) = fixture();
    state
        .rooms
        .iter_mut()
        .find(|room| room.id == group)
        .unwrap()
        .messages[0]
        .created_at_ms = 1_700_000_000_123;
    let dir = tempfile::tempdir().unwrap();
    let timestamp = 1_700_000_000_001;
    let direct_json = JsonExportReview::prepare_at(
        &state,
        TranscriptTarget::DirectAccount(direct),
        &dir.path().join("direct.json"),
        timestamp,
    )
    .unwrap();
    assert_eq!(
        direct_json.json(),
        r#"{
  "schemaVersion": 2,
  "kind": "bot",
  "title": "Direct bot (Dot)",
  "exportedAt": "2023-11-14T22:13:20.001Z",
  "platform": {
    "id": "dot",
    "name": "Dot"
  },
  "participants": [
    {
      "name": "Me",
      "role": "user"
    },
    {
      "name": "Direct bot",
      "role": "bot",
      "platform": "Dot"
    }
  ],
  "messages": [
    {
      "sender": "Me",
      "role": "user",
      "timestamp": "2023-11-14T22:13:20.123Z",
      "text": "Visible JSON text: https://example.invalid ordinary text\nUnicode: Привет",
      "delivery": "unknown"
    },
    {
      "sender": "Direct bot",
      "role": "assistant",
      "text": "[FINAL] Visible final answer",
      "delivery": "accepted",
      "attachments": [
        {
          "kind": "file",
          "name": "report.pdf",
          "mimeType": "application/pdf"
        }
      ],
      "final": true
    }
  ]
}
"#
    );
    let group_json = JsonExportReview::prepare_at(
        &state,
        TranscriptTarget::Group(group),
        &dir.path().join("group.json"),
        timestamp,
    )
    .unwrap();
    assert_eq!(
        group_json.json(),
        r#"{
  "schemaVersion": 2,
  "kind": "room",
  "title": "Group fixture",
  "exportedAt": "2023-11-14T22:13:20.001Z",
  "participants": [
    {
      "name": "Me",
      "role": "user"
    },
    {
      "name": "Group bot",
      "role": "bot",
      "platform": "Dot"
    }
  ],
  "messages": [
    {
      "sender": "Group bot",
      "role": "assistant",
      "timestamp": "2023-11-14T22:13:20.123Z",
      "text": "GROUP visible text",
      "delivery": "accepted"
    }
  ]
}
"#
    );
    assert!(!dir.path().join("direct.json").exists() && !dir.path().join("group.json").exists());
}

#[test]
fn exact_v2_document_and_private_exclusive_output() {
    let (state, direct, member, group) = fixture();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("direct.json");
    let target = TranscriptTarget::DirectAccount(direct);
    let time = 1_700_000_000_001;
    let review = JsonExportReview::prepare_at(&state, target, &path, time).unwrap();
    let doc: Value = serde_json::from_str(review.json()).unwrap();
    assert_eq!(doc["schemaVersion"], 2);
    assert_eq!(doc["kind"], "bot");
    assert_eq!(doc["title"], "Direct bot (Dot)");
    assert_eq!(doc["exportedAt"], "2023-11-14T22:13:20.001Z");
    assert_eq!(doc["platform"]["id"], "dot");
    assert_eq!(doc["participants"][0]["name"], "Me");
    assert_eq!(doc["messages"][0]["timestamp"], "2023-11-14T22:13:20.123Z");
    assert_eq!(doc["messages"][0]["text"], state.messages(direct)[0].text);
    assert_eq!(doc["messages"][0]["delivery"], "unknown");
    assert_eq!(doc["messages"][1]["sender"], "Direct bot");
    assert_eq!(doc["messages"][1]["delivery"], "accepted");
    assert_eq!(doc["messages"][1]["final"], true);
    assert_eq!(doc["messages"][1]["text"], "[FINAL] Visible final answer");
    assert!(doc["messages"][1].get("timestamp").is_none());
    assert_eq!(
        doc["messages"][1]["attachments"][0],
        serde_json::json!({"kind":"file","name":"report.pdf","mimeType":"application/pdf"})
    );
    for forbidden in [
        "private-profile",
        "private-room",
        "private-message-id",
        "private-attachment-id",
        "private-file-id",
        "PRIVATE DM",
        "GROUP visible text",
        "base_url",
        "remote_id",
        "remote_profile",
        "remote_room",
        "sha256",
    ] {
        assert!(!review.json().contains(forbidden), "{forbidden}");
    }
    assert!(!review.json().contains(&direct.to_string()));
    assert!(!path.exists());
    assert!(review.save(&state, "wrong").is_err());
    assert!(!path.exists());
    let mut changed = state.clone();
    changed.account_mut(direct).unwrap().remote_room = Some("changed-route".into());
    assert!(
        review
            .save(&changed, &review.summary().approval_sha256)
            .is_err()
    );
    let mut changed = state.clone();
    changed.conversations.get_mut(&direct).unwrap().messages[0]
        .text
        .push_str(" changed");
    assert!(
        review
            .save(&changed, &review.summary().approval_sha256)
            .is_err()
    );
    assert!(!path.exists());
    review
        .save(&state, &review.summary().approval_sha256)
        .unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), review.json());
    assert_eq!(
        std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert!(
        review
            .save(&state, &review.summary().approval_sha256)
            .is_err()
    );
    assert!(
        JsonExportReview::prepare_at(
            &state,
            TranscriptTarget::DirectAccount(member),
            &dir.path().join("member.json"),
            time
        )
        .is_err()
    );
    let group_path = dir.path().join("group.json");
    let group_review =
        JsonExportReview::prepare_at(&state, TranscriptTarget::Group(group), &group_path, time)
            .unwrap();
    let doc: Value = serde_json::from_str(group_review.json()).unwrap();
    assert_eq!(doc["kind"], "room");
    assert!(doc.get("platform").is_none());
    assert_eq!(doc["title"], "Group fixture");
    assert_eq!(doc["participants"][1]["name"], "Group bot");
    assert_eq!(doc["messages"][0]["sender"], "Group bot");
    assert_eq!(doc["messages"][0]["text"], "GROUP visible text");
    assert!(
        !group_review.json().contains("PRIVATE DM")
            && !group_review.json().contains("Visible JSON text")
    );
    let mut changed = state.clone();
    changed.remove_owned_member(group, member).unwrap();
    assert!(
        group_review
            .save(&changed, &group_review.summary().approval_sha256)
            .is_err()
    );
    group_review
        .save(&state, &group_review.summary().approval_sha256)
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(&group_path).unwrap(),
        group_review.json()
    );
}
#[test]
fn destination_and_parent_replacement_fail_closed() {
    let (state, id, _, _) = fixture();
    let dir = tempfile::tempdir().unwrap();
    let parent = dir.path().join("parent");
    std::fs::create_dir(&parent).unwrap();
    let path = parent.join("review.json");
    let target = TranscriptTarget::DirectAccount(id);
    for invalid in ["relative.json", "/tmp/unsupported.md", "/tmp/../tmp/a.json"] {
        assert!(JsonExportReview::prepare_at(&state, target, Path::new(invalid), 1).is_err());
    }
    let review = JsonExportReview::prepare(&state, target, &path).unwrap();
    std::fs::rename(&parent, dir.path().join("old")).unwrap();
    std::fs::create_dir(&parent).unwrap();
    assert!(
        review
            .save(&state, &review.summary().approval_sha256)
            .is_err()
    );
    assert!(!path.exists());
    let alias = dir.path().join("alias");
    std::os::unix::fs::symlink(&parent, &alias).unwrap();
    assert!(JsonExportReview::prepare(&state, target, &alias.join("review.json")).is_err());
}
fn cli(workspace: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_conclavectl"))
        .env_clear()
        .env("CONCLAVE_DATA_PATH", workspace)
        .args(args)
        .output()
        .unwrap()
}
#[test]
fn cli_preview_and_exact_timestamp_sha_confirmation() {
    let (state, direct, member, group) = fixture();
    let dir = tempfile::tempdir().unwrap();
    let workspace = dir.path().join("workspace.json");
    let store = Store::new(workspace.clone()).lock().unwrap();
    store.save(&state).unwrap();
    drop(store);
    let before = std::fs::read(&workspace).unwrap();
    for (kind, id, name) in [
        ("account", direct, "direct.json"),
        ("group", group, "group.json"),
    ] {
        let id = id.to_string();
        let path = dir.path().join(name);
        let path = path.to_str().unwrap();
        let out = cli(&workspace, &["transcript-json-preview", kind, &id, path]);
        assert!(out.status.success(), "{:?}", out);
        let summary: Value = serde_json::from_slice(&out.stdout).unwrap();
        let time = summary["exported_at_ms"].as_u64().unwrap().to_string();
        let sha = summary["approval_sha256"].as_str().unwrap();
        assert!(!Path::new(path).exists());
        assert!(
            !cli(
                &workspace,
                &["transcript-json-export", kind, &id, path, &time, "not-sha"]
            )
            .status
            .success()
        );
        assert!(
            !cli(
                &workspace,
                &["transcript-json-export", kind, &id, path, "0", sha]
            )
            .status
            .success()
        );
        assert!(!Path::new(path).exists());
        let out = cli(
            &workspace,
            &["transcript-json-export", kind, &id, path, &time, sha],
        );
        assert!(out.status.success(), "{:?}", out);
        let doc: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(doc["schemaVersion"], 2);
        assert!(
            std::fs::read_to_string(path)
                .unwrap()
                .contains(if kind == "account" {
                    "Visible JSON text"
                } else {
                    "GROUP visible text"
                })
        );
        assert!(
            !std::fs::read_to_string(path)
                .unwrap()
                .contains("PRIVATE DM only")
        );
        assert_eq!(
            std::fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(
            !cli(
                &workspace,
                &["transcript-json-export", kind, &id, path, &time, sha]
            )
            .status
            .success()
        );
    }
    assert!(
        !cli(
            &workspace,
            &[
                "transcript-json-preview",
                "account",
                &member.to_string(),
                dir.path().join("refused.json").to_str().unwrap()
            ]
        )
        .status
        .success()
    );
    assert_eq!(std::fs::read(&workspace).unwrap(), before);
}
