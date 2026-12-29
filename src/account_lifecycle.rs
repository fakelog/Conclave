//! Private candidate for reviewed reversible local Dot-account retirement.
//! No provider calls, credential mutation, group detach, schedule pause,
//! history rewrite or automatic reactivation. UI/CLI admission is a separate
//! integration prerequisite; callers must prove all volatile work is idle.
use crate::{
    Account, Credentials, Delivery, Error, Id, Provider, Result, Snapshot, Store,
    account_archive_eligibility::{require_archive_idle, require_archive_idle_for},
    dot_native_journal::NativeState,
    room_dispatch_fence::dot_alias,
    schedule::Outcome,
};
use ring::digest::{Context, SHA256};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, io::Write};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LifecycleState {
    Archived,
    Active,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LifecycleRecord {
    account: Id,
    revision: Id,
    state: LifecycleState,
}

impl Snapshot {
    fn lifecycle_record(&self, id: Id) -> Result<Option<&LifecycleRecord>> {
        let mut matches = self.account_lifecycle.iter().filter(|r| r.account == id);
        let record = matches.next();
        if matches.next().is_some()
            || record.is_some_and(|r| r.account.is_nil() || r.revision.is_nil())
        {
            return Err(Error::Conflict);
        }
        Ok(record)
    }

    /// Missing record means a legacy active account. Invalid/ambiguous
    /// lifecycle state never authorizes a route.
    pub fn is_account_archived(&self, id: Id) -> bool {
        match self.lifecycle_record(id) {
            Ok(Some(record)) => record.state == LifecycleState::Archived,
            Ok(None) => false,
            Err(_) => true,
        }
    }

    /// Nondefault revision survives Restore, so an old detached pin cannot
    /// become valid again through Archive -> Restore with unchanged Account.
    pub fn account_lifecycle_revision(&self, id: Id) -> Result<Option<Id>> {
        Ok(self.lifecycle_record(id)?.map(|record| record.revision))
    }

    pub(crate) fn require_active_lifecycle(&self, id: Id) -> Result<()> {
        if self.is_account_archived(id) {
            return Err(Error::Conflict);
        }
        Ok(())
    }

    /// A retired profile/room remains reserved. Fail closed even on a
    /// staged malformed state before Snapshot validation and persistence.
    pub(crate) fn require_no_archived_alias(&self, account: &Account) -> Result<()> {
        if !self.account_lifecycle.is_empty()
            && self
                .accounts
                .iter()
                .any(|other| dot_alias(account, other) && self.is_account_archived(other.id))
        {
            return Err(Error::Conflict);
        }
        Ok(())
    }
}

pub(crate) fn validate_for_snapshot(state: &Snapshot) -> Result<()> {
    if state.account_lifecycle.len() > 512 {
        return Err(Error::Limit);
    }
    let mut accounts = BTreeSet::new();
    let mut revisions = BTreeSet::new();
    let mut archived = Vec::new();
    for record in &state.account_lifecycle {
        if record.account.is_nil()
            || record.revision.is_nil()
            || !accounts.insert(record.account)
            || !revisions.insert(record.revision)
        {
            return Err(Error::Conflict);
        }
        let account = state.account(record.account)?;
        if account.provider != Provider::Dot {
            return Err(Error::Conflict);
        }
        if record.state == LifecycleState::Archived {
            // All known durable blockers are invariants, not only UI
            // checks. Store::load validates BEFORE restart recovery.
            archived.push(account);
        }
    }
    require_archive_idle_for(state, &archived, &BTreeSet::new())
}

/// Bounded nonsecret counts shown in the explicit local review, not a
/// transport receipt. Unknown remains Unknown; neither action acknowledges
/// or resolves a remote delivery, reruns a job or rewrites any evidence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LifecycleSummary {
    pub messages: usize,
    pub saved_messages: usize,
    pub unknown_messages: usize,
    pub retained_native_runs: usize,
    pub unknown_native_runs: usize,
    pub retained_schedules: usize,
    pub unknown_schedule_runs: usize,
    pub session_credential_present: bool,
}
fn summary(state: &Snapshot, account: &Account, credentials: &Credentials) -> LifecycleSummary {
    let id = account.id;
    let messages = state.messages(id);
    let saved = state.saved_sessions.values().filter(|c| c.account == id);
    let native = state
        .native_journal
        .records()
        .iter()
        .filter(|r| r.account() == id);
    let schedules = state
        .schedules
        .iter()
        .filter(|s| s.target.id == id || dot_alias(account, &s.target));
    LifecycleSummary {
        messages: messages.len(),
        saved_messages: saved.clone().map(|c| c.messages.len()).sum(),
        unknown_messages: messages
            .iter()
            .chain(saved.flat_map(|c| &c.messages))
            .filter(|m| m.delivery == Delivery::Unknown)
            .count(),
        retained_native_runs: native.clone().count(),
        unknown_native_runs: native
            .filter(|r| {
                matches!(
                    r.state(),
                    NativeState::Unknown | NativeState::RemoteCompletedWithoutResult
                )
            })
            .count(),
        retained_schedules: schedules.clone().count(),
        unknown_schedule_runs: schedules
            .flat_map(|s| &s.history)
            .filter(|run| run.outcome == Outcome::Unknown)
            .count(),
        session_credential_present: credentials.contains(id),
    }
}

// Intentionally conservative whole-workspace CAS for this rare explicit
// lifecycle review. Hash streaming serialization only at review/confirm,
// never on paint, route lookup or worker callback. No cloned history or
// persisted/exported digest, and no credential bytes in Snapshot.
struct DigestWriter(Context);
impl Write for DigestWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
fn snapshot_digest(state: &Snapshot) -> Result<[u8; 32]> {
    let mut writer = DigestWriter(Context::new(&SHA256));
    serde_json::to_writer(&mut writer, state).map_err(|_| Error::Local)?;
    writer
        .0
        .finish()
        .as_ref()
        .try_into()
        .map_err(|_| Error::Local)
}

/// Opaque, non-cloneable, one-shot review. The UI owner supplies all exact
/// in-memory work/lease protections and explicit confirmation for this ID.
pub struct LifecycleReview {
    id: Id,
    account: Account,
    prior_revision: Option<Id>,
    target: LifecycleState,
    credential_generation: Option<Id>,
    summary: LifecycleSummary,
    digest: [u8; 32],
}
impl LifecycleReview {
    pub fn prepare(
        state: &Snapshot,
        credentials: &Credentials,
        account: Id,
        target: LifecycleState,
        protected: &BTreeSet<Id>,
    ) -> Result<Self> {
        state.validate()?;
        let account = state.account(account)?;
        if account.provider != Provider::Dot
            || state.is_account_archived(account.id) == (target == LifecycleState::Archived)
        {
            return Err(Error::Conflict);
        }
        require_archive_idle(state, account, protected)?;
        Ok(Self {
            id: Id::new_v4(),
            account: account.clone(),
            prior_revision: state.account_lifecycle_revision(account.id)?,
            target,
            credential_generation: credentials.generation(account.id),
            summary: summary(state, account, credentials),
            digest: snapshot_digest(state)?,
        })
    }
    pub fn id(&self) -> Id {
        self.id
    }
    pub fn account(&self) -> &Account {
        &self.account
    }
    pub fn target(&self) -> LifecycleState {
        self.target
    }
    pub fn summary(&self) -> LifecycleSummary {
        self.summary
    }
    /// Explicit revalidation, not a paint-time affordance. The full
    /// workspace digest is checked exclusively by consuming Store commit.
    pub fn same_scope(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        protected: &BTreeSet<Id>,
    ) -> bool {
        state
            .account(self.account.id)
            .is_ok_and(|a| a == &self.account)
            && state
                .account_lifecycle_revision(self.account.id)
                .is_ok_and(|r| r == self.prior_revision)
            && state.is_account_archived(self.account.id)
                != (self.target == LifecycleState::Archived)
            && credentials.generation(self.account.id) == self.credential_generation
            && require_archive_idle(state, &self.account, protected).is_ok()
    }
}
impl Store {
    /// After consuming the exact review, write a single candidate snapshot.
    /// On success publish ONLY its lifecycle record change; no credential
    /// access/mutation, no resume, no provider call. A late filesystem error
    /// is not permission to retry an uncertain commit.
    pub fn confirm_account_lifecycle(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        review: LifecycleReview,
        expected_review: Id,
        protected: &BTreeSet<Id>,
    ) -> Result<()> {
        if review.id != expected_review || !review.same_scope(state, credentials, protected) {
            return Err(Error::Conflict);
        }
        state.validate()?;
        if snapshot_digest(state)? != review.digest {
            return Err(Error::Conflict);
        }
        let mut next = state.clone();
        let record = LifecycleRecord {
            account: review.account.id,
            revision: Id::new_v4(),
            state: review.target,
        };
        if let Some(previous) = next
            .account_lifecycle
            .iter_mut()
            .find(|r| r.account == record.account)
        {
            *previous = record;
        } else {
            next.account_lifecycle.push(record);
        }
        self.save(&next)?;
        *state = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Conversation, Message, Role, RoomMode,
        active_route::{RouteUse, WorkerRoutePin, preflight_cli_route},
        dot_native_journal::NativeMode,
        schedule::Schedule,
    };

    fn dot(name: &str) -> Account {
        let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some(format!("profile-{name}"));
        a.remote_room = Some(format!("room-{name}"));
        a
    }
    fn fixture() -> (Snapshot, Credentials, Account, Account) {
        let mut state = Snapshot::default();
        let a = dot("Alpha");
        let b = dot("Beta");
        state.add_account(a.clone()).unwrap();
        state.add_account(b.clone()).unwrap();
        let mut keys = Credentials::default();
        keys.set(a.id, "synthetic-token-alpha".into()).unwrap();
        keys.set(b.id, "synthetic-token-beta".into()).unwrap();
        (state, keys, a, b)
    }
    fn preserve_only(state: &Snapshot) -> serde_json::Value {
        let mut value = serde_json::to_value(state).unwrap();
        value.as_object_mut().unwrap().remove("account_lifecycle");
        value
    }
    fn prepare(
        state: &Snapshot,
        keys: &Credentials,
        id: Id,
        target: LifecycleState,
    ) -> LifecycleReview {
        LifecycleReview::prepare(state, keys, id, target, &BTreeSet::new()).unwrap()
    }
    fn commit(store: &Store, state: &mut Snapshot, keys: &Credentials, review: LifecycleReview) {
        let id = review.id();
        store
            .confirm_account_lifecycle(state, keys, review, id, &BTreeSet::new())
            .unwrap();
    }
    fn record(account: Id, state: LifecycleState) -> LifecycleRecord {
        LifecycleRecord {
            account,
            revision: Id::new_v4(),
            state,
        }
    }

    #[test]
    fn legacy_omission_and_strict_record_validation() {
        let (state, _, a, _) = fixture();
        let old = serde_json::to_vec_pretty(&state).unwrap();
        assert!(
            serde_json::to_value(&state)
                .unwrap()
                .get("account_lifecycle")
                .is_none()
        );
        let decoded: Snapshot = serde_json::from_slice(&old).unwrap();
        assert_eq!(serde_json::to_vec_pretty(&decoded).unwrap(), old);
        assert_eq!(decoded.account_lifecycle_revision(a.id).unwrap(), None);
        assert!(!decoded.is_account_archived(a.id));

        let mut valid = state.clone();
        valid
            .account_lifecycle
            .push(record(a.id, LifecycleState::Archived));
        valid.validate().unwrap();
        let value = serde_json::to_value(&valid).unwrap();
        assert_eq!(value["account_lifecycle"][0]["state"], "archived");
        for (key, replacement) in [
            ("revision", serde_json::json!(Id::nil())),
            ("account", serde_json::json!(Id::nil())),
            ("account", serde_json::json!(Id::new_v4())),
            ("state", serde_json::json!("disabled")),
            ("unknown", serde_json::json!(true)),
        ] {
            let mut malformed = value.clone();
            malformed["account_lifecycle"][0][key] = replacement;
            assert!(
                serde_json::from_value::<Snapshot>(malformed)
                    .map_or(true, |s| s.validate().is_err()),
                "{key}"
            );
        }
        let mut duplicate = valid.clone();
        duplicate
            .account_lifecycle
            .push(record(a.id, LifecycleState::Active));
        assert!(duplicate.validate().is_err());
        assert!(duplicate.is_account_archived(a.id));

        let mut non_dot = state.clone();
        let other = Account::new(
            "Other",
            Provider::Hermes,
            Provider::Hermes.default_url(),
            Provider::Hermes.default_model(),
        )
        .unwrap();
        let id = other.id;
        non_dot.add_account(other).unwrap();
        non_dot
            .account_lifecycle
            .push(record(id, LifecycleState::Active));
        assert!(non_dot.validate().is_err());

        let (mut dup_rev, _, a, b) = fixture();
        let witness = record(a.id, LifecycleState::Active);
        let another = LifecycleRecord {
            account: b.id,
            ..witness.clone()
        };
        dup_rev.account_lifecycle.extend([witness, another]);
        assert!(dup_rev.validate().is_err());
    }

    #[test]
    fn archive_restore_preserve_unknown_history_and_credentials_and_fence_aba() {
        let (mut state, keys, a, b) = fixture();
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::new(tmp.path().join("workspace.json"))
            .lock()
            .unwrap();
        for (role, delivery, text) in [
            (
                Role::Assistant,
                Delivery::Accepted,
                "historical private answer",
            ),
            (Role::User, Delivery::Unknown, "uncertain direct send"),
        ] {
            state
                .append(
                    a.id,
                    Message::new(role, text.into(), None, delivery).unwrap(),
                )
                .unwrap();
        }
        state.saved_sessions.insert(
            format!("{}:remote:old-room", a.id),
            Conversation {
                account: a.id,
                messages: vec![
                    Message::new(
                        Role::User,
                        "uncertain saved send".into(),
                        None,
                        Delivery::Unknown,
                    )
                    .unwrap(),
                ],
            },
        );
        state.set_account_pinned(a.id, true).unwrap();
        // Keep a previous member's public row without creating a new
        // group ownership route or moving private history to the group.
        let group = state
            .create_owned_room("Former group", vec![a.id, b.id], RoomMode::Manual)
            .unwrap();
        state.rooms[0].messages.push(
            Message::new(
                Role::Assistant,
                "former public contribution".into(),
                Some(a.id),
                Delivery::Accepted,
            )
            .unwrap(),
        );
        state.remove_owned_member(group, a.id).unwrap();

        let job = state
            .add_schedule(Schedule::new(a.clone(), "Retained job", "Later", 1, 1, Some(5)).unwrap())
            .unwrap();
        let claim = state
            .claim_schedule(job, 60_001, false, true)
            .unwrap()
            .unwrap();
        state
            .finish_schedule(job, claim.run, Err(Error::Protocol), 60_002)
            .unwrap();
        state.pause_schedule(job).unwrap();
        let native = state
            .native_journal
            .claim(
                &a,
                "thread-fixture",
                NativeMode::ExistingThread,
                "fixture-model",
                "medium",
                "fixture Native prompt",
                10,
            )
            .unwrap();
        state.native_journal.recover_after_restart(20);
        assert_eq!(
            state.native_journal.get(native.id()).unwrap().state(),
            NativeState::Unknown
        );
        let scope = crate::account_notes::AccountNoteScope::capture(&state, a.id).unwrap();
        let note = crate::account_notes::AccountNoteReview::prepare(
            &state,
            &scope,
            Some("private retained note"),
        )
        .unwrap();
        let id = note.id();
        store.save_account_note(&mut state, note, id).unwrap();
        store.save(&state).unwrap();

        let before = preserve_only(&state);
        let generation = keys.generation(a.id);
        let old_pin = WorkerRoutePin::capture(&state, &keys, a.id, RouteUse::Direct).unwrap();
        // The synthetic worker pin is never dispatched or registered; in a
        // real GUI its lease must block archive until actual retirement.
        let stale_review = prepare(&state, &keys, a.id, LifecycleState::Archived);
        let review = prepare(&state, &keys, a.id, LifecycleState::Archived);
        assert_eq!(review.summary().saved_messages, 1);
        assert!(review.summary().unknown_messages >= 2);
        assert_eq!(review.summary().unknown_native_runs, 1);
        assert_eq!(review.summary().retained_schedules, 1);
        assert!(review.summary().session_credential_present);
        commit(&store, &mut state, &keys, review);
        let archived_revision = state.account_lifecycle_revision(a.id).unwrap().unwrap();
        assert!(state.is_account_archived(a.id));
        assert_eq!(preserve_only(&state), before);
        assert_eq!(state.account(a.id).unwrap(), &a);
        assert_eq!(keys.generation(a.id), generation);
        assert_eq!(keys.get(a.id).unwrap().as_str(), "synthetic-token-alpha");
        assert!(state.require_direct_owner(a.id).is_ok()); // historical only
        for purpose in [
            RouteUse::Management,
            RouteUse::Direct,
            RouteUse::Group(group),
        ] {
            assert!(state.active_account(a.id, purpose).is_err());
            assert!(WorkerRoutePin::capture(&state, &keys, a.id, purpose).is_err());
        }
        assert!(old_pin.credential(&state, &keys).is_err());
        assert!(state.account_mut(a.id).is_err());
        assert!(
            state
                .append(
                    a.id,
                    Message::new(
                        Role::Assistant,
                        "not admitted".into(),
                        None,
                        Delivery::Accepted
                    )
                    .unwrap()
                )
                .is_err()
        );
        let mid = state.messages(a.id)[1].id;
        assert!(state.transition(a.id, mid, Delivery::Accepted).is_err());
        assert!(state.resume_schedule(job, 100_000).is_err());
        assert!(state.add_owned_member(group, a.id).is_err());
        let account_arg = a.id.to_string();
        for command in [
            "send",
            "dot-workspace",
            "settings",
            "proxy",
            "dot-history",
            "dot-native-turn",
            "dots",
        ] {
            assert!(
                preflight_cli_route(&state, &[command, &account_arg]).is_err(),
                "{command}"
            );
        }
        assert!(preflight_cli_route(&state, &["dot-outbox", &account_arg]).is_ok());
        assert_eq!(preserve_only(&state), before);

        // Restart keeps the archived route disabled. Existing histories
        // and paused cadence are not reinterpreted or automatically run.
        let mut reloaded = store.load().unwrap();
        assert!(reloaded.is_account_archived(a.id));
        assert_eq!(preserve_only(&reloaded), before);
        assert!(reloaded.schedules[0].next_at_ms.is_none());
        let restore = prepare(&reloaded, &keys, a.id, LifecycleState::Active);
        commit(&store, &mut reloaded, &keys, restore);
        assert!(!reloaded.is_account_archived(a.id));
        assert!(reloaded.active_account(a.id, RouteUse::Direct).is_ok());
        assert_ne!(
            reloaded.account_lifecycle_revision(a.id).unwrap(),
            Some(archived_revision)
        );
        assert_eq!(preserve_only(&reloaded), before);
        assert!(old_pin.credential(&reloaded, &keys).is_err());
        let stale_id = stale_review.id();
        assert!(
            store
                .confirm_account_lifecycle(
                    &mut reloaded,
                    &keys,
                    stale_review,
                    stale_id,
                    &BTreeSet::new()
                )
                .is_err()
        );
        assert!(!reloaded.is_account_archived(a.id));
        assert!(reloaded.schedules[0].next_at_ms.is_none());
        assert_eq!(keys.generation(a.id), generation);
        assert_eq!(
            store
                .load()
                .unwrap()
                .account_lifecycle_revision(a.id)
                .unwrap(),
            reloaded.account_lifecycle_revision(a.id).unwrap()
        );
    }

    #[test]
    fn reviewed_commit_is_atomic_against_stale_scope_credentials_and_failed_store() {
        let (mut state, mut keys, a, b) = fixture();
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::new(tmp.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(&state).unwrap();
        let baseline = serde_json::to_vec(&state).unwrap();
        let review = prepare(&state, &keys, a.id, LifecycleState::Archived);
        assert!(
            store
                .confirm_account_lifecycle(
                    &mut state,
                    &keys,
                    review,
                    Id::new_v4(),
                    &BTreeSet::new()
                )
                .is_err()
        );
        let review = prepare(&state, &keys, a.id, LifecycleState::Archived);
        let id = review.id();
        assert!(
            store
                .confirm_account_lifecycle(&mut state, &keys, review, id, &BTreeSet::from([a.id]))
                .is_err()
        );
        let review = prepare(&state, &keys, a.id, LifecycleState::Archived);
        let id = review.id();
        keys.set(a.id, "different synthetic token".into()).unwrap();
        assert!(
            store
                .confirm_account_lifecycle(&mut state, &keys, review, id, &BTreeSet::new())
                .is_err()
        );
        let review = prepare(&state, &keys, a.id, LifecycleState::Archived);
        let id = review.id();
        let unlocked = Store::new(tmp.path().join("not-locked.json"));
        assert!(
            unlocked
                .confirm_account_lifecycle(&mut state, &keys, review, id, &BTreeSet::new())
                .is_err()
        );
        assert_eq!(serde_json::to_vec(&state).unwrap(), baseline);
        assert_eq!(
            serde_json::to_vec(&store.load().unwrap()).unwrap(),
            baseline
        );

        let review = prepare(&state, &keys, a.id, LifecycleState::Archived);
        state.account_mut(b.id).unwrap().name = "Changed while review visible".into();
        let changed = serde_json::to_vec(&state).unwrap();
        let id = review.id();
        assert!(
            store
                .confirm_account_lifecycle(&mut state, &keys, review, id, &BTreeSet::new())
                .is_err()
        );
        assert_eq!(serde_json::to_vec(&state).unwrap(), changed);
        assert_eq!(
            serde_json::to_vec(&store.load().unwrap()).unwrap(),
            baseline
        );
    }

    #[test]
    fn archived_record_rejects_future_alias_and_malformed_active_states() {
        let (mut state, _, a, b) = fixture();
        state
            .account_lifecycle
            .push(record(a.id, LifecycleState::Archived));
        state.validate().unwrap();
        for profile in [true, false] {
            let mut alias = dot("Alias");
            if profile {
                alias.remote_profile = a.remote_profile.clone();
            } else {
                alias.remote_room = a.remote_room.clone();
            }
            assert!(state.add_account(alias.clone()).is_err());
            let mut broken = state.clone();
            // A raw staged state is rejected before persistence AND an
            // active route cannot use its separate current alias.
            broken.accounts.push(alias.clone());
            assert!(broken.validate().is_err());
            assert!(
                broken
                    .active_account(alias.id, RouteUse::Management)
                    .is_err()
            );
        }
        let mut malformed = state.clone();
        malformed.rooms.push(
            crate::Room::new("malformed member", vec![a.id, b.id], RoomMode::Manual).unwrap(),
        );
        assert!(malformed.validate().is_err());
        let mut pending = state.clone();
        pending.conversations.insert(
            a.id,
            Conversation {
                account: a.id,
                messages: vec![
                    Message::new(Role::User, "pending".into(), None, Delivery::Sending).unwrap(),
                ],
            },
        );
        assert!(pending.validate().is_err());
        let mut enabled = state.clone();
        enabled
            .schedules
            .push(Schedule::new(a.clone(), "not allowed", "Future", 0, 1, Some(5)).unwrap());
        assert!(enabled.validate().is_err());
        // Store load checks invariant before any crash recovery could
        // convert Sending to Unknown and hide the malformed persisted state.
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("malformed.json");
        std::fs::write(&path, serde_json::to_vec(&pending).unwrap()).unwrap();
        let store = Store::new(path).lock().unwrap();
        assert!(store.load().is_err());
    }
}
