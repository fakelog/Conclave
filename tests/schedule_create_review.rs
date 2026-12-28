//! Local source-backed schedule editor review. No transport or real credentials.
use conclave::{
    Account, Credentials, Error, Id, Provider, RoomMode, Snapshot, Store,
    schedule::{CalendarRule, ScheduleCreateReview, ScheduleForm},
};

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
    a.dot_account_id = Some("fixture-workspace".into());
    let id = a.id;
    state.add_account(a).unwrap();
    store.save(&state).unwrap();
    let mut credentials = Credentials::default();
    credentials
        .set(id, "fixture-never-persisted".into())
        .unwrap();
    (dir, store, state, credentials, id)
}
fn form(id: Id) -> ScheduleForm<'static> {
    ScheduleForm {
        target: id,
        name: "Afternoon fixture",
        prompt: "Exact local prompt",
        delay: "2",
        repeat: "10",
    }
}
#[test]
fn reviewed_schedule_keeps_exact_first_slot_and_durable_no_secret() {
    let (_dir, store, mut s, credentials, id) = fixture();
    let form = form(id);
    let now = 1_000;
    let bytes = std::fs::read(store.path()).unwrap();
    let review = ScheduleCreateReview::prepare(&s, &credentials, &form, now).unwrap();
    assert_eq!(review.candidate().next_at_ms, Some(121_000));
    assert_eq!(review.first_slot_label(), "1970-01-01 00:02:01.000 UTC");
    assert!(review.credential_available());
    assert!(s.schedules.is_empty());
    assert_eq!(std::fs::read(store.path()).unwrap(), bytes);
    assert!(matches!(
        store.confirm_schedule_create(&mut s, &credentials, review, &form, now + 1, false),
        Err(Error::Conflict)
    ));
    assert_eq!(std::fs::read(store.path()).unwrap(), bytes);
    let review = ScheduleCreateReview::prepare(&s, &credentials, &form, now).unwrap();
    let expected_id = review.candidate().id;
    let actual = store
        .confirm_schedule_create(&mut s, &credentials, review, &form, now + 50, true)
        .unwrap();
    assert_eq!(actual, expected_id);
    let loaded = store.load().unwrap();
    assert_eq!(loaded.schedules.len(), 1);
    let schedule = &loaded.schedules[0];
    assert_eq!(schedule.next_at_ms, Some(121_000));
    assert_eq!(schedule.target, *loaded.account(id).unwrap());
    assert_eq!(schedule.prompt, "Exact local prompt");
    assert!(schedule.history.is_empty());
    assert!(loaded.messages(id).is_empty());
    assert!(
        !String::from_utf8_lossy(&std::fs::read(store.path()).unwrap())
            .contains("fixture-never-persisted")
    );
}

#[test]
fn stale_input_scope_and_credential_cannot_enable_any_schedule() {
    for scenario in 0..7 {
        let (_dir, store, mut s, mut credentials, id) = fixture();
        let mut form = form(id);
        let prepared = ScheduleCreateReview::prepare(&s, &credentials, &form, 1_000).unwrap();
        let now = match scenario {
            0 => {
                form.prompt = "Changed prompt";
                2_000
            }
            1 => {
                form.repeat = "11";
                2_000
            }
            2 => {
                form.target = Id::new_v4();
                2_000
            }
            3 => {
                s.account_mut(id).unwrap().remote_room = Some("another-room".into());
                2_000
            }
            4 => {
                credentials.set(id, "changed-fixture".into()).unwrap();
                credentials
                    .set(id, "fixture-never-persisted".into())
                    .unwrap();
                2_000
            }
            5 => {
                s.create_owned_room("group", vec![id], RoomMode::Manual)
                    .unwrap();
                2_000
            }
            _ => 121_000, // never silently shift a reviewed elapsed slot
        };
        store.save(&s).unwrap();
        let bytes = std::fs::read(store.path()).unwrap();
        assert!(!prepared.current(&s, &credentials, &form, now));
        assert!(matches!(
            store.confirm_schedule_create(&mut s, &credentials, prepared, &form, now, true),
            Err(Error::Conflict)
        ));
        assert!(s.schedules.is_empty());
        assert!(s.messages(id).is_empty());
        assert_eq!(std::fs::read(store.path()).unwrap(), bytes);
    }
}

#[test]
fn calendar_review_is_fixed_utc_and_absent_credential_generation_is_exact() {
    let (_dir, store, mut s, mut credentials, id) = fixture();
    credentials.remove(id);
    let mut form = form(id);
    form.repeat = "daily@00:01Z";
    form.delay = "unused";
    let review = ScheduleCreateReview::prepare(&s, &credentials, &form, 1_000).unwrap();
    assert_eq!(
        review.candidate().calendar,
        Some(CalendarRule::parse_utc(form.repeat).unwrap())
    );
    assert_eq!(review.candidate().next_at_ms, Some(60_000));
    assert!(!review.credential_available());
    credentials.set(id, "new-fixture".into()).unwrap();
    assert!(!review.scope_current(&s, &credentials));
    assert!(
        store
            .confirm_schedule_create(&mut s, &credentials, review, &form, 2_000, true)
            .is_err()
    );
    let review = ScheduleCreateReview::prepare(&s, &credentials, &form, 2_000).unwrap();
    assert_eq!(review.first_slot_label(), "1970-01-01 00:01:00.000 UTC");
    store
        .confirm_schedule_create(&mut s, &credentials, review, &form, 2_001, true)
        .unwrap();
    assert_eq!(store.load().unwrap().schedules[0].next_at_ms, Some(60_000));
}

#[test]
fn paused_creation_preserves_exact_rule_without_arming_or_dispatching() {
    for rule in [
        "10",
        "daily@00:01Z",
        "weekdays@09:30[Europe/Berlin]",
        "cron@*/15 * * * *[UTC]",
        "once@2027-01-04T09:30:00+05:00",
    ] {
        let (_dir, store, mut s, credentials, id) = fixture();
        let mut form = form(id);
        form.repeat = rule;
        let now = 1_000;
        let enabled = ScheduleCreateReview::prepare(&s, &credentials, &form, now).unwrap();
        let mut expected = enabled.candidate().clone();
        expected.pause();
        let bytes = std::fs::read(store.path()).unwrap();
        let review = ScheduleCreateReview::prepare_paused(&s, &credentials, &form, now).unwrap();
        expected.id = review.candidate().id;
        assert!(review.is_paused());
        assert_eq!(review.candidate(), &expected);
        assert_eq!(review.first_slot_label(), "No upcoming run (paused)");
        assert!(s.schedules.is_empty());
        assert_eq!(std::fs::read(store.path()).unwrap(), bytes);
        let sid = store
            .confirm_schedule_create_paused(&mut s, &credentials, review, &form, now + 1, true)
            .unwrap();
        assert_eq!(sid, expected.id);
        let mut loaded = store.load().unwrap();
        assert_eq!(loaded.schedules.as_slice(), std::slice::from_ref(&expected));
        let saved_bytes = std::fs::read(store.path()).unwrap();
        assert!(!loaded.schedules[0].due(u64::MAX));
        assert!(matches!(
            store.claim_due(&mut loaded, sid, now + 120_000, false, true),
            Err(Error::Conflict)
        ));
        assert!(matches!(
            store.claim_manual(&mut loaded, sid, now + 120_000, false, true),
            Err(Error::Conflict)
        ));
        assert_eq!(loaded.schedules.as_slice(), &[expected]);
        assert!(loaded.messages(id).is_empty());
        assert_eq!(std::fs::read(store.path()).unwrap(), saved_bytes);
        assert!(!String::from_utf8_lossy(&saved_bytes).contains("fixture-never-persisted"));
    }
}

#[test]
fn paused_creation_never_accepts_wrong_confirmation_or_stale_review() {
    for scenario in 0..10 {
        let (_dir, store, mut s, mut credentials, id) = fixture();
        let mut form = form(id);
        let prepared = if scenario == 0 {
            ScheduleCreateReview::prepare(&s, &credentials, &form, 1_000).unwrap()
        } else {
            ScheduleCreateReview::prepare_paused(&s, &credentials, &form, 1_000).unwrap()
        };
        match scenario {
            0..=2 => {}
            3 => form.prompt = "changed",
            4 => form.delay = "3",
            5 => form.repeat = "11",
            6 => form.target = Id::new_v4(),
            7 => s.account_mut(id).unwrap().remote_room = Some("another-room".into()),
            8 => {
                credentials.set(id, "changed-fixture".into()).unwrap();
                credentials
                    .set(id, "fixture-never-persisted".into())
                    .unwrap();
            }
            _ => {
                s.create_owned_room("group", vec![id], RoomMode::Manual)
                    .unwrap();
            }
        }
        store.save(&s).unwrap();
        let bytes = std::fs::read(store.path()).unwrap();
        let result = if scenario == 1 {
            store.confirm_schedule_create(&mut s, &credentials, prepared, &form, 2_000, true)
        } else {
            store.confirm_schedule_create_paused(
                &mut s,
                &credentials,
                prepared,
                &form,
                2_000,
                scenario != 2,
            )
        };
        assert!(
            matches!(result, Err(Error::Conflict)),
            "scenario {scenario}"
        );
        assert!(s.schedules.is_empty() && s.messages(id).is_empty());
        assert_eq!(std::fs::read(store.path()).unwrap(), bytes);
    }
}

#[test]
fn paused_creation_relative_once_rejected_and_absolute_never_shifts() {
    let (_dir, store, mut s, credentials, id) = fixture();
    let mut form = form(id);
    form.repeat = "";
    assert!(ScheduleCreateReview::prepare_paused(&s, &credentials, &form, 1_000).is_err());
    form.repeat = "once@1970-01-01T00:02:00Z";
    assert!(ScheduleCreateReview::prepare_paused(&s, &credentials, &form, 120_000).is_err());
    let bytes = std::fs::read(store.path()).unwrap();
    let review = ScheduleCreateReview::prepare_paused(&s, &credentials, &form, 1_000).unwrap();
    assert!(!review.current(&s, &credentials, &form, 120_000));
    assert!(
        store
            .confirm_schedule_create_paused(&mut s, &credentials, review, &form, 120_000, true)
            .is_err()
    );
    assert_eq!(std::fs::read(store.path()).unwrap(), bytes);

    let review = ScheduleCreateReview::prepare_paused(&s, &credentials, &form, 1_000).unwrap();
    let id = store
        .confirm_schedule_create_paused(&mut s, &credentials, review, &form, 2_000, true)
        .unwrap();
    assert!(s.schedules[0].can_resume_absolute(119_999));
    assert!(!s.schedules[0].can_resume_absolute(120_000));
    assert!(s.resume_schedule(id, 120_000).is_err());
    s.resume_schedule(id, 119_999).unwrap();
    assert_eq!(s.schedules[0].next_at_ms, Some(120_000));
}
