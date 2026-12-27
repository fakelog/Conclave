use super::*;
use crate::room::RoomMode;

fn dot(name: &str) -> Account {
    let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    a.remote_profile = Some(format!("profile-{name}"));
    a.remote_room = Some(format!("room-{name}"));
    a
}
fn setup() -> (tempfile::TempDir, Store, Snapshot, Id, Id, Id) {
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
    let r = Room::new("group", vec![aid, bid], RoomMode::Autonomous).unwrap();
    let rid = r.id;
    s.rooms.push(r);
    store.save(&s).unwrap();
    (dir, store, s, rid, aid, bid)
}
fn claim(store: &Store, s: &mut Snapshot, rid: Id, member: Id) -> DotRoomDispatch {
    room_at_mut(s, rid)
        .unwrap()
        .submit("new group @b request".into(), &[member])
        .unwrap();
    store.claim_dot_room_turn(s, rid, true).unwrap().unwrap()
}
fn ack(dispatch: DotRoomDispatch, remote: &str) -> DotRoomCompletion {
    DotRoomCompletion {
        dispatch,
        result: Ok(SendOutcome::Accepted {
            remote_id: Some(remote.into()),
        }),
    }
}
#[test]
fn durable_claim_and_ack_are_not_an_assistant_reply_or_relay() {
    let (_dir, store, mut s, rid, aid, bid) = setup();
    let mut old = Message::new(
        Role::User,
        "private earlier DM never sent to group".into(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    old.remote_id = Some("old-dm".into());
    s.append(aid, old).unwrap();
    room_at_mut(&mut s, rid)
        .unwrap()
        .submit("new group @b request".into(), &[aid, bid])
        .unwrap();
    let d = store
        .claim_dot_room_turn(&mut s, rid, true)
        .unwrap()
        .unwrap();
    let member = d.account().id;
    let mid = d.turn();
    assert_eq!(d.message().text, "new group @b request");
    assert_eq!(d.message().member, Some(member));
    assert_eq!(d.message().id, mid);
    assert_eq!(s.messages(member).iter().filter(|m| m.id == mid).count(), 1);
    let crash = store.load().unwrap();
    assert_eq!(
        crash
            .messages(member)
            .iter()
            .find(|m| m.id == mid)
            .unwrap()
            .delivery,
        Delivery::Unknown
    );
    assert_eq!(
        room_at(&crash, rid).unwrap().paused,
        Some(PauseReason::DeliveryUnknown)
    );
    let receipt = store
        .finish_dot_room_dispatch(&mut s, ack(d, "ack-1"))
        .unwrap();
    assert_eq!(receipt.remote_id, "ack-1");
    assert_eq!(receipt.member, member);
    let r = room_at(&s, rid).unwrap();
    assert!(r.active.is_none());
    // The next originally reviewed user target remains queued, but no
    // assistant reply or @mention-derived relay was synthesized on ACK.
    assert_eq!(r.queue.len(), 1);
    assert_eq!(r.messages.len(), 1);
    assert_eq!(r.messages[0].role, Role::User);
    assert!(!r.messages[0].final_deliverable);
    assert_eq!(r.turns, 1);
    assert_eq!(r.member_deliveries[&member].remote_id, "ack-1");
    assert_eq!(
        r.member_deliveries[&member].epoch,
        r.member_epoch(member).unwrap().id
    );
    let recovered = store.load().unwrap();
    let journal = recovered
        .messages(member)
        .iter()
        .find(|m| m.id == mid)
        .unwrap();
    assert_eq!(journal.remote_id.as_deref(), Some("ack-1"));
    assert_eq!(journal.delivery, Delivery::Accepted);
}
#[test]
fn racing_new_echo_is_absorbed_by_exact_id_without_duplicate_journal() {
    let (_dir, store, mut s, rid, aid, _) = setup();
    let d = claim(&store, &mut s, rid, aid);
    let id = d.turn();
    let mut echo = Message::new(
        Role::User,
        d.message().text.clone(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    echo.remote_id = Some("new-echo".into());
    echo.created_at_ms = 123;
    s.append(aid, echo).unwrap();
    store.save(&s).unwrap();
    store
        .finish_dot_room_dispatch(&mut s, ack(d, "new-echo"))
        .unwrap();
    assert_eq!(s.messages(aid).len(), 1);
    let journal = &s.messages(aid)[0];
    assert_eq!(journal.id, id);
    assert_eq!(journal.remote_id.as_deref(), Some("new-echo"));
    assert_eq!(journal.created_at_ms, 123);
    let r = room_at(&s, rid).unwrap();
    assert_eq!(r.messages.len(), 1);
}
#[test]
fn preexisting_or_wrong_role_remote_id_cannot_ack_new_turn() {
    let (_dir, store, mut s, rid, aid, _) = setup();
    let mut old = Message::new(
        Role::User,
        "new group @b request".into(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    old.remote_id = Some("old".into());
    s.append(aid, old).unwrap();
    let d = claim(&store, &mut s, rid, aid);
    assert!(matches!(
        store.finish_dot_room_dispatch(&mut s, ack(d, "old")),
        Err(Error::Protocol)
    ));
    assert_eq!(s.messages(aid).len(), 2);
    assert_eq!(s.messages(aid)[1].delivery, Delivery::Unknown);
    assert_eq!(
        room_at(&s, rid).unwrap().paused,
        Some(PauseReason::DeliveryUnknown)
    );
    let d = claim(&store, &mut s, rid, aid);
    let mut wrong = Message::new(
        Role::Assistant,
        "not a user echo".into(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    wrong.remote_id = Some("other".into());
    s.append(aid, wrong).unwrap();
    assert!(matches!(
        store.finish_dot_room_dispatch(&mut s, ack(d, "other")),
        Err(Error::Protocol)
    ));
    assert_eq!(s.messages(aid).last().unwrap().role, Role::Assistant);
    assert_eq!(
        room_at(&s, rid)
            .unwrap()
            .messages
            .iter()
            .filter(|m| m.role == Role::Assistant)
            .count(),
        0
    );
}
#[test]
fn missing_credential_duplicate_owner_and_active_pending_block_claim() {
    let (_dir, store, mut s, rid, aid, bid) = setup();
    room_at_mut(&mut s, rid)
        .unwrap()
        .submit("explicit".into(), &[aid])
        .unwrap();
    assert!(matches!(
        store.claim_dot_room_turn(&mut s, rid, false),
        Err(Error::MissingCredential)
    ));
    assert!(s.messages(aid).is_empty());
    assert!(room_at(&s, rid).unwrap().active.is_none());
    let other = Room::new("other", vec![aid, bid], RoomMode::Manual).unwrap();
    s.rooms.push(other);
    assert!(matches!(
        store.claim_dot_room_turn(&mut s, rid, true),
        Err(Error::Conflict)
    ));
    s.rooms.pop();
    let mut pending =
        Message::new(Role::User, "in flight".into(), None, Delivery::Sending).unwrap();
    s.append(aid, pending.clone()).unwrap();
    assert!(matches!(
        store.claim_dot_room_turn(&mut s, rid, true),
        Err(Error::Conflict)
    ));
    pending.delivery = Delivery::Unknown;
    s.conversations.get_mut(&aid).unwrap().messages[0] = pending;
    assert!(
        store
            .claim_dot_room_turn(&mut s, rid, true)
            .unwrap()
            .is_some()
    );
}
#[test]
fn delayed_ack_after_stop_is_recorded_but_owner_change_rejected() {
    let (_dir, store, mut s, rid, aid, _) = setup();
    let d = claim(&store, &mut s, rid, aid);
    assert!(s.remove_owned_member(rid, aid).is_err());
    room_at_mut(&mut s, rid).unwrap().stop();
    assert!(s.remove_owned_member(rid, aid).is_err());
    store.save(&s).unwrap();
    store
        .finish_dot_room_dispatch(&mut s, ack(d, "accepted-after-stop"))
        .unwrap();
    assert_eq!(room_at(&s, rid).unwrap().paused, Some(PauseReason::Stopped));
    assert_eq!(
        s.messages(aid)[0].remote_id.as_deref(),
        Some("accepted-after-stop")
    );
    let d = claim(&store, &mut s, rid, aid);
    // Public ownership mutation must prohibit this while Sending; if a stale
    // callback does arrive after owner changes regardless, reject it.
    room_at_mut(&mut s, rid).unwrap().stop();
    room_at_mut(&mut s, rid)
        .unwrap()
        .members
        .retain(|id| *id != aid);
    assert!(matches!(
        store.finish_dot_room_dispatch(&mut s, ack(d, "wrong-owner")),
        Err(Error::Conflict)
    ));
    assert_eq!(s.messages(aid)[1].delivery, Delivery::Sending);
    assert_eq!(
        store.load().unwrap().messages(aid)[1].delivery,
        Delivery::Unknown
    );
}
#[test]
fn cancelled_native_dispatch_is_unknown_no_retry_and_no_network() {
    let (_dir, store, mut s, rid, aid, _) = setup();
    let d = claim(&store, &mut s, rid, aid);
    let completion = d.send(Some("synthetic-fixture-only"), &AtomicBool::new(true));
    assert!(matches!(
        store.finish_dot_room_dispatch(&mut s, completion),
        Err(Error::Cancelled)
    ));
    assert_eq!(s.messages(aid)[0].delivery, Delivery::Unknown);
    assert_eq!(
        room_at(&s, rid).unwrap().paused,
        Some(PauseReason::DeliveryUnknown)
    );
    assert!(
        store
            .claim_dot_room_turn(&mut s, rid, true)
            .unwrap()
            .is_none()
    );
}
