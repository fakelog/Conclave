//! Exact selected group final exports, local inert fixtures only.
#![cfg(target_os = "linux")]
use conclave::{
    Account, Delivery, Error, Id, Message, Provider, Role, RoomMode, Snapshot,
    artifact_gallery::{self, FinalExportReview, Key, Kind},
};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::Path,
};
fn account(data: &mut Snapshot, name: &str) -> Id {
    let a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    let id = a.id;
    data.add_account(a).unwrap();
    id
}
fn assistant(text: &str, member: Option<Id>) -> Message {
    Message::new(Role::Assistant, text.into(), member, Delivery::Accepted).unwrap()
}
fn fixture() -> (Snapshot, Id, Id, Id, Id, Id) {
    let mut data = Snapshot::default();
    let grouped = account(&mut data, "Grouped member");
    let direct = account(&mut data, "Direct");
    data.append(grouped, assistant("[FINAL] PRIVATE RETAINED", None))
        .unwrap();
    let direct_id = data
        .append(direct, assistant("[FINAL] DIRECT FINAL", None))
        .unwrap();
    let group = data
        .create_owned_room("Local group", vec![grouped], RoomMode::Manual)
        .unwrap();
    let prior = assistant("[FINAL] EARLIER FINAL", Some(grouped));
    let prior_id = prior.id;
    let mut final_answer = assistant(
        "  [final]  \nExact selected final\nSecond line",
        Some(grouped),
    );
    final_answer.final_deliverable = true;
    let final_id = final_answer.id;
    let code = assistant(
        "EXTRA FOLLOWING MESSAGE\n```rust\nfn example() {}\n```",
        Some(grouped),
    );
    let code_id = code.id;
    data.rooms[0].messages.extend([prior, final_answer, code]);
    (data, direct_id, group, prior_id, final_id, code_id)
}
fn key(data: &Snapshot, id: Id, kind: Kind) -> Key {
    artifact_gallery::collect(data)
        .items
        .into_iter()
        .find(|row| row.key.message == id && row.key.kind == kind)
        .unwrap()
        .key
}
#[test]
fn exact_selected_historical_final_only_and_exclusive_file() {
    let (data, _, group, earlier, id, _) = fixture();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let path = root.join("final.md");
    let selected = key(&data, id, Kind::Final);
    let review = FinalExportReview::prepare(&data, &selected, &path).unwrap();
    let expected = "# Local group\n\nExact selected final\nSecond line\n";
    assert_eq!(review.markdown(), expected);
    assert_eq!(review.summary().group, group);
    assert_eq!(review.summary().message, id);
    assert_eq!(review.summary().destination, path);
    assert_eq!(review.summary().bytes, expected.len());
    for digest in [
        &review.summary().group_scope_sha256,
        &review.summary().message_sha256,
        &review.summary().markdown_sha256,
        &review.summary().approval_sha256,
    ] {
        assert_eq!(digest.len(), 64);
    }
    assert!(!path.exists());
    let digest = review.summary().approval_sha256.clone();
    review.confirm(&data, &selected, &digest).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), expected);
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert!(FinalExportReview::prepare(&data, &selected, &path).is_err());
    let earlier_key = key(&data, earlier, Kind::Final);
    let historical = root.join("historical.md");
    let review = FinalExportReview::prepare(&data, &earlier_key, &historical).unwrap();
    assert_eq!(review.markdown(), "# Local group\n\nEARLIER FINAL\n");
    let hash = review.summary().approval_sha256.clone();
    review.confirm(&data, &earlier_key, &hash).unwrap();
    assert_eq!(
        fs::read_to_string(historical).unwrap(),
        "# Local group\n\nEARLIER FINAL\n"
    );
}
#[test]
fn direct_nonfinal_failed_and_stale_group_final_fail_closed() {
    let (mut data, direct_id, group, earlier, id, code_id) = fixture();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let path = root.join("final.md");
    for k in [
        key(&data, direct_id, Kind::Final),
        key(&data, code_id, Kind::Code),
    ] {
        assert!(!artifact_gallery::can_export_group_final(&data, &k));
        assert!(FinalExportReview::prepare(&data, &k, &path).is_err());
    }
    let selected = key(&data, id, Kind::Final);
    let other = key(&data, earlier, Kind::Final);
    let review = FinalExportReview::prepare(&data, &selected, &path).unwrap();
    let digest = review.summary().approval_sha256.clone();
    assert!(matches!(
        review.confirm(&data, &other, &digest),
        Err(Error::Conflict)
    ));
    let review = FinalExportReview::prepare(&data, &selected, &path).unwrap();
    assert!(matches!(
        review.confirm(&data, &selected, "wrong"),
        Err(Error::Conflict)
    ));
    let review = FinalExportReview::prepare(&data, &selected, &path).unwrap();
    let digest = review.summary().approval_sha256.clone();
    data.rooms[0]
        .messages
        .iter_mut()
        .find(|m| m.id == id)
        .unwrap()
        .text
        .push_str(" changed");
    assert!(matches!(
        review.confirm(&data, &selected, &digest),
        Err(Error::Conflict)
    ));
    assert!(!artifact_gallery::can_export_group_final(&data, &selected));
    let selected = key(&data, id, Kind::Final);
    let review = FinalExportReview::prepare(&data, &selected, &path).unwrap();
    let digest = review.summary().approval_sha256.clone();
    let member = data.rooms[0].members[0];
    let another = account(&mut data, "Additional group member");
    data.add_owned_member(group, another).unwrap();
    data.remove_owned_member(group, member).unwrap();
    data.add_owned_member(group, member).unwrap();
    data.remove_owned_member(group, another).unwrap();
    assert_eq!(data.rooms[0].members, vec![member]);
    assert!(
        matches!(
            review.confirm(&data, &selected, &digest),
            Err(Error::Conflict)
        ),
        "same member list with new epoch must not resurrect review"
    );
    let selected = key(&data, id, Kind::Final);
    let review = FinalExportReview::prepare(&data, &selected, &path).unwrap();
    let digest = review.summary().approval_sha256.clone();
    data.rooms[0]
        .messages
        .iter_mut()
        .find(|m| m.id == id)
        .unwrap()
        .delivery = Delivery::Failed;
    let failed_key = key(&data, id, Kind::Final);
    assert!(!artifact_gallery::can_export_group_final(
        &data,
        &failed_key
    ));
    assert!(FinalExportReview::prepare(&data, &failed_key, &path).is_err());
    assert!(matches!(
        review.confirm(&data, &selected, &digest),
        Err(Error::Conflict)
    ));
    assert!(!path.exists());
}
#[test]
fn changed_path_symlink_replaced_parent_and_existing_file_never_overwrite() {
    let (data, _, _, _, id, _) = fixture();
    let key = key(&data, id, Kind::Final);
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    assert!(FinalExportReview::prepare(&data, &key, Path::new("relative.md")).is_err());
    assert!(FinalExportReview::prepare(&data, &key, &root.join("bad.json")).is_err());
    let path = root.join("new.md");
    let review = FinalExportReview::prepare(&data, &key, &path).unwrap();
    let digest = review.summary().approval_sha256.clone();
    fs::write(&path, b"existing marker").unwrap();
    assert!(review.confirm(&data, &key, &digest).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"existing marker");
    let link = root.join("link.md");
    symlink(&path, &link).unwrap();
    assert!(FinalExportReview::prepare(&data, &key, &link).is_err());
    let parent = root.join("parent");
    fs::create_dir(&parent).unwrap();
    let target = parent.join("final.md");
    let review = FinalExportReview::prepare(&data, &key, &target).unwrap();
    let digest = review.summary().approval_sha256.clone();
    let moved = root.join("moved");
    fs::rename(&parent, &moved).unwrap();
    fs::create_dir(&parent).unwrap();
    assert!(review.confirm(&data, &key, &digest).is_err());
    assert!(!target.exists());
    assert!(!moved.join("final.md").exists());
}

#[test]
fn exact_group_transcript_pins_do_not_infer_final_or_reuse_tampered_route() {
    use artifact_gallery::{GroupReplyScope, group_reply_text};
    let (mut data, _, group, _, final_id, _) = fixture();
    let member = data.rooms[0].members[0];
    let mut observed = assistant("[FINAL] uncorrelated observed reply", Some(member));
    observed.final_deliverable = false;
    let observed_id = observed.id;
    data.rooms[0].messages.push(observed.clone());
    let scope = GroupReplyScope::capture(&data, group).unwrap();
    let observed_pin = scope.pin(&observed).unwrap();
    assert!(observed_pin.final_key(&data).is_none());
    assert_eq!(
        group_reply_text(observed_pin.resolve(&data).unwrap()),
        "[FINAL] uncorrelated observed reply"
    );
    let final_pin = scope
        .pin(
            data.rooms[0]
                .messages
                .iter()
                .find(|m| m.id == final_id)
                .unwrap(),
        )
        .unwrap();
    assert_eq!(
        group_reply_text(final_pin.resolve(&data).unwrap()),
        "Exact selected final\nSecond line"
    );
    let selected = final_pin.final_key(&data).unwrap();
    assert_eq!(selected, key(&data, final_id, Kind::Final));
    let mut unknown = assistant("[FINAL] unknown", Some(member));
    unknown.delivery = Delivery::Unknown;
    assert!(scope.pin(&unknown).is_none());
    let mut edited = data.clone();
    edited.rooms[0]
        .messages
        .iter_mut()
        .find(|m| m.id == observed_id)
        .unwrap()
        .text
        .push_str(" altered");
    assert!(observed_pin.resolve(&edited).is_none());
    assert!(final_pin.resolve(&edited).is_some());
    let mut duplicated = data.clone();
    duplicated.rooms[0].messages.push(observed);
    assert!(observed_pin.resolve(&duplicated).is_none());
    // Same member and group after a leave/rejoin has a different epoch.
    let mut epoch_changed = data.clone();
    epoch_changed.remove_owned_member(group, member).unwrap();
    epoch_changed.add_owned_member(group, member).unwrap();
    assert!(observed_pin.resolve(&epoch_changed).is_none());
    assert!(final_pin.final_key(&epoch_changed).is_none());
    // A current route capture can select the same historical group-visible
    // row again, but prior approval cannot be silently reused.
    let new_scope = GroupReplyScope::capture(&epoch_changed, group).unwrap();
    assert!(
        new_scope
            .pin(
                epoch_changed.rooms[0]
                    .messages
                    .iter()
                    .find(|m| m.id == observed_id)
                    .unwrap()
            )
            .unwrap()
            .resolve(&epoch_changed)
            .is_some()
    );
    data.rooms.push(data.rooms[0].clone());
    assert!(GroupReplyScope::capture(&data, group).is_none());
}
