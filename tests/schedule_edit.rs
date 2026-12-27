use conclave::{
    Account, Delivery, Provider, Snapshot, Store,
    schedule::{CalendarRule, Outcome, Schedule},
};

const MINUTE: u64 = 60_000;

fn fixture() -> (Snapshot, Account) {
    let mut state = Snapshot::default();
    let account = Account::new(
        "fixture",
        Provider::OpenAiCompatible,
        "http://127.0.0.1:1/v1",
        "mock",
    )
    .unwrap();
    state.add_account(account.clone()).unwrap();
    (state, account)
}

#[test]
fn edit_pauses_preserves_history_target_and_calendar_and_requires_explicit_resume() {
    let (mut state, account) = fixture();
    let rule = CalendarRule::parse_utc("daily@00:05Z").unwrap();
    let sid = state
        .add_schedule(Schedule::new_calendar(account.clone(), "job", "old", 0, rule).unwrap())
        .unwrap();
    let first = state
        .claim_schedule(sid, 5 * MINUTE, false, true)
        .unwrap()
        .unwrap();
    assert!(state.edit_schedule(sid, "name", "new").is_err());
    assert!(state.delete_schedule(sid).is_err());
    state.pause_schedule(sid).unwrap();
    assert!(state.delete_schedule(sid).is_err());
    assert!(state.edit_schedule(sid, "name", "new").is_err());

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.json");
    let store = Store::new(path).lock().unwrap();
    store.save(&state).unwrap();
    let mut state = store.load().unwrap(); // interrupted claim becomes Unknown
    assert_eq!(state.schedules[0].history[0].outcome, Outcome::Unknown);
    assert_eq!(state.messages(account.id)[0].delivery, Delivery::Unknown);
    assert_eq!(state.messages(account.id)[0].id, first.run);
    assert_eq!(state.messages(account.id)[0].text, "old");

    let original = serde_json::to_value(&state.schedules).unwrap();
    for (name, prompt) in [
        ("", "new"),
        ("\n\t", "new"),
        ("bad\nname", "new"),
        ("valid", ""),
        (&"x".repeat(121), "new"),
        ("valid", &"x".repeat(8001)),
    ] {
        assert!(state.edit_schedule(sid, name, prompt).is_err());
        assert_eq!(serde_json::to_value(&state.schedules).unwrap(), original);
    }

    state
        .edit_schedule(sid, " new name ", " revised prompt ")
        .unwrap();
    assert_eq!(state.schedules[0].name, "new name");
    assert_eq!(state.schedules[0].prompt, "revised prompt");
    assert_eq!(state.schedules[0].target, account);
    assert_eq!(state.schedules[0].calendar, Some(rule));
    assert_eq!(state.schedules[0].history[0].id, first.run);
    store.save(&state).unwrap();
    let mut state = store.load().unwrap();
    assert!(
        state
            .claim_schedule(sid, 2 * 1440 * MINUTE, false, true)
            .is_err()
    );
    assert!(
        state
            .claim_manual_schedule(sid, 2 * 1440 * MINUTE, false, true)
            .is_err()
    );
    state.account_mut(account.id).unwrap().model = "changed".into();
    assert!(state.resume_schedule(sid, 2 * 1440 * MINUTE).is_err());
    assert!(state.edit_schedule(sid, "stale", "stale").is_err());
    *state.account_mut(account.id).unwrap() = account.clone();
    state.resume_schedule(sid, 2 * 1440 * MINUTE).unwrap();
    let due = (2 * 1440 + 5) * MINUTE;
    assert_eq!(state.schedules[0].next_at_ms, Some(due));
    assert!(state.delete_schedule(sid).is_err());
    let second = state
        .claim_schedule(sid, due, false, true)
        .unwrap()
        .unwrap();
    assert_eq!(second.message.text, "revised prompt");
    assert_ne!(second.run, first.run);
    state
        .finish_schedule(sid, second.run, Err(conclave::Error::Transport), due)
        .unwrap();
    state.pause_schedule(sid).unwrap();
    state.delete_schedule(sid).unwrap();
    assert!(state.schedules.is_empty());
    assert_eq!(state.messages(account.id).len(), 2);
    store.save(&state).unwrap();
    assert!(store.load().unwrap().schedules.is_empty());
}

#[test]
fn unconsumed_once_requires_new_delay_but_consumed_once_cannot_be_rearmed() {
    let (mut state, account) = fixture();
    let sid = state
        .add_schedule(Schedule::new(account.clone(), "job", "old", 0, 1, None).unwrap())
        .unwrap();
    state.edit_schedule(sid, "edited", "new").unwrap();
    assert_eq!(state.schedules[0].next_at_ms, None);
    assert!(state.resume_schedule(sid, 20 * MINUTE).is_err());
    assert!(state.rearm_once_schedule(sid, 20 * MINUTE, 0).is_err());
    state.rearm_once_schedule(sid, 20 * MINUTE, 5).unwrap();
    assert_eq!(state.schedules[0].next_at_ms, Some(25 * MINUTE));
    assert!(state.rearm_once_schedule(sid, 20 * MINUTE, 5).is_err());
    let d = state
        .claim_schedule(sid, 25 * MINUTE, false, true)
        .unwrap()
        .unwrap();
    state
        .finish_schedule(sid, d.run, Err(conclave::Error::Transport), 25 * MINUTE)
        .unwrap();
    assert!(state.edit_schedule(sid, "edited again", "again").is_err());
    assert!(state.rearm_once_schedule(sid, 30 * MINUTE, 5).is_err());
    assert!(state.resume_schedule(sid, 30 * MINUTE).is_err());
    state.delete_schedule(sid).unwrap();
    assert_eq!(state.messages(account.id).len(), 1);
}

#[test]
fn cli_edit_persists_pause_and_tick_never_connects_to_fixture() {
    use std::{net::TcpListener, process::Command};
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let account = Account::new(
        "fixture",
        Provider::OpenAiCompatible,
        &format!("http://{}/v1", listener.local_addr().unwrap()),
        "mock",
    )
    .unwrap();
    let mut state = Snapshot::default();
    state.add_account(account.clone()).unwrap();
    let mut schedule = Schedule::new(account.clone(), "old", "old", 0, 1, Some(10)).unwrap();
    schedule.next_at_ms = Some(conclave::now_ms());
    let sid = state.add_schedule(schedule).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.json");
    {
        let store = Store::new(path.clone()).lock().unwrap();
        store.save(&state).unwrap();
    }
    let cmd = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_conclavectl"))
            .env("CONCLAVE_DATA_PATH", &path)
            .env("CONCLAVE_API_KEY", "local-fixture")
            .args(args)
            .output()
            .unwrap()
    };
    let sid = sid.to_string();
    let aid = account.id.to_string();
    assert!(
        !cmd(&["schedule-delete", &sid, "confirm-delete"])
            .status
            .success()
    );
    assert!(
        cmd(&["schedule-edit", &sid, "new", "revised"])
            .status
            .success()
    );
    let tick = cmd(&["schedule-tick", &aid]);
    assert!(
        tick.status.success(),
        "{}",
        String::from_utf8_lossy(&tick.stderr)
    );
    assert!(tick.stdout.is_empty());
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    assert!(!cmd(&["schedule-run-now", &sid]).status.success());
    let result = cmd(&["schedule-history", &sid]);
    assert!(result.status.success());
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&result.stdout).unwrap(),
        serde_json::json!([])
    );
    assert!(!cmd(&["schedule-delete", &sid]).status.success());
    assert!(
        cmd(&["schedule-delete", &sid, "confirm-delete"])
            .status
            .success()
    );
    assert!(
        Store::new(path)
            .lock()
            .unwrap()
            .load()
            .unwrap()
            .schedules
            .is_empty()
    );
}
