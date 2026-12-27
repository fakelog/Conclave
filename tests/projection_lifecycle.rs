//! Cross-module local lifecycle and persisted content witnesses. No transport.
use conclave::{
    Account, Credentials, Delivery, Error, Id, Message, Provider, Role, RoomMode, Snapshot, Store,
    dot_celsius::{CelsiusEvent, CelsiusObservation},
    room_async_projection::RoomProjection,
};
use std::collections::BTreeSet;
fn fixture() -> (tempfile::TempDir, Store, Snapshot, Account, Id) {
    let mut state = Snapshot::default();
    let mut a = Account::new("fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    a.remote_profile = Some("profile-fixture".into());
    a.remote_room = Some("room-fixture".into());
    state.add_account(a.clone()).unwrap();
    let group = state
        .create_owned_room("group", vec![a.id], RoomMode::Manual)
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    store.save(&state).unwrap();
    (dir, store, state, a, group)
}
fn event(a: &Account, remote: &str, text: &str, stamp: u64) -> CelsiusObservation {
    let mut m = Message::new(Role::Assistant, text.into(), None, Delivery::Accepted).unwrap();
    m.created_at_ms = stamp;
    m.remote_id = Some(remote.into());
    CelsiusObservation {
        account: a.id,
        profile: a.remote_profile.clone().unwrap(),
        room: a.remote_room.clone().unwrap(),
        event: CelsiusEvent::Message {
            message: Box::new(m),
            update: false,
        },
    }
}
fn pin(s: &Snapshot, a: &Account, g: Id) -> RoomProjection {
    let floor = s
        .rooms
        .iter()
        .find(|r| r.id == g)
        .unwrap()
        .member_epoch(a.id)
        .unwrap()
        .joined_at_ms;
    RoomProjection::capture(s, a.id, g, floor).unwrap()
}
#[test]
fn durable_store_rejects_false_current_projection_content_but_allows_atomic_correction() {
    let (_dir, store, mut s, a, g) = fixture();
    let p = pin(&s, &a, g);
    let stamp = s.rooms[0]
        .member_epoch(a.id)
        .unwrap()
        .joined_at_ms
        .saturating_add(1);
    p.merge_celsius(&mut s, event(&a, "fixture-remote", "original", stamp))
        .unwrap();
    store.save(&s).unwrap();
    let before = std::fs::read(store.path()).unwrap();
    // Structural/identity validation succeeds; final Store content must not.
    let mut corrupt = s.clone();
    corrupt.rooms[0].messages[0].text = "fabricated local content".into();
    assert!(corrupt.validate().is_ok());
    assert!(matches!(store.save(&corrupt), Err(Error::Conflict)));
    assert_eq!(std::fs::read(store.path()).unwrap(), before);
    // Load must likewise reject corrupted persisted content.
    std::fs::write(store.path(), serde_json::to_vec(&corrupt).unwrap()).unwrap();
    assert!(matches!(store.load(), Err(Error::Conflict)));
    std::fs::write(store.path(), &before).unwrap();
    // Normal same-epoch correction is allowed: intermediate canonical merge
    // changes source, then final group projection catches up atomically.
    let changed = p
        .merge_celsius(&mut s, event(&a, "fixture-remote", "corrected", stamp + 1))
        .unwrap();
    assert_eq!(changed.group.updated, 1);
    store.save(&s).unwrap();
    assert_eq!(store.load().unwrap().rooms[0].messages[0].text, "corrected");
}
#[test]
fn prior_epoch_retained_group_row_survives_credential_rotation_and_leave_rejoin() {
    let (_dir, store, mut s, a, g) = fixture();
    let first = pin(&s, &a, g);
    let cutoff = s.rooms[0].member_epoch(a.id).unwrap().joined_at_ms;
    first
        .merge_celsius(&mut s, event(&a, "same-id", "first credential", cutoff + 1))
        .unwrap();
    store.save(&s).unwrap();
    let row = s.rooms[0].messages[0].clone();
    let provenance = s.rooms[0].projection_provenance[&row.id].clone();
    let source_id = provenance.source_id;
    let mut current = Credentials::default();
    current.set(a.id, "fixture-old".into()).unwrap();
    let mut changed = current.clone();
    changed.set(a.id, "fixture-new".into()).unwrap();
    store
        .replace_credentials_fenced(
            &mut s,
            &mut current,
            changed,
            std::slice::from_ref(&a),
            &BTreeSet::new(),
        )
        .unwrap();
    s = store.load().unwrap();
    assert_ne!(s.rooms[0].member_epoch(a.id).unwrap(), provenance.epoch);
    let second = pin(&s, &a, g);
    let cutoff = s.rooms[0].member_epoch(a.id).unwrap().joined_at_ms;
    assert!(
        first
            .merge_celsius(
                &mut s,
                event(&a, "same-id", "old late callback", cutoff + 1)
            )
            .is_err()
    );
    let result = second
        .merge_celsius(
            &mut s,
            event(&a, "same-id", "new credential corrected", cutoff + 1),
        )
        .unwrap();
    assert_eq!(result.history.updated, 1);
    assert_eq!(result.group.updated, 0);
    store.save(&s).unwrap();
    assert_eq!(s.rooms[0].messages[0], row);
    assert_eq!(s.group_private_history(g, a.id).unwrap()[0].id, source_id);
    assert_eq!(
        s.group_private_history(g, a.id).unwrap()[0].text,
        "new credential corrected"
    );
    s.remove_owned_member(g, a.id).unwrap();
    store.save(&s).unwrap();
    assert!(s.require_direct_owner(a.id).is_ok());
    assert_eq!(s.messages(a.id)[0].id, source_id);
    s.add_owned_member(g, a.id).unwrap();
    s = {
        store.save(&s).unwrap();
        store.load().unwrap()
    };
    let third = pin(&s, &a, g);
    let cutoff = s.rooms[0].member_epoch(a.id).unwrap().joined_at_ms;
    let result = third
        .merge_celsius(
            &mut s,
            event(&a, "same-id", "third epoch corrected", cutoff + 1),
        )
        .unwrap();
    assert_eq!(result.group.updated, 0);
    assert_eq!(s.rooms[0].messages[0], row);
    assert_eq!(s.rooms[0].projection_provenance[&row.id], provenance);
    assert_eq!(s.messages(a.id)[0].text, "third epoch corrected");
    store.save(&s).unwrap();
    // Legacy row without lineage remains available and immutable, not inferred.
    s.rooms[0].projection_provenance.clear();
    store.save(&s).unwrap();
    let mut s = store.load().unwrap();
    let fresh = pin(&s, &a, g);
    fresh
        .merge_celsius(
            &mut s,
            event(&a, "same-id", "legacy history corrected", cutoff + 2),
        )
        .unwrap();
    assert_eq!(s.rooms[0].messages[0], row);
    assert!(s.rooms[0].projection_provenance.is_empty());
    store.save(&s).unwrap();
}
