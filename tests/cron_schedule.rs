//! Source-backed bounded cron review and durable schedule lifecycle.
//! Synthetic local account/credentials only, no real provider.
use conclave::{
    Account, Credentials, Delivery, Error, Id, Provider, Snapshot, Store,
    schedule::{Outcome, Schedule, ScheduleCreateReview, ScheduleForm},
    schedule_cron::CronRule,
};
use std::process::Command;
fn ms(raw: &str) -> u64 {
    raw.parse::<jiff::Timestamp>().unwrap().as_millisecond() as u64
}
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
    let mut credentials = Credentials::default();
    credentials.set(id, "synthetic-only".into()).unwrap();
    (dir, store, s, credentials, id)
}
#[test]
fn cron_review_exact_slot_normalization_and_missed_no_catchup() {
    let (_dir, store, mut s, credentials, id) = fixture();
    let before = ms("2026-06-15T12:01:10Z");
    let slot = ms("2026-06-15T12:15:00Z");
    let mut form = ScheduleForm {
        target: id,
        name: "Cron",
        prompt: "fixture",
        delay: "ignored",
        repeat: "cron@*/15 * * * *[UTC]",
    };
    let review = ScheduleCreateReview::prepare(&s, &credentials, &form, before).unwrap();
    assert_eq!(review.candidate().next_at_ms, Some(slot));
    assert_eq!(review.first_slot_label(), "2026-06-15 12:15:00.000 UTC");
    assert!(
        review
            .candidate()
            .recurrence_label()
            .contains("Cron */15 * * * * [UTC]")
    );
    let bytes = std::fs::read(store.path()).unwrap();
    form.repeat = "cron@*/20 * * * *[UTC]";
    assert!(
        store
            .confirm_schedule_create(&mut s, &credentials, review, &form, before + 1, true)
            .is_err()
    );
    assert_eq!(std::fs::read(store.path()).unwrap(), bytes);
    form.repeat = "cron@*/15 * * * *[UTC]";
    let review = ScheduleCreateReview::prepare(&s, &credentials, &form, before).unwrap();
    form.repeat = "cron@  */15  * * * * [utc]";
    let sid = store
        .confirm_schedule_create(&mut s, &credentials, review, &form, before + 2, true)
        .unwrap();
    assert!(s.schedules[0].is_recurring());
    assert_eq!(s.schedules[0].next_at_ms, Some(slot));
    // Several missed periods produce just the original Missed row and next
    // slot strictly after now, no backlog and no transport.
    let now = ms("2026-06-15T12:50:00Z");
    assert!(
        store
            .claim_due(&mut s, sid, now, false, true)
            .unwrap()
            .is_none()
    );
    assert_eq!(s.schedules[0].history.len(), 1);
    assert_eq!(s.schedules[0].history[0].slot_ms, slot);
    assert_eq!(s.schedules[0].history[0].outcome, Outcome::Missed);
    assert_eq!(s.schedules[0].next_at_ms, Some(ms("2026-06-15T13:00:00Z")));
    assert!(s.messages(id).is_empty());
    let loaded = store.load().unwrap();
    assert_eq!(
        loaded.schedules[0].cron.as_ref().unwrap().expression(),
        "*/15 * * * *"
    );
    assert!(loaded.schedules[0].calendar_available());
}
#[test]
fn cron_gap_canonical_slot_manual_near_advance_and_stale_tzdb_recovery() {
    let (_dir, store, mut s, _credentials, id) = fixture();
    let before = ms("2026-03-07T12:00:00Z");
    let slot = ms("2026-03-08T07:00:00Z");
    let next = ms("2026-03-09T06:00:00Z");
    let rule = CronRule::parse("cron@0,15,30,45 2 * * *[America/New_York]").unwrap();
    let sid = s
        .add_schedule(
            Schedule::new_cron(
                s.account(id).unwrap().clone(),
                "Gap",
                "fixture",
                before,
                rule,
            )
            .unwrap(),
        )
        .unwrap();
    store.save(&s).unwrap();
    assert_eq!(s.schedules[0].next_at_ms, Some(slot));
    // Explicit near-slot manual run consumes the single collapsed gap-end
    // and changes only future cadence, not the pinned recurrence.
    let d = store
        .claim_manual(&mut s, sid, slot - 30_000, false, true)
        .unwrap();
    assert_eq!(s.schedules[0].next_at_ms, Some(next));
    assert!(s.schedules[0].history[0].manual);
    s.finish_schedule(sid, d.run, Err(Error::Cancelled), slot - 29_999)
        .unwrap();
    store.save(&s).unwrap();
    let d = store
        .claim_due(&mut s, sid, next, false, true)
        .unwrap()
        .unwrap();
    let mut raw = serde_json::to_value(&s).unwrap();
    raw["schedules"][0]["cron"]["tzdb_version"] = serde_json::json!("2000a");
    let mut stale: Snapshot = serde_json::from_value(raw).unwrap();
    stale.validate().unwrap();
    let later = stale.schedules[0].next_at_ms.unwrap();
    store.save(&stale).unwrap();
    let mut recovered = store.load().unwrap();
    assert!(recovered.schedules[0].next_at_ms.is_none());
    assert_eq!(recovered.schedules[0].history[1].id, d.run);
    assert_eq!(recovered.schedules[0].history[1].outcome, Outcome::Unknown);
    assert_eq!(
        recovered.messages(id).last().unwrap().delivery,
        Delivery::Unknown
    );
    assert!(recovered.resume_schedule(sid, later).is_err());
    assert!(
        recovered
            .claim_manual_schedule(sid, later, false, true)
            .is_err()
    );
    assert!(
        store
            .claim_due(&mut stale, sid, later, false, true)
            .unwrap()
            .is_none()
    );
    assert_eq!(stale.schedules[0].history.len(), 2);
    assert!(stale.schedules[0].next_at_ms.is_none());
}
#[test]
fn cron_alias_pending_and_forged_slot_never_create_extra_claim() {
    let (_dir, store, mut s, _credentials, id) = fixture();
    let mut alias = s.account(id).unwrap().clone();
    alias.id = Id::new_v4();
    alias.name = "Alias".into();
    let aid = alias.id;
    s.add_account(alias.clone()).unwrap();
    let rule = CronRule::parse("cron@*/15 * * * *[UTC]").unwrap();
    let before = ms("2026-06-15T12:01:10Z");
    let slot = ms("2026-06-15T12:15:00Z");
    let first = s
        .add_schedule(
            Schedule::new_cron(
                s.account(id).unwrap().clone(),
                "first",
                "fixture",
                before,
                rule.clone(),
            )
            .unwrap(),
        )
        .unwrap();
    let job = Schedule::new_cron(alias, "second", "fixture", before, rule).unwrap();
    let mut forged = job.clone();
    forged.next_at_ms = Some(slot + 1);
    assert!(forged.validate().is_err());
    forged = job.clone();
    forged.repeat_minutes = Some(2);
    assert!(forged.validate().is_err());
    let second = s.add_schedule(job).unwrap();
    store.save(&s).unwrap();
    assert!(
        store
            .claim_due(&mut s, first, slot, false, true)
            .unwrap()
            .is_some()
    );
    assert!(
        store
            .claim_due(&mut s, second, slot, false, true)
            .unwrap()
            .is_none()
    );
    assert_eq!(s.schedules[1].history[0].outcome, Outcome::Busy);
    assert_eq!(s.schedules[1].next_at_ms, Some(slot + 900_000));
    assert!(s.messages(aid).is_empty());
}
#[test]
fn cron_cli_local_create_edit_preserve_rule_and_invalid_no_write() {
    let (_dir, store, _s, _credentials, id) = fixture();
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
    let expression = "cron@0 9 * * MON-FRI[Europe/Berlin]";
    let good = run(&[
        "schedule-calendar",
        &id.to_string(),
        "Cron",
        expression,
        "fixture",
    ]);
    assert!(
        good.status.success(),
        "{}",
        String::from_utf8_lossy(&good.stderr)
    );
    let sid = String::from_utf8(good.stdout).unwrap().trim().to_owned();
    let bytes = std::fs::read(&path).unwrap();
    assert!(
        !run(&[
            "schedule-calendar",
            &id.to_string(),
            "Invalid",
            "cron@0 0 31 2 *[UTC]",
            "fixture"
        ])
        .status
        .success()
    );
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert!(
        run(&["schedule-edit", &sid, "Edited", "new fixture"])
            .status
            .success()
    );
    let loaded = Store::new(path).lock().unwrap().load().unwrap();
    assert_eq!(
        loaded.schedules[0].cron,
        Some(CronRule::parse(expression).unwrap())
    );
    assert!(loaded.schedules[0].next_at_ms.is_none());
    assert_eq!(loaded.schedules[0].prompt, "new fixture");
    assert!(loaded.messages(id).is_empty());
}

#[test]
fn recurrence_history_bound_precedes_calendar_slot_validation() {
    use conclave::schedule::Run;
    let (_dir, store, state, _credentials, id) = fixture();
    let account = state.account(id).unwrap().clone();
    let before = ms("2026-06-15T12:00:00Z");
    for mut schedule in [
        Schedule::new_cron(
            account.clone(),
            "Cron",
            "fixture",
            before,
            CronRule::parse("cron@* * * * *[UTC]").unwrap(),
        )
        .unwrap(),
        Schedule::new_zoned_calendar(
            account,
            "Calendar",
            "fixture",
            before,
            conclave::schedule_zone::ZonedCalendarRule::parse("daily@12:00[UTC]").unwrap(),
        )
        .unwrap(),
    ] {
        // Both share this canonical daily minute; exactly 50 rows remain
        // valid. No dispatch or network is involved.
        schedule.pause();
        schedule.history = (0..50)
            .map(|i| Run {
                id: Id::new_v4(),
                slot_ms: before + i * 86_400_000,
                decision_at_ms: None,
                finished_ms: Some(before + i * 86_400_000),
                outcome: Outcome::Missed,
                manual: false,
                archived_rule: None,
            })
            .collect();
        schedule.validate().unwrap();
        let mut extra = schedule.history.last().unwrap().clone();
        extra.id = Id::new_v4();
        extra.slot_ms += 1; // Invalid canonical timed slot.
        extra.finished_ms = Some(extra.slot_ms);
        schedule.history.push(extra);
        assert!(matches!(
            schedule.validate(),
            Err(Error::Invalid("schedule"))
        ));
        // Rejected local state cannot replace the original private workspace.
        let mut overlimit = state.clone();
        overlimit.schedules.push(schedule);
        let bytes = std::fs::read(store.path()).unwrap();
        assert!(matches!(
            store.save(&overlimit),
            Err(Error::Invalid("schedule"))
        ));
        assert_eq!(std::fs::read(store.path()).unwrap(), bytes);
    }
}
