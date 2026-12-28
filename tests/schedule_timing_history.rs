//! Reviewed recurring timing changes preserve exact historical recurrence.
//! Local synthetic clock/claims only; no real provider.
use conclave::{
    Account, Credentials, Id, Provider, Snapshot, Store,
    schedule::{
        ArchivedRecurrence, CalendarRule, Outcome, Run, Schedule, ScheduleTimingEditReview,
        ScheduleTimingForm,
    },
    schedule_cron::CronRule,
};
fn ms(raw: &str) -> u64 {
    raw.parse::<jiff::Timestamp>().unwrap().as_millisecond() as u64
}
fn fixture() -> (tempfile::TempDir, Store, Snapshot, Credentials, Id) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut state = Snapshot::default();
    let mut a = Account::new(
        "Fixture Dot",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    a.remote_profile = Some("fixture-profile".into());
    a.remote_room = Some("fixture-room".into());
    let aid = a.id;
    state.add_account(a.clone()).unwrap();
    let original = CalendarRule::parse_utc("daily@09:30Z").unwrap();
    let sid = state
        .add_schedule(
            Schedule::new_calendar(
                a,
                "Morning",
                "Fixture prompt",
                ms("2026-06-15T08:00:00Z"),
                original,
            )
            .unwrap(),
        )
        .unwrap();
    let mut credentials = Credentials::default();
    credentials.set(aid, "synthetic-only".into()).unwrap();
    store.save(&state).unwrap();
    (dir, store, state, credentials, sid)
}
fn miss(store: &Store, state: &mut Snapshot, id: Id, now: u64) {
    assert!(
        store
            .claim_due(state, id, now, false, true)
            .unwrap()
            .is_none()
    );
    assert_eq!(
        state.schedules[0].history.last().unwrap().outcome,
        Outcome::Missed
    );
}
fn pause(store: &Store, state: &mut Snapshot, id: Id) {
    state.pause_schedule(id).unwrap();
    store.save(state).unwrap();
}
fn archive(mut run: Run, rule: ArchivedRecurrence) -> Run {
    run.archived_rule = Some(rule);
    run
}
#[test]
fn retiming_terminal_rows_keeps_ids_outcomes_slot_and_previous_rule_across_revisions() {
    let (_dir, store, mut state, credentials, id) = fixture();
    let old_slot = ms("2026-06-15T09:30:00Z");
    let now = old_slot + 120_000;
    miss(&store, &mut state, id, now);
    pause(&store, &mut state, id);
    let original = state.schedules[0].clone();
    let original_run = original.history[0].clone();
    assert_eq!(original_run.slot_ms, old_slot);
    assert_eq!(original_run.decision_at_ms, Some(now));
    assert!(original_run.archived_rule.is_none());
    let bytes = std::fs::read(store.path()).unwrap();
    let form = ScheduleTimingForm {
        id,
        delay: "",
        repeat: "cron@0 11 * * *[UTC]",
    };
    let review = ScheduleTimingEditReview::prepare(&state, &credentials, &form, now).unwrap();
    let expected = archive(
        original_run,
        ArchivedRecurrence::Calendar(original.calendar.unwrap()),
    );
    assert_eq!(review.original(), &original);
    assert_eq!(review.candidate().history, vec![expected.clone()]);
    assert_eq!(
        review.candidate().next_at_ms,
        Some(ms("2026-06-15T11:00:00Z"))
    );
    assert_eq!(review.candidate().prompt, original.prompt);
    assert_eq!(review.candidate().target, original.target);
    assert_eq!(review.candidate().id, id);
    assert_eq!(state.schedules[0], original);
    assert_eq!(std::fs::read(store.path()).unwrap(), bytes);
    store
        .confirm_schedule_timing_edit(&mut state, &credentials, review, &form, now + 1, true)
        .unwrap();
    assert_eq!(state.schedules[0].history, vec![expected.clone()]);
    assert_eq!(store.load().unwrap().schedules, state.schedules);
    // New cadence gets its own active row, while previous rows keep exact
    // historical alignment even when they cannot align to the new cron.
    let second_now = ms("2026-06-15T11:02:00Z");
    miss(&store, &mut state, id, second_now);
    assert_eq!(state.schedules[0].history[0], expected);
    let second = state.schedules[0].history[1].clone();
    assert!(second.archived_rule.is_none());
    pause(&store, &mut state, id);
    let next_form = ScheduleTimingForm {
        id,
        delay: "",
        repeat: "weekdays@13:00[Europe/Berlin]",
    };
    let old_cron = state.schedules[0].cron.clone().unwrap();
    let review =
        ScheduleTimingEditReview::prepare(&state, &credentials, &next_form, second_now).unwrap();
    let second = archive(second, ArchivedRecurrence::Cron(old_cron));
    assert_eq!(
        review.candidate().history,
        vec![expected.clone(), second.clone()]
    );
    assert!(review.candidate().next_at_ms.unwrap() > second_now);
    store
        .confirm_schedule_timing_edit(
            &mut state,
            &credentials,
            review,
            &next_form,
            second_now,
            true,
        )
        .unwrap();
    assert_eq!(
        store.load().unwrap().schedules[0].history,
        vec![expected, second]
    );
    assert!(state.messages(original.target.id).is_empty());
}
#[test]
fn history_timing_edit_rejects_once_pending_clock_rollback_changed_review_and_old_archive_tamper() {
    let (_dir, store, mut state, credentials, id) = fixture();
    let slot = ms("2026-06-15T09:30:00Z");
    let now = slot + 120_000;
    miss(&store, &mut state, id, now);
    pause(&store, &mut state, id);
    let old = state.schedules[0].clone();
    let baseline = std::fs::read(store.path()).unwrap();
    let good = ScheduleTimingForm {
        id,
        delay: "5",
        repeat: "30",
    };
    for rule in ["", "once@2026-06-16T00:00:00Z"] {
        let form = ScheduleTimingForm {
            id,
            delay: "5",
            repeat: rule,
        };
        assert!(ScheduleTimingEditReview::prepare(&state, &credentials, &form, now).is_err());
    }
    assert!(ScheduleTimingEditReview::prepare(&state, &credentials, &good, now - 1).is_err());
    let review = ScheduleTimingEditReview::prepare(&state, &credentials, &good, now + 100).unwrap();
    assert!(
        store
            .confirm_schedule_timing_edit(&mut state, &credentials, review, &good, now + 99, true)
            .is_err()
    );
    assert_eq!(state.schedules[0], old);
    assert_eq!(std::fs::read(store.path()).unwrap(), baseline);
    let mut pending = state.clone();
    pending.schedules[0].history[0].outcome = Outcome::Claimed;
    pending.schedules[0].history[0].finished_ms = None;
    assert!(ScheduleTimingEditReview::prepare(&pending, &credentials, &good, now).is_err());
    // An ambiguous terminal result remains Unknown, never an instruction
    // to retry the old slot. A reviewed distinct future recurring slot is
    // still permissible, and cancelling that review writes nothing.
    let mut unknown = state.clone();
    unknown.schedules[0].history[0].outcome = Outcome::Unknown;
    let review = ScheduleTimingEditReview::prepare(&unknown, &credentials, &good, now).unwrap();
    assert_eq!(review.candidate().history[0].outcome, Outcome::Unknown);
    assert!(review.candidate().next_at_ms.unwrap() > now);
    drop(review);
    assert_eq!(std::fs::read(store.path()).unwrap(), baseline);
    // Once history cannot be converted into recurrence either.
    let mut once = state.clone();
    once.schedules[0].calendar = None;
    assert!(ScheduleTimingEditReview::prepare(&once, &credentials, &good, now).is_err());
    // Explicit review rejects mutated historical rows, even terminal ones.
    let review = ScheduleTimingEditReview::prepare(&state, &credentials, &good, now).unwrap();
    let mut changed = state.clone();
    changed.schedules[0].history[0].outcome = Outcome::Busy;
    assert!(
        store
            .confirm_schedule_timing_edit(&mut changed, &credentials, review, &good, now, true)
            .is_err()
    );
    assert_eq!(std::fs::read(store.path()).unwrap(), baseline);
    let review = ScheduleTimingEditReview::prepare(&state, &credentials, &good, now).unwrap();
    store
        .confirm_schedule_timing_edit(&mut state, &credentials, review, &good, now, true)
        .unwrap();
    let mut forged = state.schedules[0].clone();
    forged.history[0].archived_rule = Some(ArchivedRecurrence::Calendar(
        CalendarRule::parse_utc("daily@09:31Z").unwrap(),
    ));
    assert!(forged.validate().is_err());
    forged = state.schedules[0].clone();
    forged.history[0].outcome = Outcome::Claimed;
    forged.history[0].finished_ms = None;
    assert!(forged.validate().is_err());
    forged = state.schedules[0].clone();
    forged.repeat_minutes = None;
    forged.next_at_ms = None;
    assert!(forged.validate().is_err());
    // Archive entries are a prefix, not interchangeable with active rows.
    forged = state.schedules[0].clone();
    let mut early = forged.history[0].clone();
    early.id = Id::new_v4();
    early.slot_ms -= 60_000;
    early.archived_rule = None;
    forged.history.insert(0, early);
    assert!(forged.validate().is_err());
}
#[test]
fn archived_tzdb_is_history_only_and_retention_prunes_terminal_prefix() {
    let (_dir, store, mut state, credentials, id) = fixture();
    let now = ms("2026-06-15T08:00:00Z");
    // Populate exactly 50 canonical rows under a pinned cron. Older fixture
    // has no archived field, proving backwards-compatible active history.
    let mut schedule = Schedule::new_cron(
        state.schedules[0].target.clone(),
        "Fixture",
        "Prompt",
        now,
        CronRule::parse("cron@0 9 * * *[UTC]").unwrap(),
    )
    .unwrap();
    schedule.id = id;
    schedule.pause();
    let first = ms("2026-04-26T09:00:00Z");
    schedule.history = (0..50)
        .map(|i| Run {
            id: Id::new_v4(),
            slot_ms: first + i * 86_400_000,
            decision_at_ms: None,
            finished_ms: Some(first + i * 86_400_000),
            outcome: Outcome::Missed,
            manual: false,
            archived_rule: None,
        })
        .collect();
    schedule.validate().unwrap();
    let mut raw = serde_json::to_value(&schedule).unwrap();
    assert!(raw["history"][0].get("archived_rule").is_none());
    schedule = serde_json::from_value(raw.clone()).unwrap();
    state.schedules[0] = schedule.clone();
    store.save(&state).unwrap();
    let first_id = schedule.history[0].id;
    let second_id = schedule.history[1].id;
    let form = ScheduleTimingForm {
        id,
        delay: "5",
        repeat: "30",
    };
    let review = ScheduleTimingEditReview::prepare(&state, &credentials, &form, now).unwrap();
    let candidate = review.candidate().clone();
    assert_eq!(candidate.history.len(), 50);
    assert!(
        candidate
            .history
            .iter()
            .all(|r| matches!(r.archived_rule, Some(ArchivedRecurrence::Cron(_))))
    );
    store
        .confirm_schedule_timing_edit(&mut state, &credentials, review, &form, now, true)
        .unwrap();
    // Old DB version is valid historical evidence, never an active rule.
    raw = serde_json::to_value(&state).unwrap();
    raw["schedules"][0]["history"][0]["archived_rule"]["rule"]["tzdb_version"] =
        serde_json::json!("2000a");
    let stale: Snapshot = serde_json::from_value(raw).unwrap();
    stale.validate().unwrap();
    assert!(stale.schedules[0].calendar_available());
    store.save(&stale).unwrap();
    state = store.load().unwrap();
    let due = state.schedules[0].next_at_ms.unwrap();
    miss(&store, &mut state, id, due + 120_000);
    assert_eq!(state.schedules[0].history.len(), 50);
    assert!(!state.schedules[0].history.iter().any(|r| r.id == first_id));
    assert_eq!(state.schedules[0].history[0].id, second_id);
    assert!(
        state.schedules[0]
            .history
            .last()
            .unwrap()
            .archived_rule
            .is_none()
    );
    state.validate().unwrap();
}
