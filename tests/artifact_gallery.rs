use conclave::{
    Account, Delivery, Id, Message, Provider, Role, RoomMode, Snapshot,
    artifact_gallery::{self, Kind, MAX_ARTIFACTS, Source},
};
fn add(data: &mut Snapshot, name: &str) -> Id {
    let account = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    let id = account.id;
    data.add_account(account).unwrap();
    id
}
fn message(text: &str, member: Option<Id>) -> Message {
    Message::new(Role::Assistant, text.into(), member, Delivery::Accepted).unwrap()
}
#[test]
fn current_visible_owner_final_report_code_and_typed_metadata_only() {
    let mut data = Snapshot::default();
    let direct = add(&mut data, "Direct");
    let member = add(&mut data, "Grouped");
    let private = message("[FINAL] PRIVATE RETAINED", None);
    let private_id = private.id;
    data.append(member, private).unwrap();
    let room = data
        .create_owned_room("Group", vec![member], RoomMode::Manual)
        .unwrap();
    let group_message = message("[FINAL] Shared result", Some(member));
    let group_id = group_message.id;
    data.rooms[0].messages.push(group_message);
    let mut direct_message = message(
        &format!(
            "# Local report\n{}\n\n```rust\nfn main() {{}}\n```",
            "Detailed analysis ".repeat(15)
        ),
        None,
    );
    direct_message.remote_id = Some("message-fixture".into());
    direct_message
        .dot_attachments
        .push(conclave::dot::RemoteAttachment {
            attachment_id: Some("att-safe".into()),
            file_id: None,
            name: Some("report.pdf".into()),
            mime_type: Some("application/pdf".into()),
        });
    direct_message
        .dot_attachments
        .push(conclave::dot::RemoteAttachment {
            attachment_id: Some("att-image".into()),
            file_id: None,
            name: Some("diagram.png".into()),
            mime_type: Some("image/png".into()),
        });
    let direct_id = direct_message.id;
    data.append(direct, direct_message).unwrap();
    let fake = Message::new(
        Role::User,
        "[FINAL] User text with ```".into(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    let fake_id = fake.id;
    data.append(direct, fake).unwrap();
    let gallery = artifact_gallery::collect(&data);
    assert_eq!(gallery.items.len(), 5);
    assert!(
        gallery
            .items
            .iter()
            .all(|item| item.key.message != private_id && item.key.message != fake_id)
    );
    for (source, id, kind) in [
        (Source::Direct(direct), direct_id, Kind::Report),
        (Source::Direct(direct), direct_id, Kind::Code),
        (Source::Group(room), group_id, Kind::Final),
        (Source::Direct(direct), direct_id, Kind::File),
        (Source::Direct(direct), direct_id, Kind::Image),
    ] {
        let item = gallery
            .items
            .iter()
            .find(|item| {
                item.key.source == source && item.key.message == id && item.key.kind == kind
            })
            .unwrap();
        assert_eq!(artifact_gallery::resolve(&data, &item.key).unwrap().id, id);
    }
    let direct_key = gallery
        .items
        .iter()
        .find(|item| item.key.source == Source::Direct(direct))
        .unwrap()
        .key
        .clone();
    let group_key = gallery
        .items
        .iter()
        .find(|item| item.key.source == Source::Group(room))
        .unwrap()
        .key
        .clone();
    data.add_owned_member(room, direct).unwrap();
    assert!(artifact_gallery::resolve(&data, &direct_key).is_none());
    assert!(artifact_gallery::resolve(&data, &group_key).is_none());
    let gallery = artifact_gallery::collect(&data);
    assert!(
        gallery
            .items
            .iter()
            .all(|item| item.key.message != direct_id && item.key.message != private_id)
    );
    data.remove_owned_member(room, direct).unwrap();
    let gallery = artifact_gallery::collect(&data);
    assert!(
        gallery
            .items
            .iter()
            .any(|item| item.key.message == direct_id)
    );
    let key = gallery
        .items
        .iter()
        .find(|item| item.key.message == group_id)
        .unwrap()
        .key
        .clone();
    data.rooms[0].messages[0].text.push_str(" changed");
    assert!(artifact_gallery::resolve(&data, &key).is_none());
}
#[test]
fn bounded_top_results_recent_first_and_filter() {
    let mut data = Snapshot::default();
    let direct = add(&mut data, "Name");
    assert!(artifact_gallery::collect(&data).items.is_empty());
    for n in 0..120 {
        let mut m = message(&format!("[FINAL] Artifact {n}"), None);
        m.created_at_ms = n;
        data.append(direct, m).unwrap();
    }
    let g = artifact_gallery::collect(&data);
    assert!(g.partial);
    assert_eq!(g.items.len(), MAX_ARTIFACTS);
    assert_eq!(g.items[0].created_at_ms, 119);
    assert_eq!(g.items.last().unwrap().created_at_ms, 20);
    assert!(g.items[0].matches(Some(Kind::Final), "name 119"));
    assert!(!g.items[0].matches(Some(Kind::Code), "name 119"));
    assert!(!g.items[0].matches(None, &"x".repeat(513)));
}
