use super::*;

const SLOT: u64 = 60_000;
struct Fixture {
    _dir: tempfile::TempDir,
    store: Store,
    state: Snapshot,
    credentials: Credentials,
    a: Id,
    b: Id,
    c: Id,
    first: Id,
    same: Id,
    alias: Id,
    independent: Id,
}
fn account(name: &str, profile: &str, room: &str) -> Account {
    let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    a.remote_profile = Some(profile.into());
    a.remote_room = Some(room.into());
    a
}
fn fixture(alias_profile: bool) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("state.json")).lock().unwrap();
    let a = account("First", "profile-a", "room-a");
    let b = if alias_profile {
        account("Alias", "profile-a", "room-b")
    } else {
        account("Alias", "profile-b", "room-a")
    };
    let c = account("Unrelated", "profile-c", "room-c");
    let mut state = Snapshot::default();
    let mut credentials = Credentials::default();
    for account in [&a, &b, &c] {
        state.add_account(account.clone()).unwrap();
        assert!(state.require_direct_owner(account.id).is_ok());
        credentials
            .set(account.id, "fixture-only-token".into())
            .unwrap();
    }
    let mut add = |account: &Account, label: &str| {
        state
            .add_schedule(Schedule::new(account.clone(), label, label, 0, 1, Some(10)).unwrap())
            .unwrap()
    };
    let first = add(&a, "first prompt");
    let same = add(&a, "other local schedule");
    let alias = add(&b, "alias prompt");
    let independent = add(&c, "separate route");
    store.save(&state).unwrap();
    Fixture {
        _dir: dir,
        store,
        state,
        credentials,
        a: a.id,
        b: b.id,
        c: c.id,
        first,
        same,
        alias,
        independent,
    }
}
fn row(state: &Snapshot, id: Id, run: Id) -> &Message {
    state.messages(id).iter().find(|m| m.id == run).unwrap()
}
fn last_outcome(state: &Snapshot, sid: Id) -> Outcome {
    state
        .schedules
        .iter()
        .find(|s| s.id == sid)
        .unwrap()
        .history
        .last()
        .unwrap()
        .outcome
}
#[test]
fn due_and_manual_serialize_same_account_and_dot_alias_while_other_route_can_claim() {
    for alias_profile in [true, false] {
        let mut f = fixture(alias_profile);
        let first = f
            .store
            .claim_due(&mut f.state, f.first, SLOT, false, true)
            .unwrap()
            .unwrap();
        let run = first.run;
        let exact = first.message.clone();
        let before = std::fs::read(f.store.path()).unwrap();
        for sid in [f.same, f.alias] {
            assert!(matches!(
                f.store.claim_manual(&mut f.state, sid, SLOT, false, true),
                Err(Error::Conflict)
            ));
            assert_eq!(std::fs::read(f.store.path()).unwrap(), before);
        }
        for sid in [f.same, f.alias] {
            assert!(
                f.store
                    .claim_due(&mut f.state, sid, SLOT, false, true)
                    .unwrap()
                    .is_none()
            );
            assert_eq!(last_outcome(&f.state, sid), Outcome::Busy);
            assert_eq!(row(&f.state, f.a, run), &exact);
        }
        assert!(f.state.messages(f.b).is_empty());
        assert_eq!(f.state.messages(f.a).len(), 1);
        let independent = f
            .store
            .claim_due(&mut f.state, f.independent, SLOT, false, true)
            .unwrap()
            .unwrap();
        assert_eq!(independent.account.id, f.c);
        // Only the exact original Sending row and its own claim are exempt.
        // No provider call: inspect successful worker admission only.
        let mut leases = BTreeMap::new();
        let worker = f
            .store
            .admit_schedule_worker(&mut f.state, &f.credentials, &mut leases, first, SLOT)
            .unwrap()
            .unwrap();
        assert_eq!(worker.dispatch.run, run);
        assert!(leases.contains_key(&f.a));
        assert_eq!(row(&f.state, f.a, run), &exact);
        assert_eq!(last_outcome(&f.state, f.first), Outcome::Claimed);
        drop(worker);
    }
}
#[test]
fn admission_refuses_cancelled_alias_lease_and_preserves_the_other_worker() {
    let mut f = fixture(true);
    let dispatch = f
        .store
        .claim_due(&mut f.state, f.first, SLOT, false, true)
        .unwrap()
        .unwrap();
    let run = dispatch.run;
    let old = Arc::new(AtomicBool::new(true));
    let mut leases = BTreeMap::from([(f.b, old.clone())]);
    assert!(
        f.store
            .admit_schedule_worker(&mut f.state, &f.credentials, &mut leases, dispatch, SLOT)
            .unwrap()
            .is_none()
    );
    assert_eq!(row(&f.state, f.a, run).delivery, Delivery::Unknown);
    assert_eq!(last_outcome(&f.state, f.first), Outcome::Unknown);
    assert!(
        f.state
            .schedules
            .iter()
            .find(|s| s.id == f.first)
            .unwrap()
            .next_at_ms
            .is_none()
    );
    assert!(Arc::ptr_eq(&leases[&f.b], &old));
    assert!(!leases.contains_key(&f.a));
    assert!(f.state.messages(f.b).is_empty());
}
#[test]
fn legacy_overlapping_claim_is_retired_without_altering_original_alias_claim() {
    for same_account in [false, true] {
        for with_original_lease in [false, true] {
            let mut f = fixture(false);
            let first = f
                .store
                .claim_due(&mut f.state, f.first, SLOT, false, true)
                .unwrap()
                .unwrap();
            let first_run = first.run;
            let exact = first.message.clone();
            let (second_sid, second_account) = if same_account {
                (f.same, f.a)
            } else {
                (f.alias, f.b)
            };
            // Simulate a legacy durable overlap created before the new claim
            // gate. The original lease can be absent; durable rows still
            // forbid both a second same-account and an alias admission.
            let schedule = f
                .state
                .schedules
                .iter_mut()
                .find(|s| s.id == second_sid)
                .unwrap();
            let run = schedule.consume(SLOT, Outcome::Claimed).unwrap();
            let mut message =
                Message::new(Role::User, schedule.prompt.clone(), None, Delivery::Sending).unwrap();
            message.id = run.id;
            let second = Dispatch {
                schedule: second_sid,
                run: run.id,
                account: schedule.target.clone(),
                message: message.clone(),
            };
            f.state.append(second_account, message).unwrap();
            f.store.save(&f.state).unwrap();
            let old = Arc::new(AtomicBool::new(false));
            let mut leases = if with_original_lease {
                BTreeMap::from([(f.a, old.clone())])
            } else {
                BTreeMap::new()
            };
            assert!(
                f.store
                    .admit_schedule_worker(&mut f.state, &f.credentials, &mut leases, second, SLOT)
                    .unwrap()
                    .is_none()
            );
            assert_eq!(
                row(&f.state, second_account, run.id).delivery,
                Delivery::Unknown
            );
            assert_eq!(row(&f.state, f.a, first_run), &exact);
            assert_eq!(last_outcome(&f.state, f.first), Outcome::Claimed);
            assert_eq!(last_outcome(&f.state, second_sid), Outcome::Unknown);
            if with_original_lease {
                assert_eq!(leases.len(), 1);
                assert!(Arc::ptr_eq(&leases[&f.a], &old));
            } else {
                assert!(leases.is_empty());
            }
        }
    }
}
#[test]
fn direct_pending_message_under_alias_blocks_schedule_even_without_live_lease() {
    let mut f = fixture(true);
    let pending = Message::new(
        Role::User,
        "pending local reply".into(),
        None,
        Delivery::Sending,
    )
    .unwrap();
    let exact = pending.clone();
    f.state.append(f.b, pending).unwrap();
    f.store.save(&f.state).unwrap();
    let before = std::fs::read(f.store.path()).unwrap();
    assert!(
        f.store
            .claim_manual(&mut f.state, f.first, SLOT, false, true)
            .is_err()
    );
    assert_eq!(std::fs::read(f.store.path()).unwrap(), before);
    assert!(
        f.store
            .claim_due(&mut f.state, f.first, SLOT, false, true)
            .unwrap()
            .is_none()
    );
    assert_eq!(last_outcome(&f.state, f.first), Outcome::Busy);
    assert_eq!(f.state.messages(f.b), &[exact]);
    assert!(f.state.messages(f.a).is_empty());
}

#[test]
fn paused_manual_review_rechecks_remote_alias_lease_and_durable_claim_at_confirmation() {
    for alias_profile in [true, false] {
        for durable in [true, false] {
            let mut f = fixture(alias_profile);
            f.state.pause_schedule(f.alias).unwrap();
            f.store.save(&f.state).unwrap();
            let review =
                PausedScheduleRunReview::prepare(&f.state, &f.credentials, f.alias, SLOT, false)
                    .unwrap();
            let mut leases = BTreeMap::new();
            if durable {
                f.store
                    .claim_due(&mut f.state, f.first, SLOT, false, true)
                    .unwrap()
                    .unwrap();
            } else {
                leases.insert(f.a, Arc::new(AtomicBool::new(false)));
            }
            let baseline = std::fs::read(f.store.path()).unwrap();
            assert!(matches!(
                f.store.confirm_paused_schedule_run(
                    &mut f.state,
                    &f.credentials,
                    &mut leases,
                    review,
                    PausedScheduleRunConfirm {
                        now_ms: SLOT + 1,
                        route_busy: false,
                        explicit_confirm: true
                    }
                ),
                Err(Error::Conflict)
            ));
            assert!(f.state.messages(f.b).is_empty());
            assert_eq!(std::fs::read(f.store.path()).unwrap(), baseline);
        }
    }
}
