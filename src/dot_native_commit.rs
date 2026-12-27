//! Shared native-only durable turn boundary for CLI and GPUI.
//! No transport or credentials in this module; no Calpico projection.
use crate::{
    Account, Delivery, Error, Id, Result, Snapshot, Store,
    dot_native::{NativeThreadTarget, NativeTurnEvent, NativeTurnObservation},
    dot_native_journal::{NativeClaim, NativeMode, NativeState},
};

pub struct NativeClaimSpec<'a> {
    pub account: &'a Account,
    pub thread: &'a str,
    pub mode: NativeMode,
    pub model: &'a str,
    pub effort: &'a str,
    pub prompt: &'a str,
}
fn scope(state: &Snapshot, expected: &Account, target: &NativeThreadTarget) -> Result<()> {
    state.require_direct_owner(expected.id)?;
    if state.account(expected.id)? != expected
        || NativeThreadTarget::new(expected, target.thread())? != *target
    {
        return Err(Error::Conflict);
    }
    Ok(())
}
fn commit(store: &Store, state: &mut Snapshot, candidate: Snapshot) -> Result<()> {
    store.save(&candidate)?;
    *state = candidate;
    Ok(())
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
        if state
            .messages(a.id)
            .iter()
            .any(|m| matches!(m.delivery, Delivery::Pending | Delivery::Sending))
            || state.saved_sessions.values().any(|c| {
                c.account == a.id
                    && c.messages
                        .iter()
                        .any(|m| matches!(m.delivery, Delivery::Pending | Delivery::Sending))
            })
            || state
                .schedules
                .iter()
                .any(|s| s.target.id == a.id && s.pending())
        {
            return Err(Error::Conflict);
        }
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
