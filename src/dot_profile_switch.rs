//! Explicit Dot profile activation. BotArk MIT dotClient.ts selectDotProfile
//! reads the selected profile and its room before activation. Our existing
//! strict DM member proof is the gate; no history fetch/merge or fallback.
use crate::{
    Account, Error, Id, Provider, Result, Snapshot, Store,
    active_route::RouteUse,
    dot::{Profile, valid_id},
    dot_room_proof::DotRoomProof,
    room_dispatch_fence::{dot_alias, pending_account, require_direct_write_idle},
    room_ownership::RoomOwner,
};
use std::collections::BTreeSet;

#[derive(Clone, PartialEq, Eq)]
pub struct ProfileSwitchPlan {
    source: Account,
    profile: String,
    expected_room: Option<String>,
    lifecycle_revision: Option<Id>,
    aliases: Vec<(Account, Option<Id>)>,
}
fn candidate_aliases(
    state: &Snapshot,
    source: &Account,
    candidate: &Account,
    blocked: &BTreeSet<Id>,
) -> Result<Vec<(Account, Option<Id>)>> {
    state.require_no_archived_alias(candidate)?;
    require_direct_write_idle(state, source.id)?;
    if blocked.contains(&source.id) {
        return Err(Error::Conflict);
    }
    let mut aliases = Vec::new();
    for other in state
        .accounts
        .iter()
        .filter(|a| dot_alias(source, a) || dot_alias(candidate, a))
    {
        // Old route and prospective route share the same admission fence;
        // no grouped alias or outstanding local claim/worker.
        if blocked.contains(&other.id)
            || pending_account(state, other.id)
            || state.room_owner(other.id)? != RoomOwner::Direct
        {
            return Err(Error::Conflict);
        }
        // A local alias with contradictory known target IDs is not
        // another copy of this exact prospective remote identity.
        if dot_alias(candidate, other)
            && (other
                .remote_profile
                .as_ref()
                .is_some_and(|p| candidate.remote_profile.as_ref().is_some_and(|c| c != p))
                || other
                    .remote_room
                    .as_ref()
                    .is_some_and(|r| candidate.remote_room.as_ref().is_some_and(|c| c != r)))
        {
            return Err(Error::Conflict);
        }
        aliases.push((other.clone(), state.account_lifecycle_revision(other.id)?));
    }
    Ok(aliases)
}
impl ProfileSwitchPlan {
    /// UI passes the explicitly displayed roster room; CLI supplies the
    /// exact user-requested profile ID without guessing a room.
    pub fn new(
        state: &Snapshot,
        id: Id,
        profile: &str,
        expected_room: Option<&str>,
        blocked: &BTreeSet<Id>,
    ) -> Result<Self> {
        if !valid_id(profile) || expected_room.is_some_and(|room| !valid_id(room)) {
            return Err(Error::Invalid("exact Dot profile selection"));
        }
        let source = state
            .active_account(id, RouteUse::Direct)?
            .account()
            .clone();
        if source.provider != Provider::Dot {
            return Err(Error::Unsupported);
        }
        let mut candidate = source.clone();
        candidate.remote_profile = Some(profile.to_owned());
        candidate.remote_room = expected_room.map(str::to_owned);
        if source.remote_room == candidate.remote_room
            && source.remote_room.is_some()
            && source.remote_profile.as_ref().is_some_and(|p| p != profile)
        {
            return Err(Error::Conflict);
        }
        let aliases = candidate_aliases(state, &source, &candidate, blocked)?;
        Ok(Self {
            source,
            profile: profile.to_owned(),
            expected_room: expected_room.map(str::to_owned),
            lifecycle_revision: state.account_lifecycle_revision(id)?,
            aliases,
        })
    }
    pub fn account(&self) -> &Account {
        &self.source
    }
    pub fn profile(&self) -> &str {
        &self.profile
    }
    pub fn matches_current(&self, state: &Snapshot, blocked: &BTreeSet<Id>) -> bool {
        Self::new(
            state,
            self.source.id,
            &self.profile,
            self.expected_room.as_deref(),
            blocked,
        )
        .is_ok_and(|current| current == *self)
    }
    pub(crate) fn candidate(&self, profile: &Profile) -> Result<Account> {
        if profile.id != self.profile
            || !valid_id(&profile.room)
            || self
                .expected_room
                .as_ref()
                .is_some_and(|room| room != &profile.room)
            || (self.source.remote_room.as_deref() == Some(profile.room.as_str())
                && self
                    .source
                    .remote_profile
                    .as_ref()
                    .is_some_and(|id| id != &profile.id))
        {
            return Err(Error::Conflict);
        }
        let mut account = self.source.clone();
        account.remote_profile = Some(profile.id.clone());
        account.remote_room = Some(profile.room.clone());
        account.validate()?;
        Ok(account)
    }
}
/// Only the fresh provider proof can create this opaque, one-use result.
/// The complete remote member evidence and raw credential are never saved.
pub struct VerifiedProfileSwitch {
    plan: ProfileSwitchPlan,
    profile: Profile,
    candidate: Account,
    proof: DotRoomProof,
}
impl VerifiedProfileSwitch {
    pub(crate) fn observed(
        plan: ProfileSwitchPlan,
        profile: Profile,
        candidate: Account,
        proof: DotRoomProof,
        secret: &str,
    ) -> Result<Self> {
        if plan.candidate(&profile)? != candidate
            || !proof.matches(&candidate, secret)
            || proof.profile() != profile.id
            || proof.room() != profile.room
        {
            return Err(Error::Conflict);
        }
        Ok(Self {
            plan,
            profile,
            candidate,
            proof,
        })
    }
}
/// Synthetic native fixture only: the exact same strict profile parser,
/// candidate identity and DM participant proof construct the opaque result.
/// No network and no bypass of either the proof or Store admission checks.
#[cfg(feature = "desktop-smoke")]
#[doc(hidden)]
pub fn verified_profile_switch_for_desktop_fixture(
    plan: ProfileSwitchPlan,
    secret: &str,
    profile: &serde_json::Value,
    room: &serde_json::Value,
) -> Result<VerifiedProfileSwitch> {
    // Prevent accidental use with a real credential in a smoke build.
    if secret != "synthetic-profile-switch-roundtrip-only" {
        return Err(Error::Conflict);
    }
    let profile = crate::dot::parse_profile(profile)?;
    let candidate = plan.candidate(&profile)?;
    let proof = DotRoomProof::from_observed(&candidate, secret, profile.clone(), room)?;
    VerifiedProfileSwitch::observed(plan, profile, candidate, proof, secret)
}

impl Store {
    /// Revalidate current source and prospective aliases, apply local archive
    /// switch to a scratch snapshot, save atomically, then publish. No
    /// remote request, history merge, auto-select or implicit retry here.
    pub fn save_verified_dot_profile_switch(
        &self,
        state: &mut Snapshot,
        result: VerifiedProfileSwitch,
        secret: &str,
        blocked: &BTreeSet<Id>,
    ) -> Result<Profile> {
        let VerifiedProfileSwitch {
            plan,
            profile,
            candidate,
            proof,
        } = result;
        if !plan.matches_current(state, blocked)
            || plan.candidate(&profile)? != candidate
            || !proof.matches(&candidate, secret)
            || proof.profile() != profile.id
            || proof.room() != profile.room
        {
            return Err(Error::Conflict);
        }
        // CLI may only have learned the room in the explicit profile GET;
        // check aliases of that freshly observed exact room too.
        let _ = candidate_aliases(state, &plan.source, &candidate, blocked)?;
        let mut next = state.clone();
        next.choose_dot(plan.source.id, &profile)?;
        next.active_account_for(&candidate, RouteUse::Direct)?;
        self.save(&next)?;
        *state = next;
        Ok(profile)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Adapter, Delivery, Message, Role};
    use serde_json::{Value, json};
    use std::{
        io::{Read, Write},
        net::TcpListener,
        sync::atomic::AtomicBool,
        thread,
        time::{Duration, Instant},
    };
    fn account(name: &str, profile: &str, room: &str) -> Account {
        let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some(profile.into());
        a.remote_room = Some(room.into());
        a.dot_account_id = Some("workspace-fixture".into());
        a
    }
    fn fixture() -> (tempfile::TempDir, Store, Snapshot, Account, Message) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut state = Snapshot::default();
        let a = account("Selected", "old-profile", "old-room");
        state.add_account(a.clone()).unwrap();
        let old = Message::new(
            Role::Assistant,
            "Existing private old-room text".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        state.append(a.id, old.clone()).unwrap();
        store.save(&state).unwrap();
        (dir, store, state, a, old)
    }
    fn profile() -> Value {
        json!({"id":"new-profile","display_name":"New Dot","messaging_room_id":"new-room","status":"active","active_root_thread_id":"new-thread"})
    }
    fn room() -> Value {
        json!({"type":"DM","app_source":"chatgpt:messaging","id":"new-room","aeon_id":"new-profile","members":[{"account_user_id":"fixture-dot","aeon_id":"new-profile"},{"account_user_id":"fixture-human"}]})
    }
    fn server(steps: Vec<(&'static str, Value)>) -> (url::Url, thread::JoinHandle<()>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        l.set_nonblocking(true).unwrap();
        let root =
            url::Url::parse(&format!("http://{}/backend-api", l.local_addr().unwrap())).unwrap();
        let handle = thread::spawn(move || {
            for (expected, doc) in steps {
                let start = Instant::now();
                let mut stream = loop {
                    match l.accept() {
                        Ok((s, _)) => break s,
                        Err(e)
                            if e.kind() == std::io::ErrorKind::WouldBlock
                                && start.elapsed() < Duration::from_secs(5) =>
                        {
                            thread::sleep(Duration::from_millis(5))
                        }
                        Err(e) => panic!("fixture exhausted: {e}"),
                    }
                };
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    let mut b = [0u8];
                    stream.read_exact(&mut b).unwrap();
                    request.push(b[0]);
                    assert!(request.len() < 65536);
                }
                let request = String::from_utf8(request).unwrap();
                assert_eq!(request.lines().next(), Some(expected));
                let lowered = request.to_ascii_lowercase();
                assert!(lowered.contains("authorization: bearer fixture-profile-token"));
                assert!(lowered.contains("chatgpt-account-id: workspace-fixture"));
                assert!(lowered.contains("x-openai-expected-account-id: workspace-fixture"));
                let body = doc.to_string();
                write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
            }
            let until = Instant::now() + Duration::from_millis(250);
            while Instant::now() < until {
                assert!(
                    l.accept().is_err(),
                    "unexpected extra request or history merge"
                );
                thread::sleep(Duration::from_millis(5));
            }
        });
        (root, handle)
    }
    const PROFILE: &str = "GET /backend-api/tbo/new-profile HTTP/1.1";
    const ROOM: &str = "GET /backend-api/messaging/rooms/new-room HTTP/1.1";
    #[test]
    fn profile_switch_exact_candidate_dm_proof_before_atomic_archive_activation() {
        let blocked = BTreeSet::new();
        for expected_room in [Some("new-room"), None] {
            let (_dir, store, mut state, a, old) = fixture();
            let before = std::fs::read(store.path()).unwrap();
            // GUI exact roster and CLI exact profile variants share proof.
            let plan = ProfileSwitchPlan::new(&state, a.id, "new-profile", expected_room, &blocked)
                .unwrap();
            let (root, witness) = server(vec![(PROFILE, profile()), (ROOM, room())]);
            let verified = Adapter::for_account(&a)
                .unwrap()
                .dot_verify_profile_switch_fixture(
                    plan,
                    Some("fixture-profile-token"),
                    &AtomicBool::new(false),
                    root,
                )
                .unwrap();
            witness.join().unwrap();
            assert_eq!(std::fs::read(store.path()).unwrap(), before);
            assert_eq!(state.account(a.id).unwrap(), &a);
            assert_eq!(state.messages(a.id), std::slice::from_ref(&old));
            let selected = store
                .save_verified_dot_profile_switch(
                    &mut state,
                    verified,
                    "fixture-profile-token",
                    &blocked,
                )
                .unwrap();
            assert_eq!(selected.room, "new-room");
            assert_eq!(
                state.account(a.id).unwrap().remote_profile.as_deref(),
                Some("new-profile")
            );
            assert_eq!(
                state.account(a.id).unwrap().remote_room.as_deref(),
                Some("new-room")
            );
            assert!(state.messages(a.id).is_empty());
            assert!(
                state
                    .saved_sessions
                    .values()
                    .any(|c| c.account == a.id && c.messages == vec![old.clone()])
            );
            assert_eq!(
                store.load().unwrap().account(a.id).unwrap(),
                state.account(a.id).unwrap()
            );
        }
    }
    #[test]
    fn profile_switch_foreign_room_member_and_stale_callback_never_publish() {
        let (_dir, store, mut state, a, _old) = fixture();
        let before = std::fs::read(store.path()).unwrap();
        let blocked = BTreeSet::new();
        let mut changed_profile = profile();
        changed_profile["messaging_room_id"] = json!("other-room");
        let mut foreign_room = room();
        foreign_room["aeon_id"] = json!("foreign-profile");
        let mut foreign_member = room();
        foreign_member["members"][0]["aeon_id"] = json!("foreign-member");
        let mut duplicate_actor = room();
        duplicate_actor["members"][1]["account_user_id"] = json!("fixture-dot");
        for steps in [
            vec![(PROFILE, changed_profile)],
            vec![(PROFILE, profile()), (ROOM, foreign_room)],
            vec![(PROFILE, profile()), (ROOM, foreign_member)],
            vec![(PROFILE, profile()), (ROOM, duplicate_actor)],
        ] {
            let plan =
                ProfileSwitchPlan::new(&state, a.id, "new-profile", Some("new-room"), &blocked)
                    .unwrap();
            let (root, witness) = server(steps);
            assert!(
                Adapter::for_account(&a)
                    .unwrap()
                    .dot_verify_profile_switch_fixture(
                        plan,
                        Some("fixture-profile-token"),
                        &AtomicBool::new(false),
                        root
                    )
                    .is_err()
            );
            witness.join().unwrap();
            assert_eq!(std::fs::read(store.path()).unwrap(), before);
            assert_eq!(state.account(a.id).unwrap(), &a);
        }
        // Even valid proof is not authority for a changed current credential.
        let plan = ProfileSwitchPlan::new(&state, a.id, "new-profile", Some("new-room"), &blocked)
            .unwrap();
        let (root, witness) = server(vec![(PROFILE, profile()), (ROOM, room())]);
        let verified = Adapter::for_account(&a)
            .unwrap()
            .dot_verify_profile_switch_fixture(
                plan,
                Some("fixture-profile-token"),
                &AtomicBool::new(false),
                root,
            )
            .unwrap();
        witness.join().unwrap();
        assert!(
            store
                .save_verified_dot_profile_switch(
                    &mut state,
                    verified,
                    "replacement-fixture-token",
                    &blocked
                )
                .is_err()
        );
        assert_eq!(std::fs::read(store.path()).unwrap(), before);
    }
    #[test]
    fn profile_switch_prospective_alias_conflict_busy_and_new_alias_fenced() {
        let (_dir, store, mut state, a, _old) = fixture();
        let blocked = BTreeSet::new();
        let conflicting = account("Contradictory alias", "new-profile", "different-room");
        let cid = conflicting.id;
        state.add_account(conflicting).unwrap();
        assert!(
            ProfileSwitchPlan::new(&state, a.id, "new-profile", Some("new-room"), &blocked)
                .is_err()
        );
        state.account_mut(cid).unwrap().remote_room = Some("new-room".into());
        assert!(
            ProfileSwitchPlan::new(
                &state,
                a.id,
                "new-profile",
                Some("new-room"),
                &BTreeSet::from([cid])
            )
            .is_err()
        );
        // An exact idle direct alias is not unconditionally forbidden.
        let plan = ProfileSwitchPlan::new(&state, a.id, "new-profile", Some("new-room"), &blocked)
            .unwrap();
        assert!(plan.matches_current(&state, &blocked));
        state
            .create_owned_room("Own alias", vec![cid], crate::RoomMode::Manual)
            .unwrap();
        assert!(!plan.matches_current(&state, &blocked));
        assert!(
            ProfileSwitchPlan::new(&state, a.id, "new-profile", Some("new-room"), &blocked)
                .is_err()
        );
        // A valid proof taken before a newly admitted alias/lease cannot
        // switch the original local route; no persistence on failure.
        state.remove_owned_member(state.rooms[0].id, cid).unwrap();
        let plan = ProfileSwitchPlan::new(&state, a.id, "new-profile", Some("new-room"), &blocked)
            .unwrap();
        let (root, witness) = server(vec![(PROFILE, profile()), (ROOM, room())]);
        let verified = Adapter::for_account(&a)
            .unwrap()
            .dot_verify_profile_switch_fixture(
                plan,
                Some("fixture-profile-token"),
                &AtomicBool::new(false),
                root,
            )
            .unwrap();
        witness.join().unwrap();
        let before = std::fs::read(store.path()).unwrap();
        assert!(
            store
                .save_verified_dot_profile_switch(
                    &mut state,
                    verified,
                    "fixture-profile-token",
                    &BTreeSet::from([cid])
                )
                .is_err()
        );
        assert_eq!(std::fs::read(store.path()).unwrap(), before);
    }
}
