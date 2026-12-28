//! Read-only local workspace preview; no automatic run or provider.
use conclave::{
    Account, Provider, Snapshot, schedule::Schedule, schedule_cron::CronRule,
    workspace_status::upcoming_schedules,
};
fn fixture() -> (Snapshot, Account) {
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
    state.add_account(account.clone()).unwrap();
    (state, account)
}
#[test]
fn upcoming_exact_slots_stable_ties_paused_excluded_and_read_only() {
    assert!(upcoming_schedules(&Snapshot::default(), 0).is_empty());
    let (mut state, account) = fixture();
    for (name, delay, repeat) in [
        ("later", 20, 30),
        ("paused", 1, 30),
        ("old-route", 5, 30),
        ("tie", 5, 30),
        ("pending", 1, 9),
        ("extra", 40, 30),
    ] {
        state
            .add_schedule(
                Schedule::new(account.clone(), name, "fixture", 0, delay, Some(repeat)).unwrap(),
            )
            .unwrap();
    }
    let paused = state.schedules[1].id;
    state.pause_schedule(paused).unwrap();
    // Create a durable-model local claim without ever admitting/dispatching
    // a worker. Its next recorded interval slot is 600,000 ms.
    let pending = state.schedules[4].id;
    let dispatch = state
        .claim_schedule(pending, 60_000, false, true)
        .unwrap()
        .unwrap();
    assert_eq!(dispatch.schedule, pending);
    state.schedules[2].target.model = "stale-model".into();
    let original = serde_json::to_vec(&state).unwrap();
    let rows = upcoming_schedules(&state, 350_000);
    assert_eq!(
        rows.iter().map(|r| r.name).collect::<Vec<_>>(),
        vec!["old-route", "tie", "pending"]
    );
    assert_eq!(
        rows.iter().map(|r| r.slot_ms).collect::<Vec<_>>(),
        vec![300_000, 300_000, 600_000]
    );
    assert!(rows[0].requires_review && rows[0].due_or_elapsed);
    assert!(!rows[1].requires_review && rows[1].due_or_elapsed);
    assert!(rows[2].pending && !rows[2].due_or_elapsed);
    assert_eq!(rows[0].slot_label(), "1970-01-01 00:05:00.000 UTC");
    assert_eq!(rows[0].target_name, "Fixture Dot");
    assert_eq!(serde_json::to_vec(&state).unwrap(), original);
}
#[test]
fn upcoming_stale_timezone_keeps_exact_recorded_slot_without_rearming() {
    let (mut state, account) = fixture();
    let now = "2026-06-15T12:00:00Z"
        .parse::<jiff::Timestamp>()
        .unwrap()
        .as_millisecond() as u64;
    let schedule = Schedule::new_cron(
        account,
        "Old DB",
        "fixture",
        now,
        CronRule::parse("cron@0 13 * * *[UTC]").unwrap(),
    )
    .unwrap();
    let slot = schedule.next_at_ms.unwrap();
    state.add_schedule(schedule).unwrap();
    let mut json = serde_json::to_value(&state).unwrap();
    json["schedules"][0]["cron"]["tzdb_version"] = serde_json::json!("2000a");
    let state: Snapshot = serde_json::from_value(json).unwrap();
    let rows = upcoming_schedules(&state, now);
    assert_eq!(rows.len(), 1);
    assert!(rows[0].requires_review && !rows[0].due_or_elapsed && !rows[0].pending);
    assert_eq!(rows[0].slot_ms, slot);
    assert_eq!(state.schedules[0].next_at_ms, Some(slot));
}
