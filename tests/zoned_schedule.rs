//! Actual bundled IANA schedule persistence/review and stale version refusal.
//! Synthetic local accounts only. Never contacts a provider.
use conclave::{
    Account, Credentials, Delivery, Error, Provider, Snapshot, Store,
    schedule::{Outcome, Schedule, ScheduleCreateReview, ScheduleForm},
    schedule_zone::ZonedCalendarRule,
};
use std::process::Command;

fn ms(raw: &str) -> u64 {
    raw.parse::<jiff::Timestamp>().unwrap().as_millisecond() as u64
}
fn fixture() -> (
    tempfile::TempDir,
    Store,
    Snapshot,
    Credentials,
    conclave::Id,
) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut state = Snapshot::default();
    let mut account = Account::new(
        "Fixture Dot",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    account.remote_profile = Some("fixture-profile".into());
    account.remote_room = Some("fixture-room".into());
    let aid = account.id;
    state.add_account(account).unwrap();
    store.save(&state).unwrap();
    let mut credentials = Credentials::default();
    credentials.set(aid, "fixture-only".into()).unwrap();
    (dir, store, state, credentials, aid)
}
#[test]
fn zoned_review_pins_exact_gap_end_and_manual_consumes_no_second_slot() {
    let (_dir, store, mut state, credentials, aid) = fixture();
    let before = ms("2024-03-09T12:00:00Z");
    let slot = ms("2024-03-10T07:00:00Z");
    let next = ms("2024-03-11T06:30:00Z");
    let mut form = ScheduleForm {
        target: aid,
        name: "Zone",
        prompt: "fixture",
        delay: "ignored",
        repeat: "daily@02:30[America/New_York]",
    };
    let review = ScheduleCreateReview::prepare(&state, &credentials, &form, before).unwrap();
    assert_eq!(review.candidate().next_at_ms, Some(slot));
    assert_eq!(review.first_slot_label(), "2024-03-10 07:00:00.000 UTC");
    assert!(
        review
            .candidate()
            .recurrence_label()
            .contains("America/New_York")
    );
    let baseline = std::fs::read(store.path()).unwrap();
    form.repeat = "daily@02:30[Europe/Berlin]";
    assert!(
        store
            .confirm_schedule_create(&mut state, &credentials, review, &form, before + 1, true)
            .is_err()
    );
    assert_eq!(std::fs::read(store.path()).unwrap(), baseline);
    form.repeat = "daily@02:30[America/New_York]";
    let review = ScheduleCreateReview::prepare(&state, &credentials, &form, before).unwrap();
    let sid = store
        .confirm_schedule_create(&mut state, &credentials, review, &form, before + 1, true)
        .unwrap();
    // Explicit near-slot manual send consumes the one canonical gap-end slot.
    let d = store
        .claim_manual(&mut state, sid, slot - 30_000, false, true)
        .unwrap();
    assert_eq!(state.schedules[0].next_at_ms, Some(next));
    assert!(state.schedules[0].history[0].manual);
    state
        .finish_schedule(sid, d.run, Err(Error::Cancelled), slot - 29_999)
        .unwrap();
    store.save(&state).unwrap();
    let loaded = store.load().unwrap();
    assert_eq!(loaded.schedules[0].next_at_ms, Some(next));
    assert_eq!(loaded.schedules[0].history[0].outcome, Outcome::Unknown);
    assert!(!loaded.schedules[0].due(slot));
}
#[test]
fn older_tzdb_preserves_history_and_recovery_pauses_without_new_claim() {
    let (_dir, store, mut s, _credentials, aid) = fixture();
    let before = ms("2024-11-02T12:00:00Z");
    let slot = ms("2024-11-03T05:30:00Z");
    let a = s.account(aid).unwrap().clone();
    let rule = ZonedCalendarRule::parse("daily@01:30[America/New_York]").unwrap();
    let sid = s
        .add_schedule(Schedule::new_zoned_calendar(a, "Old zone", "fixture", before, rule).unwrap())
        .unwrap();
    let dispatch = store
        .claim_due(&mut s, sid, slot, false, true)
        .unwrap()
        .unwrap();
    let run = dispatch.run;
    let mut raw = serde_json::to_value(&s).unwrap();
    raw["schedules"][0]["zoned_calendar"]["tzdb_version"] = serde_json::json!("2000a");
    let mut stale: Snapshot = serde_json::from_value(raw).unwrap();
    stale.validate().unwrap(); // do not destroy an old workspace/history
    assert!(!stale.schedules[0].calendar_available());
    let next = stale.schedules[0].next_at_ms.unwrap();
    store.save(&stale).unwrap();
    let loaded = store.load().unwrap();
    assert!(loaded.schedules[0].next_at_ms.is_none());
    assert_eq!(loaded.schedules[0].history[0].id, run);
    assert_eq!(loaded.schedules[0].history[0].outcome, Outcome::Unknown);
    assert_eq!(loaded.messages(aid)[0].delivery, Delivery::Unknown);
    let mut recovered = loaded;
    assert!(recovered.resume_schedule(sid, next).is_err());
    assert!(
        recovered
            .claim_manual_schedule(sid, next, false, true)
            .is_err()
    );
    // A caller with an unrecovered snapshot is also fail-closed before claim.
    assert!(
        store
            .claim_due(&mut stale, sid, next, false, true)
            .unwrap()
            .is_none()
    );
    assert!(stale.schedules[0].next_at_ms.is_none());
    assert_eq!(stale.schedules[0].history.len(), 1);
    assert_eq!(stale.messages(aid).len(), 1);
}
#[test]
fn zoned_calendar_cli_roundtrip_no_provider() {
    let (_dir, store, s, _credentials, aid) = fixture();
    let path = store.path().to_owned();
    drop(store);
    let run = |rule: &str| {
        Command::new(env!("CARGO_BIN_EXE_conclavectl"))
            .env("CONCLAVE_DATA_PATH", &path)
            .env_remove("CONCLAVE_API_KEY")
            .args([
                "schedule-calendar",
                &aid.to_string(),
                "CLI IANA",
                rule,
                "fixture",
            ])
            .output()
            .unwrap()
    };
    let output = run("weekdays@09:30[Europe/Berlin]");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let bytes = std::fs::read(&path).unwrap();
    assert!(!run("weekdays@09:30[+02:00]").status.success());
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    let loaded = Store::new(path).lock().unwrap().load().unwrap();
    let rule = loaded.schedules[0].zoned_calendar.as_ref().unwrap();
    assert_eq!(rule.timezone(), "Europe/Berlin");
    assert!(rule.database_current());
    assert_eq!(loaded.accounts, s.accounts);
    assert!(loaded.messages(aid).is_empty());
}
