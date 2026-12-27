use super::*;
use crate::{room::RoomMode, room_ownership::RoomOwner};

fn dot(name: &str) -> Account {
    let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    a.remote_profile = Some(format!("profile-{name}"));
    a.remote_room = Some(format!("room-{name}"));
    a
}
fn sync(name: &str) -> Account {
    Account::new(
        name,
        Provider::OpenAiCompatible,
        "http://127.0.0.1:1/v1",
        "fixture",
    )
    .unwrap()
}
fn fixture() -> (tempfile::TempDir, Store, Snapshot, Id, Id, Id, Id, Id) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut s = Snapshot::default();
    let a = dot("A");
    let b = dot("B");
    let c = sync("C");
    let (aid, bid, cid) = (a.id, b.id, c.id);
    for a in [a, b, c] {
        s.add_account(a).unwrap();
    }
    let mut private = Message::new(
        Role::Assistant,
        "PRIVATE retained DM text".into(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    private.remote_id = Some("private-old".into());
    let private_id = private.id;
    s.append(aid, private).unwrap();
    let rid = s
        .create_owned_room("group", vec![aid, bid, cid], RoomMode::Autonomous)
        .unwrap();
    let mut observed = Message::new(
        Role::Assistant,
        "[FINAL] A exact contribution @C".into(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    observed.remote_id = Some("actual-observation".into());
    s.append(aid, observed.clone()).unwrap();
    observed.id = Id::new_v4();
    observed.member = Some(aid);
    observed.final_deliverable = false;
    let source = observed.id;
    s.rooms[0].messages.push(observed);
    store.save(&s).unwrap();
    // Private canonical ID is not a group source.
    assert!(ForwardDraft::prepare(&s, rid, private_id, bid).is_err());
    (dir, store, s, rid, aid, bid, cid, source)
}
#[test]
fn explicit_review_single_turn_durable_provenance_and_restart_no_replay() {
    let (_dir, store, mut s, rid, aid, bid, _cid, source) = fixture();
    let draft = ForwardDraft::prepare(&s, rid, source, bid).unwrap();
    assert_eq!(draft.author().id, aid);
    assert_eq!(draft.target().id, bid);
    assert_eq!(draft.source().id, source);
    let text = draft.prompt().to_owned();
    assert_eq!(
        text,
        "User explicitly forwards this group message from A:\n\n[FINAL] A exact contribution @C"
    );
    for id in [rid, aid, bid, source] {
        assert!(!text.contains(&id.to_string()));
    }
    assert!(!text.contains("PRIVATE"));
    assert!(!text.contains("actual-observation"));
    let record = store
        .queue_group_forward(&mut s, draft, true, &BTreeSet::new())
        .unwrap();
    let r = &s.rooms[0];
    assert_eq!(r.queue.len(), 1);
    assert_eq!(r.queue[0].member, bid);
    assert_eq!(r.queue[0].prompt, text);
    assert_eq!(r.queue[0].depth, 0);
    assert!(r.queue[0].invoked_by.is_none());
    assert!(r.active.is_none());
    assert_eq!(
        r.forward_provenance.as_slice(),
        std::slice::from_ref(&record)
    );
    assert_eq!(record.source_message, source);
    assert_eq!(record.source_member, aid);
    assert_eq!(record.target_member, bid);
    assert_eq!(record.turn, r.queue[0].id);
    assert_eq!(record.user_message, r.messages.last().unwrap().id);
    let raw: Snapshot = serde_json::from_slice(&std::fs::read(store.path()).unwrap()).unwrap();
    assert_eq!(raw.rooms[0].forward_provenance[0], record);
    assert_eq!(raw.rooms[0].queue[0].prompt, text);
    // A crash clears unclaimed queued work; the audited approval survives,
    // but cannot dispatch or duplicate automatically.
    let mut recovered = store.load().unwrap();
    assert!(recovered.rooms[0].queue.is_empty());
    assert!(recovered.rooms[0].active.is_none());
    assert_eq!(recovered.rooms[0].forward_provenance.len(), 1);
    assert!(
        store
            .claim_dot_room_turn(&mut recovered, rid, true)
            .unwrap()
            .is_none()
    );
    assert!(recovered.messages(bid).is_empty());
}
#[test]
fn refusal_stale_text_stale_route_and_membership_do_not_commit() {
    let (_dir, store, mut s, rid, aid, bid, _cid, source) = fixture();
    let before = std::fs::read(store.path()).unwrap();
    let draft = ForwardDraft::prepare(&s, rid, source, bid).unwrap();
    assert!(
        store
            .queue_group_forward(&mut s, draft, false, &BTreeSet::new())
            .is_err()
    );
    let draft = ForwardDraft::prepare(&s, rid, source, bid).unwrap();
    assert!(
        store
            .queue_group_forward(&mut s, draft, true, &[bid].into_iter().collect())
            .is_err()
    );
    let draft = ForwardDraft::prepare(&s, rid, source, bid).unwrap();
    s.rooms[0].messages[0].text = "updated observation".into();
    s.conversations.get_mut(&aid).unwrap().messages[1].text = "updated observation".into();
    assert!(
        store
            .queue_group_forward(&mut s, draft, true, &BTreeSet::new())
            .is_err()
    );
    let draft = ForwardDraft::prepare(&s, rid, source, bid).unwrap();
    s.account_mut(bid).unwrap().remote_room = Some("different-target".into());
    assert!(
        store
            .queue_group_forward(&mut s, draft, true, &BTreeSet::new())
            .is_err()
    );
    let draft = ForwardDraft::prepare(&s, rid, source, bid).unwrap();
    let epoch = s.rooms[0].member_epoch(bid).unwrap();
    s.remove_owned_member(rid, bid).unwrap();
    assert_eq!(s.room_owner(bid).unwrap(), RoomOwner::Direct);
    s.add_owned_member(rid, bid).unwrap();
    assert_ne!(s.rooms[0].member_epoch(bid).unwrap().id, epoch.id);
    assert!(
        store
            .queue_group_forward(&mut s, draft, true, &BTreeSet::new())
            .is_err()
    );
    assert!(s.rooms[0].forward_provenance.is_empty());
    assert!(s.rooms[0].queue.is_empty());
    assert_eq!(std::fs::read(store.path()).unwrap(), before);
}
#[test]
fn user_ack_nonmember_and_private_or_oversize_source_rejected() {
    let (_dir, _store, mut s, rid, aid, bid, cid, source) = fixture();
    assert!(ForwardDraft::prepare(&s, rid, source, aid).is_err());
    let mut ack = Message::new(
        Role::User,
        "ACK not a reply".into(),
        Some(aid),
        Delivery::Accepted,
    )
    .unwrap();
    ack.remote_id = Some("ack".into());
    let id = ack.id;
    s.rooms[0].messages.push(ack);
    assert!(ForwardDraft::prepare(&s, rid, id, bid).is_err());
    let fake = Message::new(
        Role::Assistant,
        "not authored".into(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    let id = fake.id;
    s.rooms[0].messages.push(fake);
    assert!(ForwardDraft::prepare(&s, rid, id, bid).is_err());
    s.remove_owned_member(rid, cid).unwrap();
    assert!(ForwardDraft::prepare(&s, rid, source, cid).is_err());
    let max = "x".repeat(MAX_TEXT);
    s.rooms[0].messages[0].text = max.clone();
    s.conversations.get_mut(&aid).unwrap().messages[1].text = max;
    assert!(matches!(
        ForwardDraft::prepare(&s, rid, source, bid),
        Err(Error::Limit)
    ));
}
#[test]
fn manual_forward_suppresses_legacy_automatic_mentions_even_autonomous() {
    let (_dir, store, mut s, rid, _aid, bid, cid, source) = fixture();
    let draft = ForwardDraft::prepare(&s, rid, source, cid).unwrap();
    let record = store
        .queue_group_forward(&mut s, draft, true, &BTreeSet::new())
        .unwrap();
    let turn = s.rooms[0].next_turn().unwrap().unwrap();
    assert_eq!(turn.id, record.turn);
    s.rooms[0]
        .finish(turn.id, "C replies @B with relay mention".into(), &[bid])
        .unwrap();
    assert!(s.rooms[0].queue.is_empty());
    assert!(s.rooms[0].active.is_none());
    assert_eq!(s.rooms[0].mode, RoomMode::Autonomous);
    assert_eq!(s.rooms[0].messages.last().unwrap().member, Some(cid));
    store.save(&s).unwrap();
    // Historical provenance survives a source update and release/rejoin.
    let author = record.source_member;
    s.rooms[0].messages[0].text = "updated later by provider".into();
    s.conversations.get_mut(&author).unwrap().messages[1].text = "updated later by provider".into();
    s.remove_owned_member(rid, cid).unwrap();
    s.add_owned_member(rid, cid).unwrap();
    store.save(&s).unwrap();
    assert_eq!(store.load().unwrap().rooms[0].forward_provenance[0], record);
}
#[test]
fn provenance_tampering_and_wrong_turn_cannot_validate() {
    let (_dir, store, mut s, rid, _aid, bid, cid, source) = fixture();
    let draft = ForwardDraft::prepare(&s, rid, source, bid).unwrap();
    let record = store
        .queue_group_forward(&mut s, draft, true, &BTreeSet::new())
        .unwrap();
    let mut tampered = s.clone();
    tampered.rooms[0].queue[0].member = cid;
    assert!(tampered.validate().is_err());
    let mut tampered = s.clone();
    let duplicate = tampered.rooms[0].queue[0].clone();
    tampered.rooms[0].queue.push_back(duplicate);
    assert!(tampered.validate().is_err());
    let mut tampered = s.clone();
    tampered.rooms[0].forward_provenance.push(record);
    assert!(tampered.validate().is_err());
    s.rooms[0].messages.last_mut().unwrap().text = "different prompt".into();
    assert!(s.validate().is_err());
}
