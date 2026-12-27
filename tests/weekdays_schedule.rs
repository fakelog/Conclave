//! Source-backed weekdays UTC rule, local review and CLI. No provider request.
use conclave::{
    Account, Credentials, Provider, Snapshot, Store,
    schedule::{CalendarRule, ScheduleCreateReview, ScheduleForm},
};
use std::process::Command;

#[test]
fn weekdays_review_exact_monday_slot_and_cli_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let account = Account::new("Fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    let mut account = account;
    account.remote_profile = Some("fixture-profile".into());
    account.remote_room = Some("fixture-room".into());
    let id = account.id;
    let mut s = Snapshot::default();
    s.add_account(account).unwrap();
    let mut credentials = Credentials::default();
    credentials.set(id, "local-fixture".into()).unwrap();
    let store = Store::new(path.clone()).lock().unwrap();
    store.save(&s).unwrap();
    let baseline = std::fs::read(&path).unwrap();
    let saturday = 2 * 86_400_000;
    let monday = 4 * 86_400_000 + 570 * 60_000;
    let mut form = ScheduleForm {
        target: id,
        name: "Weekdays",
        prompt: "fixture",
        delay: "not used",
        repeat: "weekdays@09:30Z",
    };
    let review = ScheduleCreateReview::prepare(&s, &credentials, &form, saturday).unwrap();
    assert_eq!(review.candidate().next_at_ms, Some(monday));
    assert_eq!(review.first_slot_label(), "1970-01-05 09:30:00.000 UTC");
    assert_eq!(
        review.candidate().recurrence_label(),
        "Weekdays Mon–Fri 09:30 UTC"
    );
    form.repeat = "daily@09:30Z";
    assert!(
        store
            .confirm_schedule_create(&mut s, &credentials, review, &form, saturday + 1, true)
            .is_err()
    );
    assert_eq!(std::fs::read(&path).unwrap(), baseline);
    form.repeat = "weekdays@09:30Z";
    let review = ScheduleCreateReview::prepare(&s, &credentials, &form, saturday).unwrap();
    store
        .confirm_schedule_create(&mut s, &credentials, review, &form, saturday + 1, true)
        .unwrap();
    let loaded = store.load().unwrap();
    assert_eq!(loaded.schedules[0].next_at_ms, Some(monday));
    assert_eq!(
        loaded.schedules[0].calendar,
        Some(CalendarRule::WeekdaysUtc {
            hour: 9,
            minute: 30
        })
    );
    assert!(loaded.messages(id).is_empty());
    assert!(String::from_utf8_lossy(&std::fs::read(&path).unwrap()).contains("\"weekdays_utc\""));
    drop(store);
    let before = conclave::now_ms();
    let run = |rule: &str| {
        Command::new(env!("CARGO_BIN_EXE_conclavectl"))
            .env("CONCLAVE_DATA_PATH", &path)
            .env_remove("CONCLAVE_API_KEY")
            .args([
                "schedule-calendar",
                &id.to_string(),
                "CLI weekday",
                rule,
                "fixture",
            ])
            .output()
            .unwrap()
    };
    let good = run("weekdays@23:59Z");
    assert!(
        good.status.success(),
        "{}",
        String::from_utf8_lossy(&good.stderr)
    );
    let bytes = std::fs::read(&path).unwrap();
    assert!(!run("weekdays@23:59").status.success());
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    let state = Store::new(path).lock().unwrap().load().unwrap();
    assert_eq!(state.schedules.len(), 2);
    let cli = &state.schedules[1];
    let slot = cli.next_at_ms.unwrap();
    assert!(slot > before);
    assert_eq!(
        CalendarRule::parse_utc("weekdays@23:59Z")
            .unwrap()
            .next_after(slot - 1)
            .unwrap(),
        slot
    );
    assert!(state.messages(id).is_empty());
}
