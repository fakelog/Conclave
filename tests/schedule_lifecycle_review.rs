//! A detached schedule review cannot be resurrected by Archive/Restore.
//! The account, credentials, retained schedules and history stay identical;
//! only the nonpersistent review's lifecycle pin changes. No provider calls.
use conclave::{
    Account, Credentials, Delivery, Error, Id, Provider, Snapshot, Store,
    account_lifecycle::{LifecycleReview, LifecycleState},
    schedule::{
        Outcome, PausedScheduleRunConfirm, PausedScheduleRunReview, Schedule, ScheduleCreateReview,
        ScheduleDeleteReview, ScheduleForm, ScheduleTimingEditReview, ScheduleTimingForm,
    },
    schedule_retarget::{ScheduleRetargetForm, ScheduleRetargetReview},
};
use std::collections::{BTreeMap, BTreeSet};

const NOW: u64 = 10_000;
struct Fixture {
    _dir: tempfile::TempDir,
    store: Store,
    state: Snapshot,
    keys: Credentials,
    a: Account,
    b: Account,
}
fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let account = |suffix: &str| {
        let mut a = Account::new(suffix, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some(format!("profile-{suffix}"));
        a.remote_room = Some(format!("room-{suffix}"));
        a
    };
    let a = account("a");
    let b = account("b");
    let mut state = Snapshot::default();
    let mut keys = Credentials::default();
    for account in [&a, &b] {
        state.add_account(account.clone()).unwrap();
        keys.set(account.id, "synthetic-lifecycle-credential".into())
            .unwrap();
    }
    store.save(&state).unwrap();
    Fixture {
        _dir: dir,
        store,
        state,
        keys,
        a,
        b,
    }
}
fn paused(f: &mut Fixture, account: &Account, name: &str) -> Id {
    let mut row = Schedule::new(account.clone(), name, "fixture prompt", NOW, 1, Some(5)).unwrap();
    row.pause();
    let id = f.state.add_schedule(row).unwrap();
    f.store.save(&f.state).unwrap();
    id
}
fn cycle(f: &mut Fixture, id: Id) {
    let account = f.state.account(id).unwrap().clone();
    let generation = f.keys.generation(id);
    let schedules = f.state.schedules.clone();
    let old_revision = f.state.account_lifecycle_revision(id).unwrap();
    for target in [LifecycleState::Archived, LifecycleState::Active] {
        let review =
            LifecycleReview::prepare(&f.state, &f.keys, id, target, &BTreeSet::new()).unwrap();
        let review_id = review.id();
        f.store
            .confirm_account_lifecycle(&mut f.state, &f.keys, review, review_id, &BTreeSet::new())
            .unwrap();
    }
    assert_ne!(
        f.state.account_lifecycle_revision(id).unwrap(),
        old_revision
    );
    assert_eq!(f.state.account(id).unwrap(), &account);
    assert_eq!(f.keys.generation(id), generation);
    assert_eq!(f.state.schedules, schedules);
    assert!(f.state.messages(id).is_empty());
}
fn unchanged(f: &Fixture, before: &[u8], memory: &[u8]) {
    assert_eq!(std::fs::read(f.store.path()).unwrap(), before);
    assert_eq!(serde_json::to_vec(&f.state).unwrap(), memory);
}

#[test]
fn paused_manual_review_cannot_issue_claim_after_archive_restore() {
    let mut f = fixture();
    let a = f.a.clone();
    let sid = paused(&mut f, &a, "Paused run");
    let stale = PausedScheduleRunReview::prepare(&f.state, &f.keys, sid, NOW, false).unwrap();
    cycle(&mut f, a.id);
    let before = std::fs::read(f.store.path()).unwrap();
    let memory = serde_json::to_vec(&f.state).unwrap();
    let mut leases = BTreeMap::new();
    let confirm = PausedScheduleRunConfirm {
        now_ms: NOW + 1,
        route_busy: false,
        explicit_confirm: true,
    };
    assert!(matches!(
        f.store
            .confirm_paused_schedule_run(&mut f.state, &f.keys, &mut leases, stale, confirm),
        Err(Error::Conflict)
    ));
    unchanged(&f, &before, &memory);
    assert!(leases.is_empty());
    assert!(f.state.messages(a.id).is_empty());
    let fresh = PausedScheduleRunReview::prepare(&f.state, &f.keys, sid, NOW + 1, false).unwrap();
    let worker = f
        .store
        .confirm_paused_schedule_run(
            &mut f.state,
            &f.keys,
            &mut leases,
            fresh,
            PausedScheduleRunConfirm {
                now_ms: NOW + 2,
                route_busy: false,
                explicit_confirm: true,
            },
        )
        .unwrap()
        .unwrap();
    assert_eq!(f.state.schedules[0].next_at_ms, None);
    assert_eq!(f.state.schedules[0].history[0].outcome, Outcome::Claimed);
    assert_eq!(f.state.messages(a.id)[0].delivery, Delivery::Sending);
    drop(worker); // no transport
    let recovered = f.store.load().unwrap();
    assert_eq!(recovered.schedules[0].next_at_ms, None);
    assert_eq!(recovered.schedules[0].history[0].outcome, Outcome::Unknown);
    assert_eq!(recovered.messages(a.id)[0].delivery, Delivery::Unknown);
}

#[test]
fn create_timing_delete_and_retarget_reviews_require_fresh_lifecycle_consent() {
    let mut f = fixture();
    let a = f.a.clone();
    let timing_id = paused(&mut f, &a, "Timing");
    let retarget_id = paused(&mut f, &a, "Retarget");
    let delete_id = paused(&mut f, &a, "Delete");
    let create = ScheduleForm {
        target: a.id,
        name: "New recurring",
        prompt: "fixture prompt",
        delay: "1",
        repeat: "10",
    };
    let timing = ScheduleTimingForm {
        id: timing_id,
        delay: "2",
        repeat: "10",
    };
    let retarget = ScheduleRetargetForm {
        schedule: retarget_id,
        target: f.b.id,
    };
    let old_create = ScheduleCreateReview::prepare(&f.state, &f.keys, &create, NOW).unwrap();
    let old_paused_create =
        ScheduleCreateReview::prepare_paused(&f.state, &f.keys, &create, NOW).unwrap();
    let old_timing = ScheduleTimingEditReview::prepare(&f.state, &f.keys, &timing, NOW).unwrap();
    let old_retarget = ScheduleRetargetReview::prepare(&f.state, &f.keys, retarget, NOW).unwrap();
    let old_retarget_id = old_retarget.id();
    let old_delete = ScheduleDeleteReview::prepare(&f.state, delete_id).unwrap();
    cycle(&mut f, a.id);
    let bytes = std::fs::read(f.store.path()).unwrap();
    let memory = serde_json::to_vec(&f.state).unwrap();
    assert!(matches!(
        f.store
            .confirm_schedule_create(&mut f.state, &f.keys, old_create, &create, NOW + 1, true),
        Err(Error::Conflict)
    ));
    unchanged(&f, &bytes, &memory);
    assert!(matches!(
        f.store.confirm_schedule_create_paused(
            &mut f.state,
            &f.keys,
            old_paused_create,
            &create,
            NOW + 1,
            true
        ),
        Err(Error::Conflict)
    ));
    unchanged(&f, &bytes, &memory);
    assert!(matches!(
        f.store.confirm_schedule_timing_edit(
            &mut f.state,
            &f.keys,
            old_timing,
            &timing,
            NOW + 1,
            true
        ),
        Err(Error::Conflict)
    ));
    unchanged(&f, &bytes, &memory);
    assert!(matches!(
        f.store.confirm_schedule_retarget(
            &mut f.state,
            &f.keys,
            old_retarget,
            retarget,
            NOW + 1,
            old_retarget_id
        ),
        Err(Error::Conflict)
    ));
    unchanged(&f, &bytes, &memory);
    assert!(matches!(
        f.store
            .confirm_schedule_delete(&mut f.state, old_delete, true),
        Err(Error::Conflict)
    ));
    unchanged(&f, &bytes, &memory);
    assert!(f.state.messages(a.id).is_empty());

    let create_review = ScheduleCreateReview::prepare(&f.state, &f.keys, &create, NOW + 1).unwrap();
    let created = f
        .store
        .confirm_schedule_create(&mut f.state, &f.keys, create_review, &create, NOW + 2, true)
        .unwrap();
    assert!(
        f.state
            .schedules
            .iter()
            .find(|s| s.id == created)
            .unwrap()
            .next_at_ms
            .is_some()
    );
    let paused_create =
        ScheduleCreateReview::prepare_paused(&f.state, &f.keys, &create, NOW + 1).unwrap();
    let paused_id = f
        .store
        .confirm_schedule_create_paused(
            &mut f.state,
            &f.keys,
            paused_create,
            &create,
            NOW + 2,
            true,
        )
        .unwrap();
    assert!(
        f.state
            .schedules
            .iter()
            .find(|s| s.id == paused_id)
            .unwrap()
            .next_at_ms
            .is_none()
    );
    let timing_review =
        ScheduleTimingEditReview::prepare(&f.state, &f.keys, &timing, NOW + 1).unwrap();
    f.store
        .confirm_schedule_timing_edit(&mut f.state, &f.keys, timing_review, &timing, NOW + 2, true)
        .unwrap();
    assert!(
        f.state
            .schedules
            .iter()
            .find(|s| s.id == timing_id)
            .unwrap()
            .next_at_ms
            .is_some()
    );
    let retarget_review =
        ScheduleRetargetReview::prepare(&f.state, &f.keys, retarget, NOW + 1).unwrap();
    let review_id = retarget_review.id();
    f.store
        .confirm_schedule_retarget(
            &mut f.state,
            &f.keys,
            retarget_review,
            retarget,
            NOW + 2,
            review_id,
        )
        .unwrap();
    let target = f
        .state
        .schedules
        .iter()
        .find(|s| s.id == retarget_id)
        .unwrap();
    assert_eq!(target.target.id, f.b.id);
    assert!(target.next_at_ms.is_none());
    let delete_review = ScheduleDeleteReview::prepare(&f.state, delete_id).unwrap();
    f.store
        .confirm_schedule_delete(&mut f.state, delete_review, true)
        .unwrap();
    assert!(!f.state.schedules.iter().any(|s| s.id == delete_id));
    assert!(f.state.messages(a.id).is_empty());
}

#[test]
fn retarget_destination_lifecycle_and_missing_target_cleanup_are_independent() {
    let mut f = fixture();
    let a = f.a.clone();
    let sid = paused(&mut f, &a, "Retarget destination");
    let b = f.b.clone();
    let form = ScheduleRetargetForm {
        schedule: sid,
        target: b.id,
    };
    let stale = ScheduleRetargetReview::prepare(&f.state, &f.keys, form, NOW).unwrap();
    let stale_id = stale.id();
    cycle(&mut f, b.id);
    let before = std::fs::read(f.store.path()).unwrap();
    let memory = serde_json::to_vec(&f.state).unwrap();
    assert!(matches!(
        f.store
            .confirm_schedule_retarget(&mut f.state, &f.keys, stale, form, NOW + 1, stale_id),
        Err(Error::Conflict)
    ));
    unchanged(&f, &before, &memory);
    let fresh = ScheduleRetargetReview::prepare(&f.state, &f.keys, form, NOW + 1).unwrap();
    let fresh_id = fresh.id();
    f.store
        .confirm_schedule_retarget(&mut f.state, &f.keys, fresh, form, NOW + 2, fresh_id)
        .unwrap();
    assert_eq!(f.state.schedules[0].target.id, b.id);
    assert!(f.state.schedules[0].next_at_ms.is_none());

    // Existing legacy semantics: a paused schedule whose target no longer
    // exists is still explicitly deletable. No current-route pin is invented.
    let missing = paused(&mut f, &a, "Historic missing target");
    f.state.accounts.retain(|row| row.id != a.id);
    f.store.save(&f.state).unwrap();
    let review = ScheduleDeleteReview::prepare(&f.state, missing).unwrap();
    f.store
        .confirm_schedule_delete(&mut f.state, review, true)
        .unwrap();
    assert!(f.state.schedules.iter().all(|s| s.id != missing));
}
