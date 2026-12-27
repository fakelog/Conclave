//! Strict absolute one-time review, local persistence and no replay.
//! Synthetic accounts only, no provider contact.
use conclave::{
    Account, Credentials, Delivery, Id, Provider, Snapshot, Store,
    schedule::{Outcome, Schedule, ScheduleCreateReview, ScheduleForm},
    schedule_once::AbsoluteOnce,
};
use std::process::Command;

const RULE: &str = "once@2027-01-04T09:30:00.123+05:00";
fn fixture() -> (tempfile::TempDir, Store, Snapshot, Credentials, Id) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut s = Snapshot::default();
    let mut a = Account::new(
        "Fixture Dot",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    a.remote_profile = Some("fixture-profile".into());
    a.remote_room = Some("fixture-room".into());
    let id = a.id;
    s.add_account(a).unwrap();
    store.save(&s).unwrap();
    let mut c = Credentials::default();
    c.set(id, "synthetic-only".into()).unwrap();
    (dir, store, s, c, id)
}
fn form(id: Id) -> ScheduleForm<'static> {
    ScheduleForm {
        target: id,
        name: "Exact once",
        prompt: "fixture prompt",
        delay: "ignored",
        repeat: RULE,
    }
}
#[test]
fn absolute_review_fixed_utc_slot_and_expiry_no_shift() {
    let (_dir, store, mut s, credentials, id) = fixture();
    let at = AbsoluteOnce::parse(RULE).unwrap();
    let slot = at.timestamp_ms();
    let mut form = form(id);
    let before = slot - 3_600_000;
    let review = ScheduleCreateReview::prepare(&s, &credentials, &form, before).unwrap();
    assert_eq!(review.candidate().absolute_once, Some(at));
    assert_eq!(review.first_slot_label(), "2027-01-04 04:30:00.123 UTC");
    assert_eq!(
        review.candidate().recurrence_label(),
        "Once at 2027-01-04 04:30:00.123 UTC"
    );
    let baseline = std::fs::read(store.path()).unwrap();
    form.repeat = "once@2027-01-04T04:30:00.124Z";
    assert!(
        store
            .confirm_schedule_create(&mut s, &credentials, review, &form, before + 1, true)
            .is_err()
    );
    assert_eq!(std::fs::read(store.path()).unwrap(), baseline);
    form.repeat = RULE;
    let review = ScheduleCreateReview::prepare(&s, &credentials, &form, before).unwrap();
    assert!(
        store
            .confirm_schedule_create(&mut s, &credentials, review, &form, slot, true)
            .is_err()
    );
    assert_eq!(std::fs::read(store.path()).unwrap(), baseline);
    assert!(ScheduleCreateReview::prepare(&s, &credentials, &form, slot).is_err());
    let review = ScheduleCreateReview::prepare(&s, &credentials, &form, before).unwrap();
    // Equivalent explicit offset is the same exact reviewed UTC instant.
    form.repeat = "once@2027-01-04T04:30:00.123Z";
    store
        .confirm_schedule_create(&mut s, &credentials, review, &form, before + 100, true)
        .unwrap();
    let loaded = store.load().unwrap();
    assert_eq!(loaded.schedules[0].absolute_once, Some(at));
    assert_eq!(loaded.schedules[0].next_at_ms, Some(slot));
    assert!(!loaded.schedules[0].is_recurring());
    assert!(loaded.messages(id).is_empty());
}
#[test]
fn absolute_pause_resume_only_same_future_instant_and_consumed_unknown_no_replay() {
    let (_dir, store, mut s, _credentials, id) = fixture();
    let instant = AbsoluteOnce::parse(RULE).unwrap();
    let at = instant.timestamp_ms();
    let job = Schedule::new_absolute_once(
        s.account(id).unwrap().clone(),
        "once",
        "fixture",
        at - 86_400_000,
        instant,
    )
    .unwrap();
    let sid = s.add_schedule(job).unwrap();
    store.save(&s).unwrap();
    s.pause_schedule(sid).unwrap();
    store.save(&s).unwrap();
    let mut s = store.load().unwrap();
    assert_eq!(s.schedules[0].absolute_once, Some(instant));
    assert!(s.schedules[0].can_resume_absolute(at - 1));
    assert!(!s.schedules[0].can_resume_absolute(at));
    let snapshot = std::fs::read(store.path()).unwrap();
    assert!(s.rearm_once_schedule(sid, at - 3_600_000, 5).is_err());
    assert!(s.resume_schedule(sid, at).is_err());
    assert_eq!(std::fs::read(store.path()).unwrap(), snapshot);
    s.resume_schedule(sid, at - 3_600_000).unwrap();
    store.save(&s).unwrap();
    assert_eq!(s.schedules[0].next_at_ms, Some(at));
    let snapshot = std::fs::read(store.path()).unwrap();
    assert!(
        store
            .claim_manual(&mut s, sid, at - 1, false, true)
            .is_err()
    );
    assert_eq!(std::fs::read(store.path()).unwrap(), snapshot);
    assert!(s.messages(id).is_empty());
    let dispatch = store
        .claim_due(&mut s, sid, at + 100, false, true)
        .unwrap()
        .unwrap();
    assert_eq!(s.schedules[0].history[0].slot_ms, at);
    assert!(!s.schedules[0].history[0].manual);
    assert!(s.schedules[0].next_at_ms.is_none());
    // Restart after uncertain already-issued exact slot: never replay.
    let mut s = store.load().unwrap();
    assert_eq!(s.schedules[0].history[0].id, dispatch.run);
    assert_eq!(s.schedules[0].history[0].outcome, Outcome::Unknown);
    assert_eq!(s.messages(id)[0].delivery, Delivery::Unknown);
    assert!(!s.schedules[0].due(at + 200));
    assert!(s.resume_schedule(sid, at - 1).is_err());
    assert!(s.rearm_once_schedule(sid, at - 1, 5).is_err());
    assert!(s.claim_manual_schedule(sid, at + 200, false, true).is_err());
}
#[test]
fn absolute_missed_slot_and_forged_modes_are_not_dispatched() {
    let (_dir, store, mut s, _credentials, id) = fixture();
    let instant = AbsoluteOnce::parse(RULE).unwrap();
    let at = instant.timestamp_ms();
    let job = Schedule::new_absolute_once(
        s.account(id).unwrap().clone(),
        "once",
        "fixture",
        at - 10_000,
        instant,
    )
    .unwrap();
    for change in 0..3 {
        let mut forged = job.clone();
        match change {
            0 => forged.next_at_ms = Some(at + 1),
            1 => forged.repeat_minutes = Some(2),
            _ => {
                forged.calendar =
                    Some(conclave::schedule::CalendarRule::parse_utc("daily@09:30Z").unwrap())
            }
        }
        assert!(forged.validate().is_err());
    }
    let sid = s.add_schedule(job).unwrap();
    store.save(&s).unwrap();
    assert!(
        store
            .claim_due(&mut s, sid, at + 60_001, false, true)
            .unwrap()
            .is_none()
    );
    assert_eq!(s.schedules[0].history[0].outcome, Outcome::Missed);
    assert_eq!(s.schedules[0].history[0].slot_ms, at);
    assert!(s.schedules[0].next_at_ms.is_none());
    assert!(s.messages(id).is_empty());
    assert!(s.resume_schedule(sid, at - 1).is_err());
    let mut raw = serde_json::to_value(&s).unwrap();
    raw["schedules"][0]["history"][0]["manual"] = serde_json::json!(true);
    let forged: Snapshot = serde_json::from_value(raw).unwrap();
    assert!(forged.validate().is_err());
}
#[test]
fn absolute_once_alias_pending_consumes_busy_without_transport() {
    let (_dir, store, mut s, _credentials, id) = fixture();
    let mut alias = s.account(id).unwrap().clone();
    alias.id = Id::new_v4();
    alias.name = "Alias".into();
    let alias_id = alias.id;
    s.add_account(alias.clone()).unwrap();
    let instant = AbsoluteOnce::parse(RULE).unwrap();
    let at = instant.timestamp_ms();
    let first = s
        .add_schedule(
            Schedule::new_absolute_once(
                s.account(id).unwrap().clone(),
                "first",
                "fixture",
                at - 10_000,
                instant,
            )
            .unwrap(),
        )
        .unwrap();
    let second = s
        .add_schedule(
            Schedule::new_absolute_once(alias, "second", "fixture", at - 10_000, instant).unwrap(),
        )
        .unwrap();
    store.save(&s).unwrap();
    assert!(
        store
            .claim_due(&mut s, first, at, false, true)
            .unwrap()
            .is_some()
    );
    assert!(
        store
            .claim_due(&mut s, second, at, false, true)
            .unwrap()
            .is_none()
    );
    assert_eq!(s.schedules[1].history[0].outcome, Outcome::Busy);
    assert!(s.schedules[1].next_at_ms.is_none());
    assert!(s.messages(alias_id).is_empty());
}
#[test]
fn absolute_cli_local_create_pause_resume_and_manual_refusal() {
    let (_dir, store, _s, _c, id) = fixture();
    let path = store.path().to_owned();
    drop(store);
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_conclavectl"))
            .env("CONCLAVE_DATA_PATH", &path)
            .env_remove("CONCLAVE_API_KEY")
            .args(args)
            .output()
            .unwrap()
    };
    let rule = "once@2099-01-01T09:30:00+05:00";
    let output = run(&[
        "schedule-calendar",
        &id.to_string(),
        "Absolute CLI",
        rule,
        "fixture",
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let sid = String::from_utf8(output.stdout).unwrap().trim().to_owned();
    let slot = AbsoluteOnce::parse(rule).unwrap().timestamp_ms();
    let bytes = std::fs::read(&path).unwrap();
    assert!(!run(&["schedule-run-now", &sid]).status.success());
    assert!(
        !run(&[
            "schedule-calendar",
            &id.to_string(),
            "Past",
            "once@2000-01-01T00:00:00Z",
            "fixture"
        ])
        .status
        .success()
    );
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert!(run(&["schedule-pause", &sid]).status.success());
    let bytes = std::fs::read(&path).unwrap();
    assert!(!run(&["schedule-rearm-once", &sid, "3"]).status.success());
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert!(run(&["schedule-resume", &sid]).status.success());
    let loaded = Store::new(path).lock().unwrap().load().unwrap();
    assert_eq!(loaded.schedules[0].next_at_ms, Some(slot));
    assert!(loaded.messages(id).is_empty());
}
