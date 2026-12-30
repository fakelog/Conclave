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

/// One explicit, local-only account credential removal review. Pin the
/// account, credential generation and continuous ownership epoch, not the
/// credential value. This is not a provider sign-out or vault deletion.
#[derive(Clone)]
pub struct ClearSessionReview {
    account: Account,
    generation: Id,
    lifecycle_revision: Option<Id>,
    owner: crate::room_ownership::RoomOwner,
    membership: Option<crate::MemberEpoch>,
}

impl ClearSessionReview {
    pub fn prepare(state: &Snapshot, credentials: &Credentials, id: Id) -> Result<Self> {
        use crate::room_ownership::RoomOwner;
        let active = state.active_account(id, crate::active_route::RouteUse::Management)?;
        let account = active.account().clone();
        if account.provider != crate::Provider::Dot {
            return Err(Error::Conflict);
        }
        let generation = credentials.generation(id).ok_or(Error::MissingCredential)?;
        let owner = active.owner();
        let membership = match owner {
            RoomOwner::Direct => None,
            RoomOwner::Group(room) => Some(
                state
                    .rooms
                    .iter()
                    .find(|r| r.id == room)
                    .ok_or(Error::Conflict)?
                    .member_epoch(id)?,
            ),
        };
        Ok(Self {
            account,
            generation,
            lifecycle_revision: state.account_lifecycle_revision(id)?,
            owner,
            membership,
        })
    }

    pub fn account(&self) -> &Account {
        &self.account
    }

    pub fn owner(&self) -> crate::room_ownership::RoomOwner {
        self.owner
    }

    pub fn matches(&self, state: &Snapshot, credentials: &Credentials) -> bool {
        Self::prepare(state, credentials, self.account.id).is_ok_and(|fresh| {
            fresh.account == self.account
                && fresh.generation == self.generation
                && fresh.lifecycle_revision == self.lifecycle_revision
                && fresh.owner == self.owner
                && fresh.membership == self.membership
        })
    }

    /// Prepare the exact successor map only after approval. The caller must
    /// publish via replace_credentials_fenced, never assign the map directly.
    pub fn candidate(&self, state: &Snapshot, credentials: &Credentials) -> Result<Credentials> {
        if !self.matches(state, credentials) {
            return Err(Error::Conflict);
        }
        let mut next = credentials.clone();
        next.remove(self.account.id);
        Ok(next)
    }
}

/// User-reviewed, immutable access token input. Its target and ownership
/// are exact, and existing credential generation is pinned. The secret resides
/// only in the non-cloneable CredentialImport's zeroizing allocation.
pub struct InstallSessionReview {
    import: crate::dot_credentials::CredentialImport,
    generation: Option<Id>,
    lifecycle_revision: Option<Id>,
    owner: crate::room_ownership::RoomOwner,
    membership: Option<crate::MemberEpoch>,
}
impl InstallSessionReview {
    fn ownership(
        state: &Snapshot,
        id: Id,
    ) -> Result<(crate::room_ownership::RoomOwner, Option<crate::MemberEpoch>)> {
        use crate::room_ownership::RoomOwner;
        let owner = state
            .active_account(id, crate::active_route::RouteUse::Management)?
            .owner();
        let membership = match owner {
            RoomOwner::Direct => None,
            RoomOwner::Group(room) => Some(
                state
                    .rooms
                    .iter()
                    .find(|r| r.id == room)
                    .ok_or(Error::Conflict)?
                    .member_epoch(id)?,
            ),
        };
        Ok((owner, membership))
    }

    /// Explicit raw bearer or strict single JSON import, never account discovery,
    /// token renewal, refresh-token input or implicit account creation.
    pub fn prepare(
        state: &Snapshot,
        credentials: &Credentials,
        id: Id,
        raw: &[u8],
        json: bool,
    ) -> Result<Self> {
        Self::prepare_with(state, credentials, id, |a| {
            if json {
                crate::dot_credentials::CredentialImport::prepare(a, raw)
            } else {
                crate::dot_credentials::CredentialImport::prepare_access_token(a, raw)
            }
        })
    }

    /// Explicitly distinguish pasted session JSON from the minimal record and
    /// raw token flows; only this branch accepts the session-shaped metadata.
    pub fn prepare_session_record(
        state: &Snapshot,
        credentials: &Credentials,
        id: Id,
        raw: &[u8],
    ) -> Result<Self> {
        Self::prepare_with(state, credentials, id, |a| {
            crate::dot_credentials::CredentialImport::prepare_session_record(a, raw)
        })
    }

    /// Same one-field strict classifier as New bot, but an existing account
    /// must retain its exact workspace. A session may not create a candidate
    /// workspace here; the existing strict explicit-route parser is used.
    pub fn prepare_pasted(
        state: &Snapshot,
        credentials: &Credentials,
        id: Id,
        raw: &[u8],
    ) -> Result<(Self, crate::dot_account_create::NewDotCredentialKind)> {
        use crate::dot_account_create::NewDotCredentialKind as Kind;
        let kind = Kind::classify_pasted(raw)?;
        let review = match kind {
            Kind::AccessToken => Self::prepare_with(state, credentials, id, |a| {
                crate::dot_credentials::CredentialImport::prepare_pasted_access_token(a, raw)
            })?,
            Kind::MinimalJson => Self::prepare(state, credentials, id, raw, true)?,
            Kind::SessionJson => Self::prepare_session_record(state, credentials, id, raw)?,
        };
        Ok((review, kind))
    }

    fn prepare_with(
        state: &Snapshot,
        credentials: &Credentials,
        id: Id,
        parse: impl FnOnce(&Account) -> Result<crate::dot_credentials::CredentialImport>,
    ) -> Result<Self> {
        let active = state.active_account(id, crate::active_route::RouteUse::Management)?;
        let a = active.account();
        let generation = credentials.generation(id);
        if credentials.contains(id) && generation.is_none() {
            return Err(Error::Conflict);
        }
        let (owner, membership) = Self::ownership(state, id)?;
        let import = parse(a)?;
        Ok(Self {
            import,
            generation,
            lifecycle_revision: state.account_lifecycle_revision(id)?,
            owner,
            membership,
        })
    }

    pub fn account(&self) -> &Account {
        self.import.target()
    }
    pub fn replacing(&self) -> bool {
        self.generation.is_some()
    }
    pub fn owner(&self) -> crate::room_ownership::RoomOwner {
        self.owner
    }
    pub fn matches(&self, state: &Snapshot, credentials: &Credentials) -> bool {
        let id = self.account().id;
        state
            .active_account_for(self.account(), crate::active_route::RouteUse::Management)
            .is_ok()
            && credentials.contains(id) == self.generation.is_some()
            && credentials.generation(id) == self.generation
            && state
                .account_lifecycle_revision(id)
                .is_ok_and(|r| r == self.lifecycle_revision)
            && Self::ownership(state, id).is_ok_and(|p| p == (self.owner, self.membership))
    }

    /// One-use candidate for the durable fence, only after explicit confirm.
    pub fn candidate(
        self,
        state: &Snapshot,
        credentials: &Credentials,
        approved: bool,
    ) -> Result<Credentials> {
        if !approved || !self.matches(state, credentials) {
            return Err(Error::Conflict);
        }
        let mut next = credentials.clone();
        let current = state.account(self.account().id)?;
        self.import.install(current, &mut next, true)?;
        Ok(next)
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
        mut next_credentials: Credentials,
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
                || state
                    .rooms
                    .iter()
                    .any(|r| r.members.contains(id) && (r.active.is_some() || !r.queue.is_empty()))
                || crate::room_dispatch_fence::active_wire_claim(state, *id)
                || crate::room_dispatch_fence::option_claim_on_route(state, *id)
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
        // The exact account row cannot establish credential identity.
        // Renew continuous membership observation boundaries for affected
        // grouped accounts, and retire their old accepted cursor and pending
        // metadata. Historical private/group messages remain untouched.
        // A different epoch also invalidates stale recipient/review pins.
        let now = crate::now_ms().max(1);
        let mut memberships_changed = false;
        for room in &mut next.rooms {
            for member in &room.members {
                if report.changed_accounts.contains(member) {
                    let floor = room
                        .member_epochs
                        .get(member)
                        .map_or(now, |old| old.joined_at_ms.max(now));
                    room.member_epochs.insert(
                        *member,
                        crate::MemberEpoch {
                            id: Id::new_v4(),
                            joined_at_ms: floor,
                        },
                    );
                    room.member_deliveries.remove(member);
                    memberships_changed = true;
                }
            }
        }
        let retired = if memberships_changed {
            next.reconcile_group_observations()?
        } else {
            0
        };
        if report.paused_schedules != 0 || memberships_changed || retired != 0 {
            self.save(&next)?;
            *state = next;
        }
        // Last step only, after durable pause. Errors above leave both inputs
        // unchanged and the rejected cloned secrets are zeroized on drop.
        next_credentials.rebase_generations(current);
        *current = next_credentials;
        Ok(report)
    }
}
#[cfg(test)]
#[path = "credential_fence_tests.rs"]
mod tests;
