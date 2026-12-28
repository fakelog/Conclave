use super::*;
use crate::{Conversation, Message, Provider, Role, room::RoomMode};

fn dot(name: &str) -> Account {
    let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    a.remote_profile = Some(format!("profile-{name}"));
    a.remote_room = Some(format!("room-{name}"));
    a
}
fn user(text: &str, delivery: Delivery) -> Message {
    Message::new(Role::User, text.into(), None, delivery).unwrap()
}
fn fixture() -> (tempfile::TempDir, Store, Snapshot, Id, Id) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut s = Snapshot::default();
    let a = dot("a");
    let b = dot("b");
    let aid = a.id;
    let bid = b.id;
    s.add_account(a).unwrap();
    s.add_account(b).unwrap();
    store.save(&s).unwrap();
    (dir, store, s, aid, bid)
}
#[test]
fn per_target_view_keeps_receipts_and_never_calls_assistant_ack() {
    let (_dir, store, mut s, aid, bid) = fixture();
    for (text, delivery) in [
        ("queued", Delivery::Pending),
        ("sending", Delivery::Sending),
        ("unknown", Delivery::Unknown),
        ("failed", Delivery::Failed),
        ("cancelled", Delivery::Cancelled),
        ("old accepted without id", Delivery::Accepted),
    ] {
        s.append(aid, user(text, delivery)).unwrap();
    }
    let mut photo = user("photo", Delivery::Accepted);
    photo.remote_id = Some("photo-ack".into());
    photo.image = Some(ImageReceipt {
        sha256: "a".repeat(64),
        width: 2,
        height: 3,
        bytes: 123,
    });
    s.append(aid, photo.clone()).unwrap();
    let mut file = user("files", Delivery::Accepted);
    file.remote_id = Some("files-ack".into());
    let receipts = [crate::dot_upload::FileReceipt {
        name: "report.pdf".into(),
        mime_type: "application/pdf".into(),
        bytes: 456,
        sha256: "b".repeat(64),
        sanitized_image: None,
    }];
    file.dot_file_upload =
        Some(DotFileJournal::new(s.account(aid).unwrap(), &file.text, &receipts).unwrap());
    file.dot_attachments.push(RemoteAttachment {
        attachment_id: Some("attachment".into()),
        file_id: Some("file-id".into()),
        name: Some("report.pdf".into()),
        mime_type: Some("application/pdf".into()),
    });
    s.append(aid, file.clone()).unwrap();
    let mut reply = Message::new(
        Role::Assistant,
        "ACTUAL ASSISTANT".into(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    reply.remote_id = Some("real-reply".into());
    s.append(aid, reply).unwrap();
    let mut group = user("GROUP only", Delivery::Accepted);
    group.member = Some(aid);
    group.remote_id = Some("group-ack".into());
    s.append(aid, group).unwrap();
    s.append(bid, user("OTHER account", Delivery::Unknown))
        .unwrap();
    s.saved_sessions.insert(
        format!("{aid}:remote:old"),
        Conversation {
            account: aid,
            messages: vec![user("OLD ROOM", Delivery::Unknown)],
        },
    );
    store.save(&s).unwrap();
    let view = s.dot_outbox(aid, 0, MAX_OUTBOX_PAGE, true).unwrap();
    assert_eq!(view.total_records, 8);
    assert_eq!(view.assistant_rows_omitted, 1);
    assert_eq!(view.group_user_rows_omitted, 1);
    assert_eq!(
        view.records.iter().map(|r| r.state).collect::<Vec<_>>(),
        vec![
            OutboxState::Queued,
            OutboxState::Sending,
            OutboxState::Unknown,
            OutboxState::Failed,
            OutboxState::Cancelled,
            OutboxState::AcceptedWithoutRemoteId,
            OutboxState::AcceptedUser,
            OutboxState::AcceptedUser
        ]
    );
    assert_eq!(view.records[6].image, photo.image);
    assert_eq!(view.records[7].files, file.dot_file_upload);
    assert_eq!(view.records[7].observed_attachments, file.dot_attachments);
    let json = serde_json::to_string(&view).unwrap();
    for excluded in [
        "ACTUAL ASSISTANT",
        "GROUP only",
        "OTHER account",
        "OLD ROOM",
    ] {
        assert!(!json.contains(excluded));
    }
    let page = s.dot_outbox(aid, 0, 2, true).unwrap();
    assert_eq!(page.records.len(), 2);
    assert_eq!(page.next_offset, Some(2));
    assert_eq!(s.dot_outbox(aid, 8, 2, true).unwrap().records.len(), 0);
    assert!(s.dot_outbox(aid, 0, MAX_OUTBOX_PAGE + 1, true).is_err());
    let recovered = store.load().unwrap();
    assert_eq!(
        recovered.dot_outbox(aid, 1, 1, true).unwrap().records[0].state,
        OutboxState::Unknown
    );
}
#[test]
fn local_archive_preserves_unknown_and_file_evidence_across_restart() {
    let (_dir, store, mut s, aid, bid) = fixture();
    let mut file = user("reviewed but ambiguous", Delivery::Sending);
    file.dot_file_upload = Some(
        DotFileJournal::new(
            s.account(aid).unwrap(),
            &file.text,
            &[crate::dot_upload::FileReceipt {
                name: "safe.txt".into(),
                mime_type: "text/plain".into(),
                bytes: 5,
                sha256: "c".repeat(64),
                sanitized_image: None,
            }],
        )
        .unwrap(),
    );
    let mid = file.id;
    s.append(aid, file.clone()).unwrap();
    store.save(&s).unwrap();
    assert!(store.archive_dot_unknown(&mut s, aid, mid, true).is_err());
    let mut recovered = store.load().unwrap();
    assert!(
        store
            .archive_dot_unknown(&mut recovered, bid, mid, true)
            .is_err()
    );
    assert!(
        store
            .archive_dot_unknown(&mut recovered, aid, mid, false)
            .is_err()
    );
    let at = store
        .archive_dot_unknown(&mut recovered, aid, mid, true)
        .unwrap();
    let archived = store.load().unwrap();
    let m = &archived.messages(aid)[0];
    file.delivery = Delivery::Unknown;
    file.outbox_reviewed_at_ms = Some(at);
    assert_eq!(m, &file);
    assert_eq!(
        archived.dot_outbox(aid, 0, 10, true).unwrap().records[0].state,
        OutboxState::ArchivedUnknown
    );
    assert!(
        archived
            .dot_outbox(aid, 0, 10, false)
            .unwrap()
            .records
            .is_empty()
    );
    let durable = std::fs::read(store.path()).unwrap();
    assert_eq!(
        store
            .archive_dot_unknown(&mut recovered, aid, mid, true)
            .unwrap(),
        at
    );
    assert_eq!(std::fs::read(store.path()).unwrap(), durable);
    let mut tampered = archived;
    tampered.conversations.get_mut(&aid).unwrap().messages[0].delivery = Delivery::Accepted;
    assert!(tampered.validate().is_err());
}
#[test]
fn owner_and_provider_fences_and_old_schema() {
    let (_dir, store, mut s, aid, bid) = fixture();
    let m = user("unknown", Delivery::Unknown);
    let mid = m.id;
    s.append(aid, m.clone()).unwrap();
    let old = serde_json::to_value(&m).unwrap();
    assert!(old.get("outbox_reviewed_at_ms").is_none());
    assert_eq!(serde_json::from_value::<Message>(old).unwrap(), m);
    let rid = s
        .create_owned_room("group", vec![aid, bid], RoomMode::Manual)
        .unwrap();
    assert!(s.dot_outbox(aid, 0, 10, true).is_err());
    assert!(store.archive_dot_unknown(&mut s, aid, mid, true).is_err());
    s.remove_owned_member(rid, aid).unwrap();
    assert_eq!(s.dot_outbox(aid, 0, 10, true).unwrap().records.len(), 1);
    let hermes = Account::new(
        "other",
        Provider::Hermes,
        Provider::Hermes.default_url(),
        "hermes",
    )
    .unwrap();
    let hid = hermes.id;
    s.add_account(hermes).unwrap();
    assert!(s.dot_outbox(hid, 0, 10, true).is_err());
}
