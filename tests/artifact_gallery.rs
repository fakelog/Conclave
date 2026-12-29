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

#[test]
fn author_choices_exact_local_identity_visibility_and_history() {
    use conclave::{
        Credentials, Store,
        account_lifecycle::{LifecycleReview, LifecycleState},
    };
    use std::collections::BTreeSet;
    let mut data = Snapshot::default();
    let a = add(&mut data, "Same");
    let b = add(&mut data, "Same");
    // Two direct local IDs may describe the same remote route. The gallery
    // is local, so they remain distinct rather than inferred aliases.
    for account in data.accounts.iter_mut() {
        account.remote_profile = Some("same-profile".into());
        account.remote_room = Some("same-room".into());
    }
    let former = add(&mut data, "Same");
    let current = add(&mut data, "Current");
    let archived = add(&mut data, "Archived author");
    let saved = Account::new(
        "Saved author",
        Provider::OpenAiCompatible,
        Provider::OpenAiCompatible.default_url(),
        "fixture",
    )
    .unwrap();
    let saved_id = saved.id;
    data.add_account(saved).unwrap();
    let saved_row = message("[FINAL] Saved session artifact", None);
    let saved_message = saved_row.id;
    data.append(saved_id, saved_row).unwrap();
    data.create_local_session(saved_id, "Other").unwrap();
    let mut ids = Vec::new();
    for (id, label) in [
        (a, "A"),
        (b, "B"),
        (former, "Retained private"),
        (archived, "Archive retained"),
    ] {
        let row = message(&format!("[FINAL] {label} artifact"), None);
        ids.push(row.id);
        data.append(id, row).unwrap();
    }
    let (a_row, b_row, private, archived_row) = (ids[0], ids[1], ids[2], ids[3]);
    let group = data
        .create_owned_room("Public group", vec![former, current], RoomMode::Manual)
        .unwrap();
    let public = message("[FINAL] Public former artifact", Some(former));
    let public_id = public.id;
    let unassigned = message("[FINAL] Unassigned public artifact", None);
    let unassigned_id = unassigned.id;
    data.rooms[0].messages.extend([public, unassigned]);
    let mut removed = message("[FINAL] Deleted artifact", None);
    removed.remote_id = Some("removed-row".into());
    let removed_id = removed.id;
    data.append(a, removed).unwrap();
    let mut json = serde_json::to_value(&data).unwrap();
    json["dot_tombstones"] = serde_json::json!({"rows":[{
        "scope":{"account":a,"profile":"same-profile","room":"same-room","workspace":null},
        "remote_id":"removed-row","deleted_at_ms":1
    }]});
    data = serde_json::from_value(json).unwrap();
    data.validate().unwrap();
    let temp = tempfile::tempdir().unwrap();
    let store = Store::new(temp.path().join("workspace.json"))
        .lock()
        .unwrap();
    store.save(&data).unwrap();
    let credentials = Credentials::default();
    let busy = BTreeSet::new();
    let review = LifecycleReview::prepare(
        &data,
        &credentials,
        archived,
        LifecycleState::Archived,
        &busy,
    )
    .unwrap();
    let review_id = review.id();
    store
        .confirm_account_lifecycle(&mut data, &credentials, review, review_id, &busy)
        .unwrap();
    let gallery = artifact_gallery::collect(&data);
    let lookup = |id| {
        gallery
            .items
            .iter()
            .find(|item| item.key.message == id)
            .unwrap()
    };
    assert_eq!(lookup(a_row).author_id(), Some(a));
    assert_eq!(lookup(b_row).author_id(), Some(b));
    assert_eq!(lookup(public_id).author_id(), Some(former));
    assert_eq!(lookup(archived_row).author_id(), Some(archived));
    assert_eq!(lookup(unassigned_id).author_id(), None);
    assert!(lookup(unassigned_id).matches_author(None));
    assert!(!lookup(unassigned_id).matches_author(Some(former)));
    assert!(
        gallery
            .items
            .iter()
            .all(|item| ![private, saved_message, removed_id].contains(&item.key.message))
    );
    let selected: Vec<_> = gallery
        .items
        .iter()
        .filter(|item| item.matches_author(Some(a)) && item.matches(Some(Kind::Final), "artifact"))
        .map(|item| item.key.message)
        .collect();
    assert_eq!(selected, vec![a_row]);
    let authors = gallery.authors();
    assert_eq!(authors.len(), 4);
    for id in [a, b, former] {
        assert!(authors.contains(&(id, format!("Same · local ID {id}"))));
    }
    assert!(authors.contains(&(archived, "Archived author".into())));
    // A historical group author remains exact after leaving; the current
    // direct history becomes legitimately visible under existing ownership.
    data.remove_owned_member(group, former).unwrap();
    let historical = artifact_gallery::collect(&data);
    assert_eq!(
        historical
            .items
            .iter()
            .find(|item| item.key.message == public_id)
            .unwrap()
            .author_id(),
        Some(former)
    );
    assert!(
        historical
            .items
            .iter()
            .any(|item| item.key.message == private && item.author_id() == Some(former))
    );
    // A malformed duplicate local account ID cannot become a filter choice.
    data.accounts.push(data.account(a).unwrap().clone());
    let malformed = artifact_gallery::collect(&data);
    assert!(malformed.items.iter().any(|item| item.key.message == a_row));
    assert!(
        malformed
            .items
            .iter()
            .filter(|item| item.key.message == a_row)
            .all(|item| item.author_id().is_none())
    );
    assert!(malformed.authors().iter().all(|(id, _)| *id != a));
}

#[test]
fn malformed_public_provenance_does_not_guess_an_author() {
    use conclave::room_projected_provenance::ProjectionProvenance;
    let mut data = Snapshot::default();
    let a = add(&mut data, "Origin");
    let b = add(&mut data, "Other");
    for (i, account) in data.accounts.iter_mut().enumerate() {
        account.remote_profile = Some(format!("author-profile-{i}"));
        account.remote_room = Some(format!("author-room-{i}"));
    }
    let group = data
        .create_owned_room("Public", vec![a, b], RoomMode::Manual)
        .unwrap();
    let mut canonical = message("Example\n```rust\nfn main() {}\n```", None);
    canonical.remote_id = Some("author-reply".into());
    let epoch = data.rooms[0].member_epoch(a).unwrap();
    canonical.created_at_ms = epoch.joined_at_ms + 1;
    let stamp = ProjectionProvenance::new(data.account(a).unwrap(), epoch, &canonical).unwrap();
    let mut public = canonical.clone();
    public.id = Id::new_v4();
    public.member = Some(a);
    let row = public.id;
    data.append(a, canonical).unwrap();
    data.rooms[0].projection_provenance.insert(row, stamp);
    data.rooms[0].messages.push(public);
    data.validate().unwrap();
    let current = artifact_gallery::collect(&data);
    assert_eq!(current.items[0].author_id(), Some(a));
    // This malformed row cannot attribute an author while preserving the
    // previous visible gallery behavior. Never infer b from mismatched stamp.
    data.rooms[0]
        .projection_provenance
        .get_mut(&row)
        .unwrap()
        .member = b;
    assert!(data.validate().is_err());
    let malformed = artifact_gallery::collect(&data);
    let item = malformed
        .items
        .iter()
        .find(|item| item.key.source == Source::Group(group) && item.key.message == row)
        .unwrap();
    assert_eq!(item.author, "Origin");
    assert_eq!(item.author_id(), None);
    assert!(item.matches_author(None));
    assert!(!item.matches_author(Some(a)) && !item.matches_author(Some(b)));
    assert!(malformed.authors().is_empty());
}
