use super::*;
use crate::schedule::{Outcome, Schedule};
use crate::{Delivery, Provider};

fn fixture() -> (Snapshot, Account, Account) {
    let mut s = Snapshot::default();
    let a = Account::new(
        "a",
        Provider::OpenAiCompatible,
        "http://127.0.0.1:1/v1",
        "mock",
    )
    .unwrap();
    let b = Account::new(
        "b",
        Provider::OpenAiCompatible,
        "http://127.0.0.1:1/v1",
        "mock",
    )
    .unwrap();
    for account in [&a, &b] {
        s.add_account(account.clone()).unwrap();
        s.add_schedule(Schedule::new(account.clone(), "job", "prompt", 0, 1, Some(1)).unwrap())
            .unwrap();
    }
    (s, a, b)
}
fn store(dir: &tempfile::TempDir, s: &Snapshot) -> Store {
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    store.save(s).unwrap();
    store
}
#[test]
fn no_previous_session_secret_is_unknown_not_first_use() {
    let (mut s, a, b) = fixture();
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir, &s);
    let mut current = Credentials::default();
    let mut next = Credentials::default();
    next.set(a.id, "new-fixture".into()).unwrap();
    let report = store
        .replace_credentials_fenced(
            &mut s,
            &mut current,
            next,
            std::slice::from_ref(&a),
            &BTreeSet::new(),
        )
        .unwrap();
    assert_eq!(report.changed_accounts, [a.id].into_iter().collect());
    assert_eq!(report.paused_schedules, 1);
    assert_eq!(s.schedules[0].next_at_ms, None);
    assert_eq!(s.schedules[1].target, b);
    assert_eq!(s.schedules[1].next_at_ms, Some(60_000));
    assert!(current.contains(a.id));
    let reopened = store.load().unwrap();
    assert!(!reopened.schedules[0].due(u64::MAX));
    assert!(
        !std::fs::read_to_string(store.path())
            .unwrap()
            .contains("new-fixture")
    );
}
#[test]
fn same_secret_preserves_and_changed_or_removed_credential_pauses() {
    let (mut s, a, b) = fixture();
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir, &s);
    let mut current = Credentials::default();
    current.set(a.id, "same-fixture".into()).unwrap();
    current.set(b.id, "old-fixture".into()).unwrap();
    let next = current.clone();
    let report = store
        .replace_credentials_fenced(
            &mut s,
            &mut current,
            next,
            &[a.clone(), b.clone()],
            &BTreeSet::new(),
        )
        .unwrap();
    assert!(report.changed_accounts.is_empty());
    assert_eq!(report.paused_schedules, 0);
    assert!(s.schedules.iter().all(|x| x.next_at_ms.is_some()));
    let mut next = current.clone();
    next.set(a.id, "different-fixture".into()).unwrap();
    next.remove(b.id);
    let report = store
        .replace_credentials_fenced(
            &mut s,
            &mut current,
            next,
            &[a.clone(), b.clone()],
            &BTreeSet::new(),
        )
        .unwrap();
    assert_eq!(report.paused_schedules, 2);
    assert!(s.schedules.iter().all(|x| x.next_at_ms.is_none()));
    assert!(current.contains(a.id));
    assert!(!current.contains(b.id));
}
#[test]
fn pending_claim_and_transcript_survive_pause_and_recover_unknown() {
    let (mut s, a, _) = fixture();
    let sid = s.schedules[0].id;
    let d = s.claim_schedule(sid, 60_000, false, true).unwrap().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir, &s);
    let mut current = Credentials::default();
    current.set(a.id, "old-fixture".into()).unwrap();
    let mut next = current.clone();
    next.set(a.id, "new-fixture".into()).unwrap();
    store
        .replace_credentials_fenced(
            &mut s,
            &mut current,
            next,
            std::slice::from_ref(&a),
            &BTreeSet::new(),
        )
        .unwrap();
    assert!(s.schedules[0].pending());
    assert_eq!(s.schedules[0].history[0].id, d.run);
    assert_eq!(s.schedules[0].history[0].outcome, Outcome::Claimed);
    assert_eq!(s.messages(a.id)[0].delivery, Delivery::Sending);
    let recovered = store.load().unwrap();
    assert_eq!(recovered.schedules[0].history[0].outcome, Outcome::Unknown);
    assert_eq!(recovered.messages(a.id)[0].delivery, Delivery::Unknown);
    assert_eq!(recovered.schedules[0].next_at_ms, None);
}
#[test]
fn stale_pin_and_blocked_account_and_store_failure_do_not_publish() {
    let (mut s, a, _) = fixture();
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir, &s);
    let mut current = Credentials::default();
    current.set(a.id, "old-fixture".into()).unwrap();
    let mut next = current.clone();
    next.set(a.id, "new-fixture".into()).unwrap();
    let mut stale = a.clone();
    stale.model = "other".into();
    assert!(
        store
            .replace_credentials_fenced(
                &mut s,
                &mut current,
                next.clone(),
                &[stale],
                &BTreeSet::new()
            )
            .is_err()
    );
    assert!(
        store
            .replace_credentials_fenced(
                &mut s,
                &mut current,
                next.clone(),
                std::slice::from_ref(&a),
                &[a.id].into_iter().collect()
            )
            .is_err()
    );
    let unlocked = Store::new(dir.path().join("unlocked.json"));
    assert!(
        unlocked
            .replace_credentials_fenced(
                &mut s,
                &mut current,
                next,
                std::slice::from_ref(&a),
                &BTreeSet::new()
            )
            .is_err()
    );
    assert!(s.schedules[0].next_at_ms.is_some());
    assert_eq!(current.get(a.id).unwrap().as_str(), "old-fixture");
}
#[test]
fn first_install_without_existing_schedules_does_not_pause_other_accounts() {
    let (mut s, a, b) = fixture();
    s.schedules.retain(|x| x.target.id != a.id);
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir, &s);
    let mut current = Credentials::default();
    let mut next = current.clone();
    next.set(a.id, "fixture-token".into()).unwrap();
    let report = store
        .replace_credentials_fenced(
            &mut s,
            &mut current,
            next,
            std::slice::from_ref(&a),
            &BTreeSet::new(),
        )
        .unwrap();
    assert_eq!(report.paused_schedules, 0);
    assert_eq!(s.schedules[0].target, b);
    assert_eq!(s.schedules[0].next_at_ms, Some(60_000));
    assert!(current.contains(a.id));
}

#[test]
fn clearing_full_session_durably_pauses_schedules_and_same_key_restore_does_not_resume() {
    let (mut s, a, b) = fixture();
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir, &s);
    let mut current = Credentials::default();
    current.set(a.id, "fixture-one".into()).unwrap();
    current.set(b.id, "fixture-two".into()).unwrap();
    let restore = current.clone();
    let expected = [a.clone(), b.clone()];
    // In-flight lease means neither identity nor schedule may change.
    assert!(
        store
            .replace_credentials_fenced(
                &mut s,
                &mut current,
                Credentials::default(),
                &expected,
                &BTreeSet::from([a.id])
            )
            .is_err()
    );
    assert!(current.contains(a.id) && current.contains(b.id));
    assert!(s.schedules.iter().all(|x| x.next_at_ms.is_some()));
    let report = store
        .replace_credentials_fenced(
            &mut s,
            &mut current,
            Credentials::default(),
            &expected,
            &BTreeSet::new(),
        )
        .unwrap();
    assert_eq!(report.paused_schedules, 2);
    assert!(!current.contains(a.id) && !current.contains(b.id));
    assert!(
        store
            .load()
            .unwrap()
            .schedules
            .iter()
            .all(|x| x.next_at_ms.is_none())
    );
    let report = store
        .replace_credentials_fenced(&mut s, &mut current, restore, &expected, &BTreeSet::new())
        .unwrap();
    assert_eq!(report.paused_schedules, 0);
    assert!(current.contains(a.id) && current.contains(b.id));
    assert!(s.schedules.iter().all(|x| x.next_at_ms.is_none()));
}
