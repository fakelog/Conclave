use super::*;
use crate::schedule::{Outcome, Schedule};
use crate::{Delivery, Provider};

fn fixture() -> (Snapshot, Account, Account) {
    let mut s = Snapshot::default();
    let a = Account::new(
        "a",
        Provider::OpenAiCompatible,
        "http://127.0.0.1:1/v1",
        "mock",
    )
    .unwrap();
    let b = Account::new(
        "b",
        Provider::OpenAiCompatible,
        "http://127.0.0.1:1/v1",
        "mock",
    )
    .unwrap();
    for account in [&a, &b] {
        s.add_account(account.clone()).unwrap();
        s.add_schedule(Schedule::new(account.clone(), "job", "prompt", 0, 1, Some(1)).unwrap())
            .unwrap();
    }
    (s, a, b)
}
fn store(dir: &tempfile::TempDir, s: &Snapshot) -> Store {
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    store.save(s).unwrap();
    store
}
#[test]
fn no_previous_session_secret_is_unknown_not_first_use() {
    let (mut s, a, b) = fixture();
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir, &s);
    let mut current = Credentials::default();
    let mut next = Credentials::default();
    next.set(a.id, "new-fixture".into()).unwrap();
    let report = store
        .replace_credentials_fenced(
            &mut s,
            &mut current,
            next,
            std::slice::from_ref(&a),
            &BTreeSet::new(),
        )
        .unwrap();
    assert_eq!(report.changed_accounts, [a.id].into_iter().collect());
    assert_eq!(report.paused_schedules, 1);
    assert_eq!(s.schedules[0].next_at_ms, None);
    assert_eq!(s.schedules[1].target, b);
    assert_eq!(s.schedules[1].next_at_ms, Some(60_000));
    assert!(current.contains(a.id));
    let reopened = store.load().unwrap();
    assert!(!reopened.schedules[0].due(u64::MAX));
    assert!(
        !std::fs::read_to_string(store.path())
            .unwrap()
            .contains("new-fixture")
    );
}
#[test]
fn same_secret_preserves_and_changed_or_removed_credential_pauses() {
    let (mut s, a, b) = fixture();
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir, &s);
    let mut current = Credentials::default();
    current.set(a.id, "same-fixture".into()).unwrap();
    current.set(b.id, "old-fixture".into()).unwrap();
    let next = current.clone();
    let report = store
        .replace_credentials_fenced(
            &mut s,
            &mut current,
            next,
            &[a.clone(), b.clone()],
            &BTreeSet::new(),
        )
        .unwrap();
    assert!(report.changed_accounts.is_empty());
    assert_eq!(report.paused_schedules, 0);
    assert!(s.schedules.iter().all(|x| x.next_at_ms.is_some()));
    let mut next = current.clone();
    next.set(a.id, "different-fixture".into()).unwrap();
    next.remove(b.id);
    let report = store
        .replace_credentials_fenced(
            &mut s,
            &mut current,
            next,
            &[a.clone(), b.clone()],
            &BTreeSet::new(),
        )
        .unwrap();
    assert_eq!(report.paused_schedules, 2);
    assert!(s.schedules.iter().all(|x| x.next_at_ms.is_none()));
    assert!(current.contains(a.id));
    assert!(!current.contains(b.id));
}
#[test]
fn pending_claim_and_transcript_survive_pause_and_recover_unknown() {
    let (mut s, a, _) = fixture();
    let sid = s.schedules[0].id;
    let d = s.claim_schedule(sid, 60_000, false, true).unwrap().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir, &s);
    let mut current = Credentials::default();
    current.set(a.id, "old-fixture".into()).unwrap();
    let mut next = current.clone();
    next.set(a.id, "new-fixture".into()).unwrap();
    store
        .replace_credentials_fenced(
            &mut s,
            &mut current,
            next,
            std::slice::from_ref(&a),
            &BTreeSet::new(),
        )
        .unwrap();
    assert!(s.schedules[0].pending());
    assert_eq!(s.schedules[0].history[0].id, d.run);
    assert_eq!(s.schedules[0].history[0].outcome, Outcome::Claimed);
    assert_eq!(s.messages(a.id)[0].delivery, Delivery::Sending);
    let recovered = store.load().unwrap();
    assert_eq!(recovered.schedules[0].history[0].outcome, Outcome::Unknown);
    assert_eq!(recovered.messages(a.id)[0].delivery, Delivery::Unknown);
    assert_eq!(recovered.schedules[0].next_at_ms, None);
}
#[test]
fn stale_pin_and_blocked_account_and_store_failure_do_not_publish() {
    let (mut s, a, _) = fixture();
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir, &s);
    let mut current = Credentials::default();
    current.set(a.id, "old-fixture".into()).unwrap();
    let mut next = current.clone();
    next.set(a.id, "new-fixture".into()).unwrap();
    let mut stale = a.clone();
    stale.model = "other".into();
    assert!(
        store
            .replace_credentials_fenced(
                &mut s,
                &mut current,
                next.clone(),
                &[stale],
                &BTreeSet::new()
            )
            .is_err()
    );
    assert!(
        store
            .replace_credentials_fenced(
                &mut s,
                &mut current,
                next.clone(),
                std::slice::from_ref(&a),
                &[a.id].into_iter().collect()
            )
            .is_err()
    );
    let unlocked = Store::new(dir.path().join("unlocked.json"));
    assert!(
        unlocked
            .replace_credentials_fenced(
                &mut s,
                &mut current,
                next,
                std::slice::from_ref(&a),
                &BTreeSet::new()
            )
            .is_err()
    );
    assert!(s.schedules[0].next_at_ms.is_some());
    assert_eq!(current.get(a.id).unwrap().as_str(), "old-fixture");
}
#[test]
fn first_install_without_existing_schedules_does_not_pause_other_accounts() {
    let (mut s, a, b) = fixture();
    s.schedules.retain(|x| x.target.id != a.id);
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir, &s);
    let mut current = Credentials::default();
    let mut next = current.clone();
    next.set(a.id, "fixture-token".into()).unwrap();
    let report = store
        .replace_credentials_fenced(
            &mut s,
            &mut current,
            next,
            std::slice::from_ref(&a),
            &BTreeSet::new(),
        )
        .unwrap();
    assert_eq!(report.paused_schedules, 0);
    assert_eq!(s.schedules[0].target, b);
    assert_eq!(s.schedules[0].next_at_ms, Some(60_000));
    assert!(current.contains(a.id));
}

#[test]
fn clearing_full_session_durably_pauses_schedules_and_same_key_restore_does_not_resume() {
    let (mut s, a, b) = fixture();
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir, &s);
    let mut current = Credentials::default();
    current.set(a.id, "fixture-one".into()).unwrap();
    current.set(b.id, "fixture-two".into()).unwrap();
    let restore = current.clone();
    let expected = [a.clone(), b.clone()];
    // In-flight lease means neither identity nor schedule may change.
    assert!(
        store
            .replace_credentials_fenced(
                &mut s,
                &mut current,
                Credentials::default(),
                &expected,
                &BTreeSet::from([a.id])
            )
            .is_err()
    );
    assert!(current.contains(a.id) && current.contains(b.id));
    assert!(s.schedules.iter().all(|x| x.next_at_ms.is_some()));
    let report = store
        .replace_credentials_fenced(
            &mut s,
            &mut current,
            Credentials::default(),
            &expected,
            &BTreeSet::new(),
        )
        .unwrap();
    assert_eq!(report.paused_schedules, 2);
    assert!(!current.contains(a.id) && !current.contains(b.id));
    assert!(
        store
            .load()
            .unwrap()
            .schedules
            .iter()
            .all(|x| x.next_at_ms.is_none())
    );
    let report = store
        .replace_credentials_fenced(&mut s, &mut current, restore, &expected, &BTreeSet::new())
        .unwrap();
    assert_eq!(report.paused_schedules, 0);
    assert!(current.contains(a.id) && current.contains(b.id));
    assert!(s.schedules.iter().all(|x| x.next_at_ms.is_none()));
}

#[test]
fn grouped_key_change_renews_epoch_and_discards_old_cursor_and_pending_provenance() {
    use crate::{
        Message, Role, RoomMode,
        dot_celsius::{CelsiusEvent, CelsiusObservation},
    };
    let mut s = Snapshot::default();
    let mut a = Account::new("fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    a.remote_profile = Some("profile-fixture".into());
    a.remote_room = Some("room-fixture".into());
    s.add_account(a.clone()).unwrap();
    let owner = s
        .create_owned_room("group", vec![a.id], RoomMode::Manual)
        .unwrap();
    let epoch = s.rooms[0].member_epoch(a.id).unwrap();
    let mut unknown = Message::new(
        Role::Assistant,
        "private ambiguous fixture".into(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    unknown.remote_id = Some("pending-old-id".into());
    unknown.created_at_ms = 0;
    let event = |m: Message| CelsiusObservation {
        account: a.id,
        profile: "profile-fixture".into(),
        room: "room-fixture".into(),
        event: CelsiusEvent::Message {
            message: Box::new(m),
            update: false,
        },
    };
    let mut pending = std::mem::take(&mut s.group_pending);
    pending
        .merge_celsius(
            &mut s,
            a.id,
            owner,
            event(unknown.clone()),
            epoch.joined_at_ms,
        )
        .unwrap();
    s.group_pending = pending;
    assert_eq!(s.group_pending.len(), 1);
    assert!(s.rooms[0].messages.is_empty());
    let source_id = s.messages(a.id)[0].id;
    let mut sent = Message::new(
        Role::User,
        "old acknowledged group send".into(),
        Some(a.id),
        Delivery::Accepted,
    )
    .unwrap();
    sent.remote_id = Some("old-anchor".into());
    let turn = sent.id;
    s.append(a.id, sent).unwrap();
    s.rooms[0].member_deliveries.insert(
        a.id,
        crate::MemberDelivery {
            epoch: epoch.id,
            turn,
            remote_id: "old-anchor".into(),
        },
    );
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir, &s);
    let mut current = Credentials::default();
    current.set(a.id, "fixture-old".into()).unwrap();
    let same = current.clone();
    store
        .replace_credentials_fenced(
            &mut s,
            &mut current,
            same,
            std::slice::from_ref(&a),
            &BTreeSet::new(),
        )
        .unwrap();
    assert_eq!(s.rooms[0].member_epoch(a.id).unwrap(), epoch);
    assert_eq!(s.group_pending.len(), 1);
    let mut next = current.clone();
    next.set(a.id, "fixture-new".into()).unwrap();
    let report = store
        .replace_credentials_fenced(
            &mut s,
            &mut current,
            next,
            std::slice::from_ref(&a),
            &BTreeSet::new(),
        )
        .unwrap();
    assert_eq!(
        report.paused_schedules, 0,
        "identity change itself requires durable commit"
    );
    let new_epoch = s.rooms[0].member_epoch(a.id).unwrap();
    assert_ne!(new_epoch.id, epoch.id);
    let loaded = store.load().unwrap();
    assert_eq!(loaded.rooms[0].member_epoch(a.id).unwrap(), new_epoch);
    assert!(loaded.group_pending.is_empty());
    assert!(loaded.rooms[0].member_deliveries.is_empty());
    assert_eq!(loaded.messages(a.id).len(), 2);
    assert!(loaded.messages(a.id).iter().any(|m| m.id == source_id));
    assert!(loaded.messages(a.id).iter().any(|m| m.id == turn));
    // Even corrected time cannot revive old observation provenance.
    unknown.created_at_ms = new_epoch.joined_at_ms.saturating_add(1);
    let mut pending = std::mem::take(&mut s.group_pending);
    let merged = pending
        .merge_celsius(
            &mut s,
            a.id,
            owner,
            event(unknown),
            new_epoch.joined_at_ms.saturating_add(1),
        )
        .unwrap();
    s.group_pending = pending;
    assert_eq!(merged.promoted, 0);
    assert_eq!(merged.newly_pending, 0);
    assert!(s.rooms[0].messages.is_empty());
    assert_eq!(s.messages(a.id).len(), 2);
}

#[test]
fn grouped_credential_replacement_cannot_bypass_active_or_queued_work() {
    use crate::RoomMode;
    let mut s = Snapshot::default();
    let mut a = Account::new("fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    a.remote_profile = Some("profile-fixture".into());
    a.remote_room = Some("room-fixture".into());
    s.add_account(a.clone()).unwrap();
    s.create_owned_room("group", vec![a.id], RoomMode::Manual)
        .unwrap();
    s.rooms[0].submit("queued fixture".into(), &[a.id]).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir, &s);
    let mut current = Credentials::default();
    current.set(a.id, "fixture-old".into()).unwrap();
    let before = serde_json::to_vec(&s).unwrap();
    let mut next = current.clone();
    next.set(a.id, "fixture-new".into()).unwrap();
    assert!(
        store
            .replace_credentials_fenced(&mut s, &mut current, next, &[a], &BTreeSet::new())
            .is_err()
    );
    assert_eq!(serde_json::to_vec(&s).unwrap(), before);
    assert_eq!(
        current.get(s.accounts[0].id).unwrap().as_str(),
        "fixture-old"
    );
}

fn dot_clear_fixture() -> (Snapshot, Account, Account, Credentials) {
    let mut state = Snapshot::default();
    let mut accounts = Vec::new();
    let mut credentials = Credentials::default();
    for label in ["alpha", "beta"] {
        let mut account =
            Account::new(label, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        account.remote_profile = Some(format!("profile-{label}"));
        account.remote_room = Some(format!("room-{label}"));
        state.add_account(account.clone()).unwrap();
        credentials
            .set(account.id, format!("synthetic-{label}"))
            .unwrap();
        accounts.push(account);
    }
    (state, accounts.remove(0), accounts.remove(0), credentials)
}

#[test]
fn explicit_single_dot_clear_preserves_other_generation_and_journal() {
    let (mut s, a, b, mut current) = dot_clear_fixture();
    for account in [&a, &b] {
        s.add_schedule(
            Schedule::new(
                account.clone(),
                "future",
                "local prompt",
                crate::now_ms(),
                60,
                None,
            )
            .unwrap(),
        )
        .unwrap();
    }
    let message = crate::Message::new(
        crate::Role::Assistant,
        "retained local fixture".into(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    s.append(a.id, message.clone()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir, &s);
    let before_b = current.generation(b.id);
    let review = ClearSessionReview::prepare(&s, &current, a.id).unwrap();
    let next = review.candidate(&s, &current).unwrap();
    let report = store
        .replace_credentials_fenced(
            &mut s,
            &mut current,
            next,
            std::slice::from_ref(&a),
            &BTreeSet::new(),
        )
        .unwrap();
    assert_eq!(report.changed_accounts, BTreeSet::from([a.id]));
    assert_eq!(report.paused_schedules, 1);
    assert!(!current.contains(a.id));
    assert_eq!(current.generation(b.id), before_b);
    assert_eq!(current.get(b.id).unwrap().as_str(), "synthetic-beta");
    assert_eq!(s.messages(a.id), &[message]);
    assert_eq!(s.account(a.id).unwrap(), &a);
    assert!(
        s.schedules
            .iter()
            .find(|j| j.target.id == a.id)
            .unwrap()
            .next_at_ms
            .is_none()
    );
    assert!(
        s.schedules
            .iter()
            .find(|j| j.target.id == b.id)
            .unwrap()
            .next_at_ms
            .is_some()
    );
    assert_eq!(
        serde_json::to_vec(&store.load().unwrap().schedules).unwrap(),
        serde_json::to_vec(&s.schedules).unwrap()
    );
    assert!(review.candidate(&s, &current).is_err());
}

#[test]
fn explicit_clear_review_rejects_replacement_and_rejoined_owner() {
    let (mut s, a, b, mut current) = dot_clear_fixture();
    let review = ClearSessionReview::prepare(&s, &current, a.id).unwrap();
    current.set(a.id, "different".into()).unwrap();
    current.set(a.id, "synthetic-alpha".into()).unwrap();
    assert!(!review.matches(&s, &current));
    assert!(review.candidate(&s, &current).is_err());
    let owner = s
        .create_owned_room("team", vec![a.id, b.id], crate::RoomMode::Manual)
        .unwrap();
    let review = ClearSessionReview::prepare(&s, &current, a.id).unwrap();
    assert_eq!(
        review.owner(),
        crate::room_ownership::RoomOwner::Group(owner)
    );
    s.remove_owned_member(owner, a.id).unwrap();
    s.add_owned_member(owner, a.id).unwrap();
    assert!(review.candidate(&s, &current).is_err());
    let review = ClearSessionReview::prepare(&s, &current, a.id).unwrap();
    let b_epoch = s.rooms[0].member_epoch(b.id).unwrap();
    let a_epoch = s.rooms[0].member_epoch(a.id).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir, &s);
    let next = review.candidate(&s, &current).unwrap();
    assert!(
        store
            .replace_credentials_fenced(
                &mut s,
                &mut current,
                next.clone(),
                std::slice::from_ref(&a),
                &BTreeSet::from([a.id])
            )
            .is_err()
    );
    assert!(current.contains(a.id));
    assert_eq!(s.rooms[0].member_epoch(a.id).unwrap(), a_epoch);
    store
        .replace_credentials_fenced(
            &mut s,
            &mut current,
            next,
            std::slice::from_ref(&a),
            &BTreeSet::new(),
        )
        .unwrap();
    assert_eq!(s.rooms[0].member_epoch(b.id).unwrap(), b_epoch);
    assert_ne!(s.rooms[0].member_epoch(a.id).unwrap(), a_epoch);
    assert!(s.rooms[0].members.contains(&a.id));
    assert!(current.contains(b.id));
}

#[test]
fn reviewed_install_never_clears_empty_and_only_publishes_explicit_target() {
    let (mut s, a, b, mut current) = dot_clear_fixture();
    let b_generation = current.generation(b.id);
    let a_generation = current.generation(a.id);
    for raw in [b"".as_slice(), b" ", b"rt_fake", b"bad token", b"bad\n"] {
        assert!(InstallSessionReview::prepare(&s, &current, a.id, raw, false).is_err());
        assert_eq!(current.generation(a.id), a_generation);
    }
    assert!(
        InstallSessionReview::prepare(&s, &current, a.id, br#"{"accessToken":""}"#, true).is_err()
    );
    let review =
        InstallSessionReview::prepare(&s, &current, a.id, b"synthetic-new", false).unwrap();
    assert!(review.replacing());
    assert!(review.candidate(&s, &current, false).is_err());
    assert_eq!(current.generation(a.id), a_generation);
    let review =
        InstallSessionReview::prepare(&s, &current, a.id, b"synthetic-new", false).unwrap();
    for account in [&a, &b] {
        s.add_schedule(
            Schedule::new(
                account.clone(),
                "future",
                "fixture",
                crate::now_ms(),
                60,
                None,
            )
            .unwrap(),
        )
        .unwrap();
    }
    let next = review.candidate(&s, &current, true).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir, &s);
    let report = store
        .replace_credentials_fenced(
            &mut s,
            &mut current,
            next,
            std::slice::from_ref(&a),
            &BTreeSet::new(),
        )
        .unwrap();
    assert_eq!(report.changed_accounts, BTreeSet::from([a.id]));
    assert_eq!(report.paused_schedules, 1);
    assert_ne!(current.generation(a.id), a_generation);
    assert_eq!(current.generation(b.id), b_generation);
    assert_eq!(current.get(a.id).unwrap().as_str(), "synthetic-new");
    assert_eq!(current.get(b.id).unwrap().as_str(), "synthetic-beta");
}

#[test]
fn reviewed_install_rejects_stale_generation_route_and_membership() {
    let (mut s, a, b, mut current) = dot_clear_fixture();
    let review =
        InstallSessionReview::prepare(&s, &current, a.id, b"synthetic-new", false).unwrap();
    current.set(a.id, "other".into()).unwrap();
    current.set(a.id, "synthetic-alpha".into()).unwrap();
    assert!(review.candidate(&s, &current, true).is_err());
    let review =
        InstallSessionReview::prepare(&s, &current, a.id, b"synthetic-new", false).unwrap();
    s.account_mut(a.id)
        .unwrap()
        .set_proxy("http://127.0.0.1:3128/")
        .unwrap();
    assert!(review.candidate(&s, &current, true).is_err());
    s.account_mut(a.id).unwrap().set_proxy("").unwrap();
    assert!(
        InstallSessionReview::prepare(
            &s,
            &current,
            a.id,
            br#"{"accessToken":"new-fixture","chatgptAccountId":"different"}"#,
            true
        )
        .is_err()
    );
    let review = InstallSessionReview::prepare(
        &s,
        &current,
        a.id,
        br#"{"accessToken":"new-fixture"}"#,
        true,
    )
    .unwrap();
    let group = s
        .create_owned_room("team", vec![a.id, b.id], crate::RoomMode::Manual)
        .unwrap();
    assert!(review.candidate(&s, &current, true).is_err());
    let review =
        InstallSessionReview::prepare(&s, &current, a.id, b"synthetic-new", false).unwrap();
    s.remove_owned_member(group, a.id).unwrap();
    s.add_owned_member(group, a.id).unwrap();
    assert!(review.candidate(&s, &current, true).is_err());
}

#[test]
fn reviewed_initial_install_and_identical_import_have_correct_generation() {
    let (s, a, _, mut current) = dot_clear_fixture();
    current.remove(a.id);
    let review = InstallSessionReview::prepare(
        &s,
        &current,
        a.id,
        br#"{"accessToken":"new-fixture"}"#,
        true,
    )
    .unwrap();
    assert!(!review.replacing());
    let next = review.candidate(&s, &current, true).unwrap();
    let generation = next.generation(a.id).unwrap();
    assert!(current.generation(a.id).is_none());
    let identical =
        InstallSessionReview::prepare(&s, &next, a.id, br#"{"accessToken":"new-fixture"}"#, true)
            .unwrap()
            .candidate(&s, &next, true)
            .unwrap();
    assert_eq!(identical.generation(a.id), Some(generation));
}

#[test]
fn pasted_session_review_pins_exact_generation_and_approval() {
    let mut s = Snapshot::default();
    let mut a = Account::new(
        "session fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    a.set_dot_account_id("workspace-fixture").unwrap();
    s.add_account(a.clone()).unwrap();
    let mut current = Credentials::default();
    current.set(a.id, "old-fixture".into()).unwrap();
    let raw=br#"{"accessToken":"new-session-fixture","account":{"id":"workspace-fixture","planType":"discarded"},"user":{"name":"discarded"}}"#;
    assert!(InstallSessionReview::prepare(&s, &current, a.id, raw, true).is_err());
    assert!(
        InstallSessionReview::prepare_session_record(&s, &current, a.id, raw)
            .unwrap()
            .candidate(&s, &current, false)
            .is_err()
    );
    let review = InstallSessionReview::prepare_session_record(&s, &current, a.id, raw).unwrap();
    current.set(a.id, "replacement-fixture".into()).unwrap();
    assert!(review.candidate(&s, &current, true).is_err());
    let review = InstallSessionReview::prepare_session_record(&s, &current, a.id, raw).unwrap();
    let next = review.candidate(&s, &current, true).unwrap();
    assert_eq!(next.get(a.id).unwrap().as_str(), "new-session-fixture");
    assert_eq!(current.get(a.id).unwrap().as_str(), "replacement-fixture");
}

#[test]
fn one_pasted_existing_credential_never_infers_or_replaces_workspace() {
    use crate::dot_account_create::NewDotCredentialKind as Kind;
    let mut state = Snapshot::default();
    let unbound = Account::new(
        "Default workspace",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    let mut explicit = Account::new(
        "Explicit workspace",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    explicit.set_dot_account_id("fixture-workspace").unwrap();
    state.add_account(unbound.clone()).unwrap();
    state.add_account(explicit.clone()).unwrap();
    let mut credentials = Credentials::default();
    credentials.set(explicit.id, "fixture-old".into()).unwrap();
    let old_generation = credentials.generation(explicit.id);
    let session = br#"{"accessToken":"fixture-session","account":{"id":"fixture-workspace","planType":"plus"},"user":{"name":"Discarded fixture"}}"#;
    assert!(matches!(
        InstallSessionReview::prepare_pasted(&state, &credentials, unbound.id, session),
        Err(Error::Invalid(
            "select matching workspace before session JSON import"
        ))
    ));
    assert!(state.account(unbound.id).unwrap().dot_account_id.is_none());

    for (raw, kind) in [
        (b"fixture-raw".as_slice(), Kind::AccessToken),
        (b" \tBearer fixture-raw \r\n".as_slice(), Kind::AccessToken),
        (
            br#"{"accessToken":"fixture-minimal","chatgptAccountId":"fixture-workspace"}"#,
            Kind::MinimalJson,
        ),
        (session, Kind::SessionJson),
    ] {
        let (review, observed) =
            InstallSessionReview::prepare_pasted(&state, &credentials, explicit.id, raw).unwrap();
        assert!(observed == kind);
        assert_eq!(review.account(), &explicit);
        assert!(review.replacing());
        assert!(review.candidate(&state, &credentials, false).is_err());
        assert_eq!(credentials.generation(explicit.id), old_generation);
    }
    for rejected in [
        br#"{"accessToken":"fixture","account":{"id":"different-workspace"}}"#.as_slice(),
        br#"{"accessToken":"fixture","account":null}"#,
        br#"{"accessToken":"fixture","account":{"id":"fixture-workspace"},"sessionToken":"NEVER"}"#,
        br#"{"accessToken":"fixture","account":{"id":"fixture-workspace"},"refreshToken":"NEVER"}"#,
        br#"{"accessToken":"fixture","account":{"id":"fixture-workspace"},"cookies":[]}"#,
        br#"{"accessToken":"fixture","accessToken":"duplicate"}"#,
        br#"[{"accessToken":"fixture"}]"#,
    ] {
        assert!(
            InstallSessionReview::prepare_pasted(&state, &credentials, explicit.id, rejected)
                .is_err()
        );
    }
    let (review, _) =
        InstallSessionReview::prepare_pasted(&state, &credentials, explicit.id, session).unwrap();
    let mut changed = credentials.clone();
    changed.set(explicit.id, "newer-credential".into()).unwrap();
    assert!(review.candidate(&state, &changed, true).is_err());
    let (review, _) =
        InstallSessionReview::prepare_pasted(&state, &credentials, explicit.id, session).unwrap();
    let next = review.candidate(&state, &credentials, true).unwrap();
    assert_eq!(next.get(explicit.id).unwrap().as_str(), "fixture-session");
    assert_eq!(
        credentials.get(explicit.id).unwrap().as_str(),
        "fixture-old"
    );
    assert!(!next.contains(unbound.id));
    let (review, kind) = InstallSessionReview::prepare_pasted(
        &state,
        &credentials,
        explicit.id,
        b" \tBearer fixture-raw \r\n",
    )
    .unwrap();
    assert!(kind == Kind::AccessToken);
    let next = review.candidate(&state, &credentials, true).unwrap();
    assert_eq!(next.get(explicit.id).unwrap().as_str(), "fixture-raw");
    assert_eq!(credentials.generation(explicit.id), old_generation);
    assert_eq!(state.account(explicit.id).unwrap(), &explicit);
}

#[test]
fn lifecycle_roundtrip_rejects_stale_per_account_credential_reviews_and_preserves_dormant_map() {
    use crate::account_lifecycle::{LifecycleReview, LifecycleState};
    use crate::{Account, Credentials, Provider, Snapshot, Store};
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("state.json")).lock().unwrap();
    let mut state = Snapshot::default();
    let account = Account::new(
        "Dormant fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    state.add_account(account.clone()).unwrap();
    store.save(&state).unwrap();
    let mut credentials = Credentials::default();
    credentials
        .set(account.id, "synthetic-original-token".into())
        .unwrap();
    let generation = credentials.generation(account.id);
    let clear = super::ClearSessionReview::prepare(&state, &credentials, account.id).unwrap();
    let install = super::InstallSessionReview::prepare(
        &state,
        &credentials,
        account.id,
        b"synthetic-new-token",
        false,
    )
    .unwrap();
    let protected = std::collections::BTreeSet::new();
    let archive = LifecycleReview::prepare(
        &state,
        &credentials,
        account.id,
        LifecycleState::Archived,
        &protected,
    )
    .unwrap();
    let approval = archive.id();
    store
        .confirm_account_lifecycle(&mut state, &credentials, archive, approval, &protected)
        .unwrap();
    assert!(state.is_account_archived(account.id));
    assert_eq!(credentials.generation(account.id), generation);
    assert_eq!(
        credentials.get(account.id).unwrap().as_str(),
        "synthetic-original-token"
    );
    assert!(!clear.matches(&state, &credentials));
    assert!(!install.matches(&state, &credentials));
    assert!(super::ClearSessionReview::prepare(&state, &credentials, account.id).is_err());
    assert!(
        super::InstallSessionReview::prepare(
            &state,
            &credentials,
            account.id,
            b"synthetic-new-token",
            false
        )
        .is_err()
    );
    // Explicit global vault maintenance is still historical: load/clear/merge
    // may preserve dormant account bytes, never authorizing their use.
    let unchanged = credentials.clone();
    let expected = state.accounts.clone();
    store
        .replace_credentials_fenced(
            &mut state,
            &mut credentials,
            unchanged,
            &expected,
            &protected,
        )
        .unwrap();
    assert_eq!(credentials.generation(account.id), generation);
    let restore = LifecycleReview::prepare(
        &state,
        &credentials,
        account.id,
        LifecycleState::Active,
        &protected,
    )
    .unwrap();
    let approval = restore.id();
    store
        .confirm_account_lifecycle(&mut state, &credentials, restore, approval, &protected)
        .unwrap();
    assert!(!state.is_account_archived(account.id));
    assert_eq!(credentials.generation(account.id), generation);
    assert_eq!(state.account(account.id).unwrap(), &account);
    assert!(clear.candidate(&state, &credentials).is_err());
    assert!(install.candidate(&state, &credentials, true).is_err());
    assert!(
        super::ClearSessionReview::prepare(&state, &credentials, account.id)
            .unwrap()
            .matches(&state, &credentials)
    );
    assert!(
        super::InstallSessionReview::prepare(
            &state,
            &credentials,
            account.id,
            b"synthetic-new-token",
            false
        )
        .unwrap()
        .matches(&state, &credentials)
    );
    // A separate explicit global Clear and later vault-like merge remains
    // available for historical account IDs. It cannot activate the route.
    let archive = LifecycleReview::prepare(
        &state,
        &credentials,
        account.id,
        LifecycleState::Archived,
        &protected,
    )
    .unwrap();
    let approval = archive.id();
    store
        .confirm_account_lifecycle(&mut state, &credentials, archive, approval, &protected)
        .unwrap();
    let dormant = credentials.clone();
    store
        .replace_credentials_fenced(
            &mut state,
            &mut credentials,
            Credentials::default(),
            &expected,
            &protected,
        )
        .unwrap();
    assert!(credentials.is_empty());
    store
        .replace_credentials_fenced(&mut state, &mut credentials, dormant, &expected, &protected)
        .unwrap();
    assert_eq!(
        credentials.get(account.id).unwrap().as_str(),
        "synthetic-original-token"
    );
    assert!(state.is_account_archived(account.id));
    assert!(
        state
            .active_account(account.id, crate::active_route::RouteUse::Management)
            .is_err()
    );
}
