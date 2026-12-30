//! Shared native-only durable turn boundary for CLI and GPUI.
//! No transport, credential persistence or Calpico projection.
use crate::{
    Account, Credentials, Error, Id, Provider, Result, Snapshot, Store,
    active_route::{RouteUse, WorkerRoutePin},
    dot_native::{NativeThreadTarget, NativeTurnEvent, NativeTurnObservation},
    dot_native_journal::{NativeClaim, NativeMode, NativeState},
};

use std::sync::{Arc, atomic::AtomicBool};

pub struct NativeClaimSpec<'a> {
    pub account: &'a Account,
    pub thread: &'a str,
    pub mode: NativeMode,
    pub model: &'a str,
    pub effort: &'a str,
    pub prompt: &'a str,
}
/// Borrow the original admitted native claim and actual worker result,
/// together with the completion time. No new transport authority.
pub struct NativeChallengeFinish<'a> {
    pub claim: &'a NativeClaim,
    pub result: &'a Result<NativeTurnObservation>,
    pub now: u64,
}
fn scope(state: &Snapshot, expected: &Account, target: &NativeThreadTarget) -> Result<()> {
    state.active_account_for(expected, RouteUse::Direct)?;
    if NativeThreadTarget::new(expected, target.thread())? != *target {
        return Err(Error::Conflict);
    }
    Ok(())
}
fn commit(store: &Store, state: &mut Snapshot, candidate: Snapshot) -> Result<()> {
    store.save(&candidate)?;
    *state = candidate;
    Ok(())
}
impl Snapshot {
    fn require_current_native_challenge(
        &self,
        credentials: &Credentials,
        pin: &WorkerRoutePin,
        lease: Option<&Arc<AtomicBool>>,
        claim: &NativeClaim,
        result: &Result<NativeTurnObservation>,
    ) -> Result<()> {
        let account = pin.account();
        let target = claim.draft().target();
        if !matches!(result, Err(Error::DotChallenge))
            || account.provider != Provider::Dot
            || !credentials.contains(account.id)
            || target.account() != account.id
        {
            return Err(Error::Conflict);
        }
        scope(self, account, target)?;
        pin.require_current_callback(self, credentials, lease)?;
        self.native_journal.validate()?;
        if !claim.matches_initial_record(self.native_journal.get(claim.id())?) {
            return Err(Error::Conflict);
        }
        Ok(())
    }

    /// Ephemeral current pre-upgrade evidence for the caller to prevent
    /// automatic work immediately. Not proof of a durable pause or finish.
    pub fn current_native_challenge_account(
        &self,
        credentials: &Credentials,
        pin: &WorkerRoutePin,
        lease: Option<&Arc<AtomicBool>>,
        claim: &NativeClaim,
        result: &Result<NativeTurnObservation>,
    ) -> Option<Id> {
        self.require_current_native_challenge(credentials, pin, lease, claim, result)
            .is_ok()
            .then_some(pin.account().id)
    }
}

impl Store {
    /// A new ephemeral claim is returned only after durable save. Exact
    /// account owner/route, existing native ID, prompt and model/effort.
    pub fn claim_native_turn(
        &self,
        state: &mut Snapshot,
        spec: NativeClaimSpec<'_>,
        now: u64,
    ) -> Result<NativeClaim> {
        let a = spec.account;
        let target = NativeThreadTarget::new(a, spec.thread)?;
        scope(state, a, &target)?;
        crate::room_dispatch_fence::require_direct_write_idle(state, a.id)?;
        let mut next = state.clone();
        let claim = next.native_journal.claim(
            a,
            spec.thread,
            spec.mode,
            spec.model,
            spec.effort,
            spec.prompt,
            now,
        )?;
        commit(self, state, next)?;
        Ok(claim)
    }
    /// Persist exact scoped adapter event before acknowledging it to a worker.
    pub fn commit_native_event(
        &self,
        state: &mut Snapshot,
        expected: &Account,
        id: Id,
        target: &NativeThreadTarget,
        event: NativeTurnEvent,
        now: u64,
    ) -> Result<()> {
        scope(state, expected, target)?;
        let mut next = state.clone();
        next.native_journal.event(id, target, event, now)?;
        commit(self, state, next)
    }
    /// Persist a correctly scoped final result (accepted alone is not reply).
    pub fn commit_native_finish(
        &self,
        state: &mut Snapshot,
        expected: &Account,
        id: Id,
        target: &NativeThreadTarget,
        result: Result<NativeTurnObservation>,
        now: u64,
    ) -> Result<NativeState> {
        scope(state, expected, target)?;
        let mut next = state.clone();
        next.native_journal.finish(id, target, result, now)?;
        let status = next.native_journal.get(id)?.state();
        commit(self, state, next)?;
        Ok(status)
    }
    /// The Native App-Server reports typed HTTP challenge only during
    /// WebSocket upgrade, before any session or turn event. Require the
    /// original pristine claim and current actual worker lease; preserve
    /// any accepted/terminal or contradictory evidence unchanged.
    pub fn commit_native_challenge_finish(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        pin: &WorkerRoutePin,
        lease: Option<&Arc<AtomicBool>>,
        completion: NativeChallengeFinish<'_>,
    ) -> Result<NativeState> {
        let NativeChallengeFinish { claim, result, now } = completion;
        state.require_current_native_challenge(credentials, pin, lease, claim, result)?;
        let account = pin.account();
        let target = claim.draft().target();
        let mut next = state.clone();
        next.native_journal
            .finish(claim.id(), target, Err(Error::DotChallenge), now)?;
        if next.native_journal.get(claim.id())?.state() != NativeState::Unknown {
            return Err(Error::Conflict);
        }
        next.pause_enabled_dot_schedules(account);
        // The original durable claim has already saved. Never retry a
        // different prior or fall back to an ordinary completion on failure.
        self.save_schedule_challenge_exact(state, &next)?;
        *state = next;
        Ok(NativeState::Unknown)
    }

    /// Stop local uncertainty only: no remote action. If exact remote terminal
    /// evidence is already durable, preserve it. Deliberately does not require
    /// current route ownership: stale routes cannot project remote evidence,
    /// but may retire their old local active claim by exact journal identity.
    pub fn mark_native_unknown(
        &self,
        state: &mut Snapshot,
        id: Id,
        target: &NativeThreadTarget,
        now: u64,
    ) -> Result<NativeState> {
        let row = state.native_journal.get(id)?;
        if row.account() != target.account() || row.thread() != target.thread() {
            return Err(Error::Conflict);
        }
        if !row.state().active() {
            return Ok(row.state());
        }
        let mut next = state.clone();
        next.native_journal
            .finish(id, target, Err(Error::Local), now)?;
        commit(self, state, next)?;
        Ok(NativeState::Unknown)
    }
}

#[cfg(test)]
mod challenge_tests {
    use super::*;
    use crate::{dot_native::NativeMessageObservation, schedule::Schedule};

    #[test]
    fn atomic_native_upgrade_challenge_exact_pristine_claim_or_no_change() {
        for mode in [NativeMode::ExistingThread, NativeMode::ExplicitResume] {
            for case in [
                "current",
                "generic403",
                "foreign-lease",
                "cancelled",
                "credential",
                "route",
                "literal",
                "creation",
                "mode",
                "stale-disk",
                "accepted",
                "completed",
            ] {
                let dir = tempfile::tempdir().unwrap();
                let store = Store::new(dir.path().join("workspace.json"))
                    .lock()
                    .unwrap();
                let mut account =
                    Account::new("fixture", Provider::Dot, Provider::Dot.default_url(), "")
                        .unwrap();
                account.remote_profile = Some("native-fixture-profile".into());
                account.remote_room = Some("native-fixture-room".into());
                let mut other = account.clone();
                other.id = Id::new_v4();
                other.remote_room = Some("native-other-room".into());
                let mut state = Snapshot::default();
                state.add_account(account.clone()).unwrap();
                state.add_account(other.clone()).unwrap();
                let first = state
                    .add_schedule(
                        Schedule::new(account.clone(), "first", "prompt", 0, 1, Some(10)).unwrap(),
                    )
                    .unwrap();
                let second = state
                    .add_schedule(Schedule::new(other, "other", "prompt", 0, 1, Some(10)).unwrap())
                    .unwrap();
                store.save(&state).unwrap();
                let mut creds = Credentials::default();
                creds
                    .set(account.id, "synthetic-native-fixture-token".into())
                    .unwrap();
                let pin =
                    WorkerRoutePin::capture(&state, &creds, account.id, RouteUse::Direct).unwrap();
                let lease = pin.cancellation();
                let claim = store
                    .claim_native_turn(
                        &mut state,
                        NativeClaimSpec {
                            account: &account,
                            thread: "th-fixture",
                            mode,
                            model: "gpt-6-astra",
                            effort: "medium",
                            prompt: "literal native prompt",
                        },
                        100,
                    )
                    .unwrap();
                let target = claim.draft().target().clone();
                assert_eq!(
                    state
                        .native_journal
                        .get(claim.id())
                        .unwrap()
                        .created_at_ms(),
                    100
                );
                if case == "credential" {
                    creds.set(account.id, "fixture-replaced".into()).unwrap();
                }
                if case == "cancelled" {
                    lease.store(true, std::sync::atomic::Ordering::Release);
                }
                if case == "route" {
                    state.account_mut(account.id).unwrap().remote_room =
                        Some("changed-room".into());
                }
                if matches!(case, "literal" | "creation" | "mode") {
                    let mut json = serde_json::to_value(&state).unwrap();
                    let row = &mut json["native_journal"]["records"][0];
                    match case {
                        "literal" => row["prompt"] = serde_json::json!("different prompt"),
                        "creation" => {
                            row["created_at_ms"] = serde_json::json!(101);
                            row["updated_at_ms"] = serde_json::json!(101);
                        }
                        "mode" => {
                            row["mode"] =
                                serde_json::to_value(if mode == NativeMode::ExistingThread {
                                    NativeMode::ExplicitResume
                                } else {
                                    NativeMode::ExistingThread
                                })
                                .unwrap()
                        }
                        _ => unreachable!(),
                    }
                    state = serde_json::from_value(json).unwrap();
                }
                if matches!(case, "accepted" | "completed") {
                    store
                        .commit_native_event(
                            &mut state,
                            &account,
                            claim.id(),
                            &target,
                            NativeTurnEvent::Accepted {
                                turn_id: "turn-fixture".into(),
                            },
                            101,
                        )
                        .unwrap();
                    let message = NativeMessageObservation {
                        item_id: "item-fixture".into(),
                        text: "durable item".into(),
                    };
                    store
                        .commit_native_event(
                            &mut state,
                            &account,
                            claim.id(),
                            &target,
                            NativeTurnEvent::Message(message.clone()),
                            102,
                        )
                        .unwrap();
                    if case == "completed" {
                        store
                            .commit_native_finish(
                                &mut state,
                                &account,
                                claim.id(),
                                &target,
                                Ok(NativeTurnObservation {
                                    target: target.clone(),
                                    turn_id: "turn-fixture".into(),
                                    messages: vec![message],
                                    tools: vec![],
                                }),
                                103,
                            )
                            .unwrap();
                    }
                }
                if case == "stale-disk" {
                    let mut disk: Snapshot =
                        serde_json::from_slice(&std::fs::read(store.path()).unwrap()).unwrap();
                    disk.schedules
                        .iter_mut()
                        .find(|s| s.id == first)
                        .unwrap()
                        .name = "external fixture".into();
                    std::fs::write(store.path(), serde_json::to_vec(&disk).unwrap()).unwrap();
                }
                let previous = std::fs::read(store.path()).unwrap();
                let foreign = Arc::new(AtomicBool::new(false));
                let live = if case == "foreign-lease" {
                    &foreign
                } else {
                    &lease
                };
                let result = Err(if case == "generic403" {
                    Error::Http(403)
                } else {
                    Error::DotChallenge
                });
                assert_eq!(
                    state.current_native_challenge_account(
                        &creds,
                        &pin,
                        Some(live),
                        &claim,
                        &result
                    ),
                    matches!(case, "current" | "stale-disk").then_some(account.id),
                    "ephemeral proof: {mode:?}/{case}"
                );
                let finish = |state: &mut Snapshot| {
                    store.commit_native_challenge_finish(
                        state,
                        &creds,
                        &pin,
                        Some(live),
                        NativeChallengeFinish {
                            claim: &claim,
                            result: &result,
                            now: 104,
                        },
                    )
                };
                let settled = finish(&mut state);
                if case == "current" {
                    assert_eq!(settled.unwrap(), NativeState::Unknown);
                    let row = state.native_journal.get(claim.id()).unwrap();
                    assert_eq!(row.state(), NativeState::Unknown);
                    assert_eq!(row.prompt(), "literal native prompt");
                    assert_eq!(row.mode(), mode);
                    assert_eq!(row.created_at_ms(), 100);
                    assert_eq!(row.updated_at_ms(), 104);
                    assert!(row.remote_turn_id().is_none());
                    assert!(
                        state
                            .schedules
                            .iter()
                            .find(|s| s.id == first)
                            .unwrap()
                            .next_at_ms
                            .is_none()
                    );
                    let committed = std::fs::read(store.path()).unwrap();
                    let disk: Snapshot = serde_json::from_slice(&committed).unwrap();
                    assert_eq!(disk.native_journal, state.native_journal);
                    assert_eq!(disk.schedules, state.schedules);
                    assert_eq!(
                        state.current_native_challenge_account(
                            &creds,
                            &pin,
                            Some(live),
                            &claim,
                            &result
                        ),
                        None
                    );
                    assert!(finish(&mut state).is_err());
                    assert_eq!(std::fs::read(store.path()).unwrap(), committed);
                    assert!(state.messages(account.id).is_empty());
                } else {
                    assert!(settled.is_err(), "{mode:?}/{case}");
                    assert_eq!(std::fs::read(store.path()).unwrap(), previous);
                    assert!(
                        state
                            .schedules
                            .iter()
                            .find(|s| s.id == first)
                            .unwrap()
                            .next_at_ms
                            .is_some()
                    );
                    if matches!(case, "accepted" | "completed") {
                        let row = state.native_journal.get(claim.id()).unwrap();
                        assert_eq!(
                            row.state(),
                            if case == "accepted" {
                                NativeState::Accepted
                            } else {
                                NativeState::Completed
                            }
                        );
                        assert_eq!(row.messages()[0].text, "durable item");
                    }
                }
                assert!(
                    state
                        .schedules
                        .iter()
                        .find(|s| s.id == second)
                        .unwrap()
                        .next_at_ms
                        .is_some()
                );
            }
        }
    }
}
