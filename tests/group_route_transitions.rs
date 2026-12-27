use conclave::{
    Account, Error, Id, Provider, RoomMode, Snapshot, Store,
    dot_native_journal::NativeMode,
    room_dispatch_fence::{prepare_acquisition, prepare_release},
    schedule::Schedule,
};
use std::{collections::BTreeSet, process::Command};

fn profile(id: &str, room: &str) -> conclave::RemoteDot {
    conclave::dot::parse_profile(&serde_json::json!({
        "id":id, "messaging_room_id":room, "display_name":id,
        "active_root_thread_id":"native-fixture-thread"
    }))
    .unwrap()
}

fn account(state: &mut Snapshot, name: &str, pinned: bool) -> Id {
    let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    if pinned {
        a.remote_profile = Some(format!("profile-{name}"));
        a.remote_room = Some(format!("room-{name}"));
    }
    let id = a.id;
    state.add_account(a).unwrap();
    id
}

#[test]
fn selecting_an_alias_of_grouped_dot_refuses_both_shared_room_and_profile() {
    let mut state = Snapshot::default();
    let a = account(&mut state, "alpha", true);
    let b = account(&mut state, "beta", true);
    let c = account(&mut state, "unbound", false);
    let group = state
        .create_owned_room("group", vec![a], RoomMode::Manual)
        .unwrap();
    let before = serde_json::to_vec(&state).unwrap();
    for candidate in [
        profile("profile-alpha", "wrong-room"),
        profile("other-profile", "room-alpha"),
        profile("profile-alpha", "room-alpha"),
    ] {
        for direct in [b, c] {
            assert!(matches!(
                state.choose_dot(direct, &candidate),
                Err(Error::Conflict)
            ));
            assert_eq!(serde_json::to_vec(&state).unwrap(), before);
        }
    }
    assert!(state.require_group_owner(group, a).is_ok());
    assert!(state.require_direct_owner(b).is_ok());
    assert!(state.require_direct_owner(c).is_ok());
}

#[test]
fn schedules_paused_during_membership_and_rearmed_only_after_explicit_release() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::new(temp.path().join("snapshot.json"))
        .lock()
        .unwrap();
    let mut s = Snapshot::default();
    let a = account(&mut s, "alpha", true);
    let b = account(&mut s, "beta", true);
    let now = conclave::now_ms();
    let add = |s: &mut Snapshot, id, repeat| {
        let target = s.account(id).unwrap().clone();
        s.add_schedule(Schedule::new(target, "job", "fixture", now, 1, repeat).unwrap())
            .unwrap()
    };
    let recurring = add(&mut s, a, Some(10));
    let once = add(&mut s, a, None);
    let other = add(&mut s, b, Some(10));
    let mut candidate = s.clone();
    assert_eq!(
        prepare_acquisition(&mut candidate, None, &[a], &BTreeSet::new()).unwrap(),
        2
    );
    let room = candidate
        .create_owned_room("exclusive", vec![a], RoomMode::Manual)
        .unwrap();
    store.save(&candidate).unwrap();
    s = store.load().unwrap();
    assert!(matches!(
        s.resume_schedule(recurring, now),
        Err(Error::Conflict)
    ));
    assert!(matches!(
        s.rearm_once_schedule(once, now, 1),
        Err(Error::Conflict)
    ));
    assert!(matches!(
        s.claim_manual_schedule(recurring, now, false, true),
        Err(Error::Conflict)
    ));
    // Even a malformed legacy enabled slot cannot dispatch via due claim.
    s.schedules
        .iter_mut()
        .find(|x| x.id == recurring)
        .unwrap()
        .next_at_ms = Some(now);
    assert!(
        s.claim_schedule(recurring, now, false, true)
            .unwrap()
            .is_none()
    );
    assert!(s.messages(a).is_empty());
    assert!(
        s.schedules
            .iter()
            .find(|x| x.id == other)
            .unwrap()
            .next_at_ms
            .is_some()
    );
    prepare_release(&mut s, room, &[a], &BTreeSet::new()).unwrap();
    s.remove_owned_member(room, a).unwrap();
    store.save(&s).unwrap();
    s = store.load().unwrap();
    assert!(s.require_direct_owner(a).is_ok());
    assert!(
        s.schedules
            .iter()
            .filter(|x| x.target.id == a)
            .all(|x| x.next_at_ms.is_none() && x.history.is_empty())
    );
    let fresh = now.saturating_add(60 * 60 * 1000);
    s.resume_schedule(recurring, fresh).unwrap();
    s.rearm_once_schedule(once, fresh, 1).unwrap();
    assert!(
        s.schedules
            .iter()
            .filter(|x| x.target.id == a)
            .all(|x| x.next_at_ms.unwrap() > fresh)
    );
}

#[test]
fn native_active_claim_blocks_acquisition_preparation_without_partial_pause() {
    let mut s = Snapshot::default();
    let a = account(&mut s, "alpha", true);
    let target = s.account(a).unwrap().clone();
    let now = conclave::now_ms();
    s.add_schedule(Schedule::new(target.clone(), "active", "fixture", now, 5, Some(10)).unwrap())
        .unwrap();
    let _claim = s
        .native_journal
        .claim(
            &target,
            "native-thread",
            NativeMode::ExistingThread,
            "model",
            "low",
            "fixture",
            now,
        )
        .unwrap();
    let before = serde_json::to_vec(&s).unwrap();
    assert!(matches!(
        prepare_acquisition(&mut s, None, &[a], &BTreeSet::new()),
        Err(Error::Conflict)
    ));
    assert_eq!(serde_json::to_vec(&s).unwrap(), before);
    assert!(
        s.create_owned_room("group", vec![a], RoomMode::Manual)
            .is_err()
    );
}

#[test]
fn native_cli_refuses_grouped_missing_or_unknown_owner_before_credentials_and_review() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.json");
    let mut s = Snapshot::default();
    let a = account(&mut s, "alpha", true);
    s.create_owned_room("exclusive", vec![a], RoomMode::Manual)
        .unwrap();
    let direct = account(&mut s, "direct", false);
    Store::new(path.clone()).lock().unwrap().save(&s).unwrap();
    let before = std::fs::read(&path).unwrap();
    let own = a.to_string();
    let missing = Id::new_v4().to_string();
    let direct = direct.to_string();
    let run = |args: &[&str], reason: &str| {
        let o = Command::new(env!("CARGO_BIN_EXE_conclavectl"))
            .env("CONCLAVE_DATA_PATH", &path)
            // Never supply a credential, even if an owner guard regresses.
            .env_remove("CONCLAVE_API_KEY")
            .args(args)
            .output()
            .unwrap();
        assert!(!o.status.success(), "{args:?}");
        assert!(o.stdout.is_empty(), "{args:?}");
        assert_eq!(
            String::from_utf8_lossy(&o.stderr).trim(),
            reason,
            "{args:?}"
        );
        assert_eq!(std::fs::read(&path).unwrap(), before, "{args:?}");
    };
    let conflict = "operation would violate workspace state";
    for args in [
        vec!["dot-native-thread-read", &own, "native-thread"],
        vec!["dot-native-thread-start", &own, "model"],
        vec!["dot-native-thread-resume", &own, "native-thread", "model"],
        vec![
            "dot-native-turn",
            &own,
            "native-thread",
            "existing",
            "model",
            "low",
            "fixture",
        ],
        vec![
            "dot-native-turn",
            &own,
            "native-thread",
            "resume",
            "model",
            "low",
            "fixture",
        ],
        vec!["dot-native-journal", &own],
        vec![
            "dot-native-forget",
            &own,
            &Id::nil().to_string(),
            "confirm-delete",
        ],
    ] {
        run(&args, conflict);
    }
    run(
        &["dot-native-thread-read", &missing, "native-thread"],
        "the requested record no longer exists",
    );
    run(
        &["dot-native-thread-read", &direct, "native-thread"],
        "credential is missing; enter it for this session",
    );
    // Unknown native commands fail within this namespace, not via Calpico.
    run(
        &["dot-native-unknown", &own],
        "invalid input: native CLI command; see usage",
    );
}
