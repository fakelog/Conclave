//! Local removal of one unused, unbound Dot account only. Never remove
//! histories, remote profiles, persisted credential vault entries, schedules,
//! group references or another account. Inspired by BotArk's account list
//! remove action; intentionally narrower than its provider cleanup.
use crate::{Account, Credentials, Error, Id, Provider, Result, Snapshot, Store};
use std::collections::BTreeSet;

/// Fast conservative check for the local UI. A reviewed candidate must also
/// pass full Snapshot validation (including historic cross-account references)
/// before the action may be confirmed. In-memory workers/drafts are supplied
/// by the caller; no remote request, credential read or vault access.
pub fn unused_dot_account<'a>(
    state: &'a Snapshot,
    id: Id,
    protected: &BTreeSet<Id>,
) -> Result<&'a Account> {
    let mut matches = state.accounts.iter().filter(|a| a.id == id);
    let account = matches.next().ok_or(Error::NotFound)?;
    if matches.next().is_some()
        || account.provider != Provider::Dot
        // Retain lifecycle revisions across restoration. The initial
        // archive feature is not a path to destructive record removal.
        || state.account_lifecycle_revision(id)?.is_some()
        || account.remote_profile.is_some()
        || account.remote_room.is_some()
        || account.local_session.is_some()
        // A legacy account with another provider's target must not be
        // treated as a definitely unused fresh Dot account.
        || account.hermes_session.is_some()
        || account.hark_project.is_some()
        || account.grok_agent.is_some()
        || account.ds_target.is_some()
        || account.cue_agent.is_some()
        || account.cue_task.is_some()
        || account.orca_bot.is_some()
        || account.orca_session.is_some()
        || account.antigravity_conversation.is_some()
        || account.gemini_web_conversation.is_some()
        || protected.contains(&id)
        || state.conversations.contains_key(&id)
        || state.saved_sessions.values().any(|c| c.account == id)
        || state.local_sessions.iter().any(|s| s.account == id)
        // A historical schedule can intentionally retain a missing account
        // target. Snapshot validation alone is insufficient for this fence.
        || state.schedules.iter().any(|s| s.target.id == id)
        || state.native_journal.records().iter().any(|r| r.account() == id)
        || state.option_send_journal.has_account(id)
        || state.dot_unsent.items().iter().any(|item| item.target().id == id)
    {
        return Err(Error::Conflict);
    }
    account.validate()?;
    state.require_direct_owner(id)?;
    state.require_no_private_account_note(id)?;
    state.require_no_private_account_facts(id)?;
    Ok(account)
}

/// An immutable, one-use review of the exact current local account, its
/// display pin and optional session credential generation. No token data.
pub struct UnusedDotRemovalReview {
    account: Account,
    pinned: bool,
    generation: Option<Id>,
    avatar_revision: Option<Id>,
}
impl UnusedDotRemovalReview {
    pub fn prepare(
        state: &Snapshot,
        credentials: &Credentials,
        id: Id,
        protected: &BTreeSet<Id>,
    ) -> Result<Self> {
        let account = unused_dot_account(state, id, protected)?.clone();
        // Validate original as well as the successor. Never remove a record
        // to hide a malformed duplicate or unrelated inconsistent workspace.
        state.validate()?;
        candidate(state, id)?;
        Ok(Self {
            account,
            pinned: state.is_account_pinned(id),
            generation: credentials.generation(id),
            avatar_revision: state.account_avatar_revision(id),
        })
    }
    pub fn account(&self) -> &Account {
        &self.account
    }
    pub fn pinned(&self) -> bool {
        self.pinned
    }
    pub fn has_session_credential(&self) -> bool {
        self.generation.is_some()
    }
    /// Fast identity/eligibility check for a rendered confirmation. The
    /// consuming confirmation also validates all historic references anew.
    pub fn current(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        protected: &BTreeSet<Id>,
    ) -> bool {
        let id = self.account.id;
        unused_dot_account(state, id, protected).is_ok_and(|a| a == &self.account)
            && state.is_account_pinned(id) == self.pinned
            && credentials.generation(id) == self.generation
            && state.account_avatar_revision(id) == self.avatar_revision
    }

    pub fn confirm(
        self,
        store: &Store,
        state: &mut Snapshot,
        credentials: &mut Credentials,
        protected: &BTreeSet<Id>,
        approved: bool,
    ) -> Result<Id> {
        if !approved || !self.current(state, credentials, protected) {
            return Err(Error::Conflict);
        }
        let id = self.account.id;
        state.validate()?;
        let next = candidate(state, id)?;
        // Store also validates persisted contents. Write before publication;
        // there is no cascade that removes references or any vault operation.
        // A crash/late fsync error can leave disk metadata removed, while
        // this process has not applied the removal; never auto-retry it.
        if state.account_avatars.contains_key(&id) {
            store.save_avatar_edit(
                state,
                &next,
                crate::account_avatar::AvatarWrite::RemoveAccount(id),
            )?;
        } else {
            store.save(&next)?;
        }
        *state = next;
        credentials.remove(id);
        Ok(id)
    }
}

fn candidate(state: &Snapshot, id: Id) -> Result<Snapshot> {
    let mut next = state.clone();
    let index = next
        .accounts
        .iter()
        .position(|a| a.id == id)
        .ok_or(Error::NotFound)?;
    next.forget_account_note_revision(id)?;
    next.forget_account_fact_revision(id)?;
    next.forget_account_avatar(id);
    next.forget_native_model_preference(id);
    next.accounts.remove(index);
    next.forget_account_pin(id);
    next.forget_account_section(id);
    // Includes all historic message/member, group forward/projection,
    // tombstone, pending-observation, Native, saved-session and queue refs.
    // Do not reconcile/prune them so any orphaned dependency fails closed.
    next.validate()?;
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Conversation, Delivery, Message, Role, RoomMode, dot_native_journal::NativeMode,
        schedule::Schedule,
    };

    fn fixture() -> (Snapshot, Credentials, Account, Account) {
        let mut state = Snapshot::default();
        let mut keys = Credentials::default();
        let first = Account::new(
            "Unused batch account",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let other = Account::new(
            "Other account",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        for (a, key) in [
            (&first, "fixture-private-first"),
            (&other, "fixture-private-other"),
        ] {
            state.add_account(a.clone()).unwrap();
            keys.set(a.id, key.into()).unwrap();
        }
        (state, keys, first, other)
    }

    #[test]
    fn exact_local_removal_keeps_other_account_and_vault_bytes() {
        let (mut state, mut keys, a, other) = fixture();
        state.set_account_pinned(a.id, true).unwrap();
        state.set_account_pinned(other.id, true).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let vault_path = dir.path().join("credentials.vault");
        let vault_fixture = b"synthetic opaque encrypted vault fixture";
        std::fs::write(&vault_path, vault_fixture).unwrap();
        let store = Store::new(path.clone()).lock().unwrap();
        store.save(&state).unwrap();
        let before = std::fs::read(&path).unwrap();
        let protected = BTreeSet::new();
        let review = |state: &Snapshot, keys: &Credentials| {
            UnusedDotRemovalReview::prepare(state, keys, a.id, &protected).unwrap()
        };
        let original = review(&state, &keys);
        assert_eq!(original.account(), &a);
        assert!(original.pinned() && original.has_session_credential());
        assert!(
            original
                .confirm(&store, &mut state, &mut keys, &protected, false)
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);

        let unapproved = review(&state, &keys);
        assert!(
            unapproved
                .confirm(
                    &Store::new(path.clone()),
                    &mut state,
                    &mut keys,
                    &protected,
                    true
                )
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert!(keys.contains(a.id));

        let pin_stale = review(&state, &keys);
        state.set_account_pinned(a.id, false).unwrap();
        assert!(
            pin_stale
                .confirm(&store, &mut state, &mut keys, &protected, true)
                .is_err()
        );
        state.set_account_pinned(a.id, true).unwrap();
        let key_stale = review(&state, &keys);
        keys.set(a.id, "fixture-new-key".into()).unwrap();
        assert!(
            key_stale
                .confirm(&store, &mut state, &mut keys, &protected, true)
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);

        let account_stale = review(&state, &keys);
        state.account_mut(a.id).unwrap().name = "changed after review".into();
        assert!(
            account_stale
                .confirm(&store, &mut state, &mut keys, &protected, true)
                .is_err()
        );
        state.account_mut(a.id).unwrap().name = a.name.clone();

        let active_stale = review(&state, &keys);
        let blocked = BTreeSet::from([a.id]);
        assert!(
            active_stale
                .confirm(&store, &mut state, &mut keys, &blocked, true)
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);
        let other_generation = keys.generation(other.id);
        let positive = review(&state, &keys);
        assert_eq!(
            positive
                .confirm(&store, &mut state, &mut keys, &protected, true)
                .unwrap(),
            a.id
        );
        assert_eq!(state.accounts, vec![other.clone()]);
        assert!(!keys.contains(a.id));
        assert_eq!(keys.generation(other.id), other_generation);
        assert_eq!(
            keys.get(other.id).unwrap().as_str(),
            "fixture-private-other"
        );
        assert!(state.is_account_pinned(other.id));
        assert!(!state.is_account_pinned(a.id));
        let durable = store.load().unwrap();
        assert_eq!(durable.accounts, state.accounts);
        assert!(durable.is_account_pinned(other.id));
        assert_eq!(std::fs::read(vault_path).unwrap(), vault_fixture);
        let raw = std::fs::read_to_string(path).unwrap();
        assert!(!raw.contains("fixture-private") && !raw.contains("fixture-new-key"));
    }

    #[test]
    fn rejects_bound_grouped_or_historical_account_dependencies() {
        let (state, keys, a, other) = fixture();
        let protected = BTreeSet::new();
        let blocked = |s: &Snapshot| {
            assert!(UnusedDotRemovalReview::prepare(s, &keys, a.id, &protected).is_err());
        };
        let mut bound = state.clone();
        bound.account_mut(a.id).unwrap().remote_profile = Some("profile".into());
        bound.account_mut(a.id).unwrap().remote_room = Some("room".into());
        blocked(&bound);
        blocked(&{
            let mut x = state.clone();
            x.rooms.push(
                crate::Room::new("Fixture group", vec![a.id, other.id], RoomMode::Manual).unwrap(),
            );
            x
        });
        // A historical group contribution from a departed member is not
        // current ownership, but removal would orphan its author reference.
        let mut historical = state.clone();
        let mut room =
            crate::Room::new("Historical group", vec![other.id], RoomMode::Manual).unwrap();
        room.messages.push(
            Message::new(
                Role::Assistant,
                "retained group contribution".into(),
                Some(a.id),
                Delivery::Accepted,
            )
            .unwrap(),
        );
        historical.rooms.push(room);
        historical.validate().unwrap();
        assert!(historical.require_direct_owner(a.id).is_ok());
        blocked(&historical);

        let mut direct = state.clone();
        direct.conversations.insert(
            a.id,
            Conversation {
                account: a.id,
                messages: vec![],
            },
        );
        blocked(&direct);
        let mut saved = state.clone();
        saved.saved_sessions.insert(
            format!("{}:remote:old", a.id),
            Conversation {
                account: a.id,
                messages: vec![],
            },
        );
        blocked(&saved);

        let mut scheduled = state.clone();
        let mut route = a.clone();
        route.remote_profile = Some("old-profile".into());
        route.remote_room = Some("old-room".into());
        let mut schedule =
            Schedule::new(route.clone(), "Old schedule", "fixture prompt", 1, 5, None).unwrap();
        schedule.next_at_ms = None;
        scheduled.schedules.push(schedule);
        scheduled.validate().unwrap();
        blocked(&scheduled);

        let mut native = state.clone();
        native
            .native_journal
            .claim(
                &route,
                "native-thread",
                NativeMode::ExistingThread,
                "fixture-model",
                "medium",
                "fixture prompt",
                1,
            )
            .unwrap();
        native.validate().unwrap();
        blocked(&native);

        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(&bound).unwrap();
        store
            .enqueue_dot_unsent(&mut bound, a.id, &keys, "retained unsent".into())
            .unwrap();
        *bound.account_mut(a.id).unwrap() = a.clone();
        bound.reconcile_unsent_routes();
        bound.validate().unwrap();
        blocked(&bound);

        let mut duplicate = state.clone();
        duplicate.accounts.push(a.clone());
        blocked(&duplicate);
        assert!(
            UnusedDotRemovalReview::prepare(&state, &keys, a.id, &BTreeSet::from([a.id])).is_err()
        );
    }

    #[test]
    fn late_historic_reference_prevents_confirm_even_if_fast_pin_matches() {
        let (mut state, mut keys, a, other) = fixture();
        let protected = BTreeSet::new();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(&state).unwrap();
        let review = UnusedDotRemovalReview::prepare(&state, &keys, a.id, &protected).unwrap();
        let mut room = crate::Room::new("Other group", vec![other.id], RoomMode::Manual).unwrap();
        room.messages.push(
            Message::new(
                Role::Assistant,
                "historical reference".into(),
                Some(a.id),
                Delivery::Accepted,
            )
            .unwrap(),
        );
        state.rooms.push(room);
        store.save(&state).unwrap();
        let before = std::fs::read(store.path()).unwrap();
        assert!(
            review
                .confirm(&store, &mut state, &mut keys, &protected, true)
                .is_err()
        );
        assert!(state.account(a.id).is_ok() && keys.contains(a.id));
        assert_eq!(std::fs::read(store.path()).unwrap(), before);
    }
}
