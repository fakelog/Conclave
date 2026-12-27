//! Credential replacement is a schedule authorization boundary. Exact account
//! metadata does not establish that two credentials identify the same owner.
//! Keep credential comparisons session-local and persist the pause before any
//! new credentials are made available to dispatchers.
use crate::{Account, Credentials, Error, Id, Result, Snapshot, Store};
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FenceReport {
    /// Account IDs only; never credential values, equality proofs or hashes.
    pub changed_accounts: BTreeSet<Id>,
    pub paused_schedules: usize,
}

impl Credentials {
    /// Compare only in memory. Absence is not proof of a never-used account:
    /// the old credential may have disappeared when the process restarted.
    pub fn changed_accounts(&self, next: &Self) -> BTreeSet<Id> {
        self.0
            .keys()
            .chain(next.0.keys())
            .filter(|id| self.0.get(id) != next.0.get(id))
            .copied()
            .collect()
    }
}

impl Store {
    /// Commit schedule pauses before publishing a prepared full credential map.
    ///
    /// Prepare `next_credentials` by cloning `current` then applying the
    /// reviewed unlock/import/vault operation to the clone. `expected_accounts`
    /// must be captured before preparation (including before asynchronous vault
    /// work). Each changed ID must still refer to that exact Account.
    ///
    /// Caller must serialize this operation with dispatch and credential
    /// mutations and ensure no changed account has a live operation or queued
    /// room dispatch. Pass the account IDs currently blocked by those operations
    /// in `blocked_accounts`; the function rejects any intersection. Pending
    /// journal claims are *not* erased/replayed; normal recovery can mark them
    /// unknown, or their already-running operation can report its exact result.
    pub fn replace_credentials_fenced(
        &self,
        state: &mut Snapshot,
        current: &mut Credentials,
        next_credentials: Credentials,
        expected_accounts: &[Account],
        blocked_accounts: &BTreeSet<Id>,
    ) -> Result<FenceReport> {
        let changed_accounts = current.changed_accounts(&next_credentials);
        for id in &changed_accounts {
            let account = state.account(*id)?;
            let mut expected = expected_accounts.iter().filter(|a| a.id == *id);
            if expected.next() != Some(account)
                || expected.next().is_some()
                || blocked_accounts.contains(id)
            {
                return Err(Error::Conflict);
            }
        }

        // Even an orphan unchanged credential must not be retained in a newly
        // published map. Reject stale vault results rather than silently route.
        if next_credentials
            .0
            .keys()
            .any(|id| state.account(*id).is_err())
        {
            return Err(Error::Conflict);
        }

        let mut report = FenceReport {
            changed_accounts,
            paused_schedules: 0,
        };
        let mut next = state.clone();
        for schedule in &mut next.schedules {
            if report.changed_accounts.contains(&schedule.target.id)
                && schedule.next_at_ms.is_some()
            {
                schedule.pause();
                report.paused_schedules += 1;
            }
        }
        if report.paused_schedules != 0 {
            self.save(&next)?;
            *state = next;
        }
        // Last step only, after durable pause. Errors above leave both inputs
        // unchanged and the rejected cloned secrets are zeroized on drop.
        *current = next_credentials;
        Ok(report)
    }
}
#[cfg(test)]
#[path = "credential_fence_tests.rs"]
mod tests;
