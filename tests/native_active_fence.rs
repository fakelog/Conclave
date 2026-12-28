//! A caller cannot bypass durable Native ownership by sending a false
//! in-memory busy flag to the core Calpico claim APIs. No adapters called.
use conclave::{
    Account, Delivery, DotFileJournal, Error, Id, Message, Provider, Role, Snapshot, Store,
    dot_native_journal::NativeMode,
    dot_upload::FileReceipt,
    schedule::{Outcome, Schedule},
};

fn add(state: &mut Snapshot, label: &str) -> Account {
    let mut a = Account::new(label, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    a.remote_profile = Some(format!("profile-{label}"));
    a.remote_room = Some(format!("room-{label}"));
    state.add_account(a.clone()).unwrap();
    a
}
fn schedule(state: &mut Snapshot, a: &Account, t: u64) -> Id {
    let mut job =
        Schedule::new(a.clone(), "job", "never dispatch fixture", t, 1, Some(10)).unwrap();
    job.next_at_ms = Some(t);
    state.add_schedule(job).unwrap()
}

#[test]
fn durable_native_claim_blocks_calpico_files_and_manual_schedules_and_skips_timed_slot() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::new(temp.path().join("snapshot.json"))
        .lock()
        .unwrap();
    let now = conclave::now_ms();
    let mut state = Snapshot::default();
    let a = add(&mut state, "alpha");
    let b = add(&mut state, "beta");
    let sid = schedule(&mut state, &a, now);
    let other = schedule(&mut state, &b, now);
    let claim = state
        .native_journal
        .claim(
            &a,
            "native-fixture",
            NativeMode::ExistingThread,
            "model",
            "low",
            "native fixture only",
            now,
        )
        .unwrap();
    store.save(&state).unwrap();
    let before = std::fs::read(store.path()).unwrap();

    // Caller reports busy=false: the durable active journal still wins.
    assert!(matches!(
        store.claim_manual(&mut state, sid, now, false, true),
        Err(Error::Conflict)
    ));
    assert_eq!(std::fs::read(store.path()).unwrap(), before);

    let mut file_message =
        Message::new(Role::User, "fixture file".into(), None, Delivery::Sending).unwrap();
    file_message.dot_file_upload = Some(
        DotFileJournal::new(
            &a,
            &file_message.text,
            &[FileReceipt {
                name: "fixture.txt".into(),
                mime_type: "text/plain".into(),
                bytes: 1,
                sha256: "a".repeat(64),
                sanitized_image: None,
            }],
        )
        .unwrap(),
    );
    assert!(matches!(
        store.claim_dot_file_message(&mut state, a.id, file_message),
        Err(Error::Conflict)
    ));
    assert_eq!(std::fs::read(store.path()).unwrap(), before);
    assert!(state.messages(a.id).is_empty());

    // Timed slots are durably recorded as Busy (skipped), not sent or retried.
    assert!(
        store
            .claim_due(&mut state, sid, now, false, true)
            .unwrap()
            .is_none()
    );
    let persisted: Snapshot =
        serde_json::from_slice(&std::fs::read(store.path()).unwrap()).unwrap();
    let job = persisted.schedules.iter().find(|s| s.id == sid).unwrap();
    assert_eq!(job.history.len(), 1);
    assert_eq!(job.history[0].outcome, Outcome::Busy);
    assert!(job.next_at_ms.unwrap() > now);
    assert!(persisted.native_journal.active_account(a.id));
    assert_eq!(persisted.native_journal.records()[0].id(), claim.id());
    assert!(persisted.messages(a.id).is_empty());
    assert!(
        persisted
            .schedules
            .iter()
            .find(|s| s.id == other)
            .unwrap()
            .history
            .is_empty()
    );

    // Different account's independent explicit schedule claim remains valid.
    // No dispatch.send is called on the obtained capability.
    assert!(
        store
            .claim_due(&mut state, other, now, false, true)
            .unwrap()
            .is_some()
    );
    assert!(state.messages(a.id).is_empty());
    assert_eq!(state.messages(b.id).len(), 1);
}
