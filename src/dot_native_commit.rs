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
