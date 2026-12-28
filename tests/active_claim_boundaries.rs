//! Active-route admission and stale callback fixtures. These tests use only
//! durable local claims and synthetic outcomes; no adapter/provider call.
use conclave::{
    Account, Credentials, Delivery, DotFileJournal, Error, Message, Provider, Room, RoomMode,
    SendOutcome, Snapshot, Store,
    dot_native::NativeTurnEvent,
    dot_native_commit::NativeClaimSpec,
    dot_native_journal::{NativeMode, NativeState},
    dot_upload::FileReceipt,
    schedule::{Outcome, Schedule},
};
fn account(s: &mut Snapshot, name: &str, provider: Provider) -> Account {
    let mut a = Account::new(
        name,
        provider,
        provider.default_url(),
        if provider == Provider::Dot {
            ""
        } else {
            "fixture-model"
        },
    )
    .unwrap();
    if provider == Provider::Dot {
        a.remote_profile = Some(format!("fixture-profile-{name}"));
        a.remote_room = Some(format!("fixture-room-{name}"));
    }
    s.add_account(a.clone()).unwrap();
    a
}
fn file_message(a: &Account) -> Message {
    let text = "synthetic file fixture".to_owned();
    let journal = DotFileJournal::new(
        a,
        &text,
        &[FileReceipt {
            name: "fixture.txt".into(),
            mime_type: "text/plain".into(),
            bytes: 1,
            sha256: "a".repeat(64),
            sanitized_image: None,
        }],
    )
    .unwrap();
    Message::new_dot_file(a, text, journal).unwrap()
}
fn bytes(store: &Store) -> Vec<u8> {
    std::fs::read(store.path()).unwrap()
}

#[test]
fn stale_scheduled_callback_retires_exact_local_claim_unknown_and_pauses() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::new(temp.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut s = Snapshot::default();
    let a = account(&mut s, "scheduled", Provider::OpenAiCompatible);
    let now = conclave::now_ms();
    let mut schedule = Schedule::new(a.clone(), "schedule", "fixture", now, 1, Some(10)).unwrap();
    schedule.next_at_ms = Some(now);
    let sid = s.add_schedule(schedule).unwrap();
    store.save(&s).unwrap();
    let d = store
        .claim_due(&mut s, sid, now, false, true)
        .unwrap()
        .unwrap();
    assert_eq!(s.messages(a.id)[0].delivery, Delivery::Sending);
    // Simulate a stale callback after a model route edit. Normal GUI
    // transitions already block busy edits; core completion must nonetheless
    // reject promotion of remote evidence to a different current account.
    s.account_mut(a.id).unwrap().model = "changed-model".into();
    store.save(&s).unwrap();
    let outcome = s
        .finish_schedule(
            sid,
            d.run,
            Ok(SendOutcome::Reply("must not project".into())),
            now + 1,
        )
        .unwrap();
    assert_eq!(outcome, Outcome::Unknown);
    store.save(&s).unwrap();
    let s = store.load().unwrap();
    assert_eq!(s.messages(a.id).len(), 1);
    assert_eq!(s.messages(a.id)[0].id, d.run);
    assert_eq!(s.messages(a.id)[0].delivery, Delivery::Unknown);
    assert!(s.messages(a.id)[0].remote_id.is_none());
    assert_eq!(s.schedules[0].history[0].outcome, Outcome::Unknown);
    assert!(s.schedules[0].next_at_ms.is_none());
}
#[test]
fn stale_timer_pin_records_target_changed_but_group_timer_safely_pauses() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::new(temp.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut s = Snapshot::default();
    let a = account(&mut s, "stale", Provider::Dot);
    let b = account(&mut s, "group", Provider::Dot);
    let now = conclave::now_ms();
    let mut first = Schedule::new(a.clone(), "one", "fixture", now, 1, Some(10)).unwrap();
    first.next_at_ms = Some(now);
    let mut second = Schedule::new(b.clone(), "two", "fixture", now, 1, Some(10)).unwrap();
    second.next_at_ms = Some(now);
    let sid = s.add_schedule(first).unwrap();
    let gid = s.add_schedule(second).unwrap();
    s.account_mut(a.id).unwrap().remote_room = Some("changed-room".into());
    s.create_owned_room("owner", vec![b.id], RoomMode::Manual)
        .unwrap();
    store.save(&s).unwrap();
    let before = bytes(&store);
    assert!(matches!(
        store.claim_manual(&mut s, sid, now, false, true),
        Err(Error::Conflict)
    ));
    assert_eq!(bytes(&store), before);
    assert!(matches!(
        store.claim_manual(&mut s, gid, now, false, true),
        Err(Error::Conflict)
    ));
    assert_eq!(bytes(&store), before);
    assert!(
        store
            .claim_due(&mut s, sid, now, false, true)
            .unwrap()
            .is_none()
    );
    assert_eq!(s.schedules[0].history[0].outcome, Outcome::TargetChanged);
    assert!(s.schedules[0].next_at_ms.is_none());
    assert!(
        store
            .claim_due(&mut s, gid, now, false, true)
            .unwrap()
            .is_none()
    );
    assert!(s.schedules[1].history.is_empty() && s.schedules[1].next_at_ms.is_none());
    assert!(s.messages(a.id).is_empty() && s.messages(b.id).is_empty());
}
#[test]
fn invalidated_unsent_review_cannot_claim_but_explicit_cleanup_still_works() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::new(temp.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut s = Snapshot::default();
    let a = account(&mut s, "queue", Provider::Dot);
    let mut credentials = Credentials::default();
    credentials.set(a.id, "fixture-only".into()).unwrap();
    let queue = store
        .enqueue_dot_unsent(&mut s, a.id, &credentials, "retained unsent".into())
        .unwrap();
    let review = s.preview_dot_unsent(a.id, &credentials).unwrap();
    let sha = review.approval_sha256().to_owned();
    s.create_owned_room("owner", vec![a.id], RoomMode::Manual)
        .unwrap();
    s.reconcile_unsent_routes();
    store.save(&s).unwrap();
    let before = bytes(&store);
    assert!(s.dot_unsent.items()[0].route_invalidated());
    assert!(s.preview_dot_unsent(a.id, &credentials).is_err());
    assert!(
        store
            .claim_dot_unsent(&mut s, &credentials, &review, &sha, false)
            .is_err()
    );
    assert!(
        store
            .enqueue_dot_unsent(&mut s, a.id, &credentials, "new".into())
            .is_err()
    );
    assert_eq!(bytes(&store), before);
    assert!(s.messages(a.id).is_empty());
    store.cancel_dot_unsent(&mut s, a.id, queue, true).unwrap();
    assert!(s.dot_unsent.is_empty() && s.messages(a.id).is_empty());
}
#[test]
fn stale_file_receipt_cannot_promote_remote_id_and_native_unknown_cleanup_remains_local() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::new(temp.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut s = Snapshot::default();
    let a = account(&mut s, "files", Provider::Dot);
    let b = account(&mut s, "native", Provider::Dot);
    let m = file_message(&a);
    store
        .claim_dot_file_message(&mut s, a.id, m.clone())
        .unwrap();
    // Same route identity fields, changed full Account pin: old approval
    // must not admit an ACK for a different current label/settings.
    let exact_claim = bytes(&store);
    s.account_mut(a.id).unwrap().name = "renamed".into();
    // The stricter I171 journal invariant prevents this invalid Sending
    // snapshot from persisting. Retain a scratch-only stale mutation to
    // exercise the callback's independent defensive retirement.
    assert!(matches!(store.save(&s), Err(Error::Conflict)));
    assert_eq!(bytes(&store), exact_claim);
    assert!(matches!(
        store.finish_dot_file_message(
            &mut s,
            a.id,
            &m,
            Ok(SendOutcome::Accepted {
                remote_id: Some("never-project".into())
            })
        ),
        Err(Error::Conflict)
    ));
    assert_eq!(s.messages(a.id)[0].delivery, Delivery::Unknown);
    assert!(s.messages(a.id)[0].remote_id.is_none());
    let recovered = store.load().unwrap();
    assert_eq!(recovered.messages(a.id), s.messages(a.id));
    assert_eq!(recovered.account(a.id).unwrap().name, "renamed");
    let now = conclave::now_ms();
    let claim = store
        .claim_native_turn(
            &mut s,
            NativeClaimSpec {
                account: &b,
                thread: "fixture-native-thread",
                mode: NativeMode::ExistingThread,
                model: "fixture-model",
                effort: "medium",
                prompt: "fixture",
            },
            now,
        )
        .unwrap();
    let target = claim.draft().target().clone();
    let id = claim.id();
    s.account_mut(b.id).unwrap().name = "changed-native-label".into();
    store.save(&s).unwrap();
    let before = bytes(&store);
    assert!(
        store
            .commit_native_event(
                &mut s,
                &b,
                id,
                &target,
                NativeTurnEvent::Accepted {
                    turn_id: "never-project".into()
                },
                now + 1
            )
            .is_err()
    );
    assert!(
        store
            .commit_native_finish(&mut s, &b, id, &target, Err(Error::Transport), now + 1)
            .is_err()
    );
    assert_eq!(bytes(&store), before);
    assert_eq!(
        s.native_journal.get(id).unwrap().state(),
        NativeState::Claimed
    );
    assert_eq!(
        store
            .mark_native_unknown(&mut s, id, &target, now + 2)
            .unwrap(),
        NativeState::Unknown
    );
    assert_eq!(
        store
            .load()
            .unwrap()
            .native_journal
            .get(id)
            .unwrap()
            .state(),
        NativeState::Unknown
    );
}
#[test]
fn ambiguous_group_claims_refuse_before_consuming_exact_queued_turns() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::new(temp.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut s = Snapshot::default();
    let a = account(&mut s, "dot", Provider::Dot);
    let b = account(&mut s, "sync", Provider::OpenAiCompatible);
    let ga = s
        .create_owned_room("dot-owner", vec![a.id], RoomMode::Manual)
        .unwrap();
    let gb = s
        .create_owned_room("sync-owner", vec![b.id], RoomMode::Manual)
        .unwrap();
    s.rooms
        .push(Room::new("legacy-dot-duplicate", vec![a.id], RoomMode::Manual).unwrap());
    s.rooms
        .push(Room::new("legacy-sync-duplicate", vec![b.id], RoomMode::Manual).unwrap());
    s.rooms
        .iter_mut()
        .find(|r| r.id == ga)
        .unwrap()
        .submit("queued dot fixture".into(), &[a.id])
        .unwrap();
    s.rooms
        .iter_mut()
        .find(|r| r.id == gb)
        .unwrap()
        .submit("queued sync fixture".into(), &[b.id])
        .unwrap();
    store.save(&s).unwrap();
    let before = bytes(&store);
    assert!(matches!(
        store.claim_dot_room_turn(&mut s, ga, true),
        Err(Error::Conflict)
    ));
    assert!(matches!(
        store.claim_sync_room_turn(&mut s, gb),
        Err(Error::Conflict)
    ));
    assert_eq!(bytes(&store), before);
    assert!(s.messages(a.id).is_empty() && s.messages(b.id).is_empty());
    assert_eq!(s.rooms[0].queue.len(), 1);
    assert_eq!(s.rooms[1].queue.len(), 1);
    assert!(s.rooms[0].active.is_none() && s.rooms[1].active.is_none());
}
