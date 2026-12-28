//! Exact reviewed replacement of a paused, unused local schedule. No provider.
use conclave::{
    Account, Credentials, Error, Id, Provider, Snapshot, Store,
    schedule::{Outcome, Run, Schedule, ScheduleTimingEditReview, ScheduleTimingForm},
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
    let sid = state
        .add_schedule(
            Schedule::new(
                a,
                "Morning",
                "Fixture prompt",
                ms("2026-06-15T12:00:00Z"),
                15,
                Some(30),
            )
            .unwrap(),
        )
        .unwrap();
    state.pause_schedule(sid).unwrap();
    let mut credentials = Credentials::default();
    credentials.set(aid, "synthetic-only".into()).unwrap();
    store.save(&state).unwrap();
    (dir, store, state, credentials, sid)
}
#[test]
fn timing_edit_review_switches_modes_exact_slot_same_id_and_cancel_is_noop() {
    let (_dir, store, mut state, credentials, id) = fixture();
    let now = ms("2026-06-15T12:01:10Z");
    let original = state.schedules[0].clone();
    let bytes = std::fs::read(store.path()).unwrap();
    let vectors = [
        ("15", "30", now + 900_000),
        ("10", "", now + 600_000),
        ("ignored", "weekdays@09:30Z", ms("2026-06-16T09:30:00Z")),
        (
            "ignored",
            "daily@09:30[Europe/Berlin]",
            ms("2026-06-16T07:30:00Z"),
        ),
        (
            "ignored",
            "cron@*/15 * * * *[UTC]",
            ms("2026-06-15T12:15:00Z"),
        ),
        (
            "ignored",
            "once@2026-06-15T18:00:00+05:00",
            ms("2026-06-15T13:00:00Z"),
        ),
    ];
    for (delay, repeat, expected) in vectors {
        let form = ScheduleTimingForm { id, delay, repeat };
        let review = ScheduleTimingEditReview::prepare(&state, &credentials, &form, now).unwrap();
        assert_eq!(review.original(), &original);
        assert_eq!(review.candidate().id, id);
        assert_eq!(review.candidate().target, original.target);
        assert_eq!(review.candidate().name, original.name);
        assert_eq!(review.candidate().prompt, original.prompt);
        assert_eq!(review.candidate().next_at_ms, Some(expected));
        assert!(review.credential_available());
        drop(review); // Cancel.
        assert_eq!(state.schedules[0], original);
        assert_eq!(std::fs::read(store.path()).unwrap(), bytes);
    }
    let form = ScheduleTimingForm {
        id,
        delay: "ignored",
        repeat: "cron@*/15 * * * *[UTC]",
    };
    let review = ScheduleTimingEditReview::prepare(&state, &credentials, &form, now).unwrap();
    let expected = review.candidate().clone();
    let normalized = ScheduleTimingForm {
        id,
        delay: "unused",
        repeat: "cron@  */15 *  * * * [utc]",
    };
    store
        .confirm_schedule_timing_edit(&mut state, &credentials, review, &normalized, now + 1, true)
        .unwrap();
    assert_eq!(state.schedules, vec![expected.clone()]);
    assert_eq!(store.load().unwrap().schedules, vec![expected]);
    assert!(state.messages(original.target.id).is_empty());
}
#[test]
fn timing_edit_confirm_refuses_changed_form_route_credentials_original_and_expiry() {
    let (_dir, store, state, credentials, id) = fixture();
    let now = ms("2026-06-15T12:01:10Z");
    let form = ScheduleTimingForm {
        id,
        delay: "1",
        repeat: "30",
    };
    let before = std::fs::read(store.path()).unwrap();
    for case in 0..7 {
        let review = ScheduleTimingEditReview::prepare(&state, &credentials, &form, now).unwrap();
        let mut changed = state.clone();
        let mut cred = credentials.clone();
        let mut actual = ScheduleTimingForm {
            id,
            delay: "1",
            repeat: "30",
        };
        let mut confirm = true;
        let mut at = now + 1;
        match case {
            0 => actual.repeat = "31",
            1 => actual.id = Id::new_v4(),
            2 => confirm = false,
            3 => at = now + 60_000,
            4 => cred
                .set(state.schedules[0].target.id, "new-synthetic".into())
                .unwrap(),
            5 => changed.accounts[0].remote_room = Some("different-room".into()),
            6 => changed.schedules[0].prompt = "Changed prompt".into(),
            _ => unreachable!(),
        }
        let snapshot = changed.schedules.clone();
        assert!(matches!(
            store.confirm_schedule_timing_edit(&mut changed, &cred, review, &actual, at, confirm),
            Err(Error::Conflict)
        ));
        assert_eq!(changed.schedules, snapshot);
        assert_eq!(std::fs::read(store.path()).unwrap(), before);
    }
}
#[test]
fn timing_edit_never_rearms_history_or_active_and_preserves_original_text() {
    let (_dir, store, mut state, credentials, id) = fixture();
    let now = ms("2026-06-15T12:01:10Z");
    let form = ScheduleTimingForm {
        id,
        delay: "15",
        repeat: "",
    };
    let mut active = state.clone();
    active.resume_schedule(id, now).unwrap();
    assert!(ScheduleTimingEditReview::prepare(&active, &credentials, &form, now).is_err());
    for outcome in [
        Outcome::Claimed,
        Outcome::Unknown,
        Outcome::Missed,
        Outcome::Accepted,
    ] {
        let mut used = state.clone();
        used.schedules[0].history.push(Run {
            id: Id::new_v4(),
            slot_ms: now - 1,
            decision_at_ms: None,
            finished_ms: if outcome == Outcome::Claimed {
                None
            } else {
                Some(now)
            },
            outcome,
            manual: true,
            archived_rule: None,
        });
        assert!(ScheduleTimingEditReview::prepare(&used, &credentials, &form, now).is_err());
    }
    state.schedules[0].name = "Legacy name ".into();
    state.schedules[0].prompt = " Legacy prompt ".into();
    let review = ScheduleTimingEditReview::prepare(&state, &credentials, &form, now).unwrap();
    store
        .confirm_schedule_timing_edit(&mut state, &credentials, review, &form, now + 1, true)
        .unwrap();
    assert_eq!(state.schedules[0].name, "Legacy name ");
    assert_eq!(state.schedules[0].prompt, " Legacy prompt ");
}

#[test]
fn identical_timing_reviews_keep_same_schedule_but_distinct_authorization() {
    let (_dir, store, state, credentials, id) = fixture();
    let now = ms("2026-06-15T12:01:10Z");
    let form = ScheduleTimingForm {
        id,
        delay: "15",
        repeat: "30",
    };
    let baseline = std::fs::read(store.path()).unwrap();
    let a = ScheduleTimingEditReview::prepare(&state, &credentials, &form, now).unwrap();
    let b = ScheduleTimingEditReview::prepare(&state, &credentials, &form, now).unwrap();
    assert_ne!(a.review_id(), b.review_id());
    assert_eq!(a.candidate(), b.candidate());
    assert_eq!(a.candidate().id, id);
    assert_eq!(a.original(), b.original());
    assert_eq!(std::fs::read(store.path()).unwrap(), baseline);
}
