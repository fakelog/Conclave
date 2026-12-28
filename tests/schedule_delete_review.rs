//! Local-only destructive schedule confirmation, no provider.
use conclave::{
    Account, Delivery, Id, Message, Provider, Role, Snapshot, Store,
    schedule::{Outcome, Schedule, ScheduleDeleteReview},
};
fn fixture() -> (tempfile::TempDir, Store, Snapshot, Id, Id) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut state = Snapshot::default();
    let account = Account::new(
        "Fixture",
        Provider::OpenAiCompatible,
        "http://127.0.0.1:1/v1",
        "fixture-model",
    )
    .unwrap();
    let aid = account.id;
    state.add_account(account.clone()).unwrap();
    let first = state
        .add_schedule(Schedule::new(account.clone(), "First", "Prompt", 0, 1, Some(5)).unwrap())
        .unwrap();
    let second = state
        .add_schedule(Schedule::new(account, "Second", "Other", 0, 15, Some(5)).unwrap())
        .unwrap();
    store.save(&state).unwrap();
    assert!(
        store
            .claim_due(&mut state, first, 180_000, false, true)
            .unwrap()
            .is_none()
    );
    assert_eq!(state.schedules[0].history[0].outcome, Outcome::Missed);
    state.pause_schedule(first).unwrap();
    state
        .append(
            aid,
            Message::new(
                Role::Assistant,
                "Retained chat".into(),
                Some(aid),
                Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
    store.save(&state).unwrap();
    (dir, store, state, first, second)
}
#[test]
fn schedule_delete_review_cancel_stale_or_active_cannot_write() {
    let (_dir, store, mut state, first, second) = fixture();
    let baseline = std::fs::read(store.path()).unwrap();
    let original = state.schedules.clone();
    assert!(ScheduleDeleteReview::prepare(&state, second).is_err());
    assert!(ScheduleDeleteReview::prepare(&state, Id::new_v4()).is_err());
    let review = ScheduleDeleteReview::prepare(&state, first).unwrap();
    assert_eq!(review.schedule(), &original[0]);
    assert!(review.current(&state));
    assert!(
        store
            .confirm_schedule_delete(&mut state, review, false)
            .is_err()
    );
    for case in 0..4 {
        let review = ScheduleDeleteReview::prepare(&state, first).unwrap();
        let mut changed = state.clone();
        match case {
            0 => changed.schedules[0].name = "Changed".into(),
            1 => changed.schedules[0].history[0].outcome = Outcome::Busy,
            2 => changed.resume_schedule(first, 180_000).unwrap(),
            3 => {
                changed.schedules[0].history[0].outcome = Outcome::Claimed;
                changed.schedules[0].history[0].finished_ms = None;
                assert!(ScheduleDeleteReview::prepare(&changed, first).is_err());
            }
            _ => unreachable!(),
        }
        let before = changed.schedules.clone();
        assert!(!review.current(&changed));
        assert!(
            store
                .confirm_schedule_delete(&mut changed, review, true)
                .is_err()
        );
        assert_eq!(changed.schedules, before);
        assert_eq!(std::fs::read(store.path()).unwrap(), baseline);
    }
    assert_eq!(state.schedules, original);
    assert_eq!(std::fs::read(store.path()).unwrap(), baseline);
}
#[test]
fn schedule_delete_exact_only_removes_local_schedule_and_history_even_stale_route() {
    let (_dir, store, mut state, first, second) = fixture();
    let pin = state.schedules[0].target.clone();
    // Local historical route may no longer be current. Deleting only the
    // old local schedule requires neither remote contact nor a credential.
    state.account_mut(pin.id).unwrap().model = "changed-local-model".into();
    store.save(&state).unwrap();
    let original_account = state.account(pin.id).unwrap().clone();
    let original_chat = state.messages(pin.id).to_vec();
    let other = state.schedules[1].clone();
    let review = ScheduleDeleteReview::prepare(&state, first).unwrap();
    assert_eq!(review.schedule().history.len(), 1);
    assert_eq!(review.schedule().target, pin);
    store
        .confirm_schedule_delete(&mut state, review, true)
        .unwrap();
    assert_eq!(state.schedules, vec![other.clone()]);
    assert_eq!(state.schedules[0].id, second);
    assert_eq!(state.account(pin.id).unwrap(), &original_account);
    assert_eq!(state.messages(pin.id), original_chat);
    let loaded = store.load().unwrap();
    assert_eq!(loaded.schedules, vec![other]);
    assert_eq!(loaded.account(pin.id).unwrap(), &original_account);
    assert_eq!(loaded.messages(pin.id), original_chat);
}
