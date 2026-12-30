//! Explicit local account label changes. No remote rename or route repinning.
use crate::room_ownership::RoomOwner;
use crate::{Account, Delivery, Error, Id, Result, Snapshot, Store};
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountRenameReview {
    account: Account,
    lifecycle_revision: Option<Id>,
    owner: RoomOwner,
    members: Vec<(Id, String)>,
    label: String,
    paused: Vec<Id>,
    quarantined_queue: Vec<Id>,
}

fn require_idle(state: &Snapshot, id: Id, busy: &BTreeSet<Id>) -> Result<()> {
    if busy.contains(&id)
        || crate::room_dispatch_fence::active_wire_claim(state, id)
        || state
            .messages(id)
            .iter()
            .any(|m| matches!(m.delivery, Delivery::Pending | Delivery::Sending))
        || state
            .saved_sessions
            .values()
            .filter(|c| c.account == id)
            .any(|c| {
                c.messages
                    .iter()
                    .any(|m| matches!(m.delivery, Delivery::Pending | Delivery::Sending))
            })
        || state
            .schedules
            .iter()
            .any(|s| s.target.id == id && s.pending())
    {
        Err(Error::Conflict)
    } else {
        Ok(())
    }
}

impl AccountRenameReview {
    pub fn prepare(state: &Snapshot, id: Id, raw_label: &str, busy: &BTreeSet<Id>) -> Result<Self> {
        let active = state.active_account(id, crate::active_route::RouteUse::Management)?;
        let account = active.account().clone();
        let owner = active.owner();
        if raw_label.chars().any(char::is_control) {
            return Err(Error::Invalid("account name"));
        }
        let mut candidate = account.clone();
        candidate.name = raw_label.trim().into();
        candidate.validate()?;
        if candidate.name == account.name {
            return Err(Error::Invalid("unchanged account label"));
        }
        require_idle(state, id, busy)?;
        let members = match owner {
            RoomOwner::Direct => vec![],
            RoomOwner::Group(room) => {
                // All member, room and pending dispatch leases must be idle.
                crate::room_dispatch_fence::require_release(state, room, &[id], busy)?;
                let group = state
                    .rooms
                    .iter()
                    .find(|r| r.id == room)
                    .ok_or(Error::NotFound)?;
                let alias = crate::group_address::group_alias(&candidate.name);
                if alias.is_empty() || alias.starts_with('@') {
                    return Err(Error::Invalid("group mention label"));
                }
                let mut members = vec![];
                for &member in &group.members {
                    state.require_group_owner(room, member)?;
                    let other = state.account(member)?;
                    if member != id && {
                        let other_alias = crate::group_address::group_alias(&other.name);
                        other_alias == alias
                            || other_alias == crate::group_address::group_alias(&account.name)
                    } {
                        return Err(Error::Invalid("duplicate group mention label"));
                    }
                    members.push((member, other.name.clone()));
                }
                members
            }
        };
        // Schedule target comparison includes the historic local name. Do not
        // alter this stored pin or its history. Explicitly pause every enabled
        // schedule for this account, including already mismatched legacy pins.
        let mut paused: Vec<_> = state
            .schedules
            .iter()
            .filter(|s| s.target.id == id && s.next_at_ms.is_some())
            .map(|s| s.id)
            .collect();
        paused.sort_unstable();
        let mut quarantined_queue: Vec<_> = state
            .dot_unsent
            .items()
            .iter()
            .filter(|item| item.target().id == id && !item.route_invalidated())
            .map(|item| item.id())
            .collect();
        quarantined_queue.sort_unstable();
        Ok(Self {
            account,
            lifecycle_revision: state.account_lifecycle_revision(id)?,
            owner,
            members,
            label: candidate.name,
            paused,
            quarantined_queue,
        })
    }
    pub fn account(&self) -> &Account {
        &self.account
    }
    pub fn label(&self) -> &str {
        &self.label
    }
    pub fn owner(&self) -> RoomOwner {
        self.owner
    }
    pub fn paused_schedules(&self) -> &[Id] {
        &self.paused
    }
    pub fn quarantined_queue(&self) -> &[Id] {
        &self.quarantined_queue
    }
    pub fn apply(&self, state: &mut Snapshot, busy: &BTreeSet<Id>) -> Result<()> {
        if Self::prepare(state, self.account.id, &self.label, busy)? != *self {
            return Err(Error::Conflict);
        }
        let mut next = state.clone();
        next.account_mut(self.account.id)?.name = self.label.clone();
        for id in &self.paused {
            next.pause_schedule(*id)?;
        }
        next.reconcile_unsent_routes();
        next.validate()?;
        *state = next;
        Ok(())
    }
}

impl Store {
    /// Commit only the reviewed label and explicit schedule pauses, atomically.
    pub fn save_account_rename(
        &self,
        state: &mut Snapshot,
        review: &AccountRenameReview,
        busy: &BTreeSet<Id>,
    ) -> Result<()> {
        let mut next = state.clone();
        review.apply(&mut next, busy)?;
        self.save(&next)?;
        *state = next;
        Ok(())
    }
}

/// The stricter Sidebar operation. Unlike Settings rename, it can never
/// pause schedules, quarantine sends or otherwise mutate another record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectTitleReview {
    rename: AccountRenameReview,
}
impl DirectTitleReview {
    /// Title-only eligibility without an invented proposed name. Runtime
    /// draft/worker and dialog scope fences remain the UI caller's duty.
    pub fn eligible(state: &Snapshot, id: Id, busy: &BTreeSet<Id>) -> Result<()> {
        use crate::active_route::RouteUse;
        use crate::room_dispatch_fence::{dot_alias, require_direct_write_idle};
        let account = state.active_account(id, RouteUse::Direct)?.account();
        if account.provider != crate::Provider::Dot {
            return Err(Error::Unsupported);
        }
        require_idle(state, id, busy)?;
        require_direct_write_idle(state, id)?;
        let same = |other: &Account| other.id == id || dot_alias(account, other);
        // Refuse existing and historical aliases, even paused schedules and
        // invalidated unsent items. Those require the ordinary Settings review.
        if state.accounts.iter().any(|other| dot_alias(account, other))
            || state
                .schedules
                .iter()
                .any(|schedule| same(&schedule.target))
            || state
                .dot_unsent
                .items()
                .iter()
                .any(|item| same(item.target()))
            || state.rooms.iter().any(|room| {
                room.queue
                    .iter()
                    .chain(room.active.iter())
                    .any(|turn| turn.member == id)
            })
        {
            return Err(Error::Conflict);
        }
        Ok(())
    }
    pub fn prepare(state: &Snapshot, id: Id, label: &str, busy: &BTreeSet<Id>) -> Result<Self> {
        Self::eligible(state, id, busy)?;
        let rename = AccountRenameReview::prepare(state, id, label, busy)?;
        if rename.owner() != RoomOwner::Direct
            || !rename.paused_schedules().is_empty()
            || !rename.quarantined_queue().is_empty()
        {
            return Err(Error::Conflict);
        }
        Ok(Self { rename })
    }
    pub fn account(&self) -> &Account {
        self.rename.account()
    }
    pub fn label(&self) -> &str {
        self.rename.label()
    }
}
impl Store {
    /// Only the exact reviewed title is assigned to a fresh staged snapshot.
    /// Do not use AccountRenameReview::apply here: its reconciliation scans
    /// the whole durable unsent ledger and explicitly pauses schedules.
    pub fn save_direct_title(
        &self,
        state: &mut Snapshot,
        review: &DirectTitleReview,
        busy: &BTreeSet<Id>,
    ) -> Result<()> {
        if DirectTitleReview::prepare(state, review.account().id, review.label(), busy)? != *review
        {
            return Err(Error::Conflict);
        }
        let mut next = state.clone();
        next.account_mut(review.account().id)?.name = review.label().to_owned();
        self.save(&next)?;
        *state = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Message, Provider, Role, RoomMode, schedule::Schedule};
    fn add(s: &mut Snapshot, name: &str) -> Id {
        let a = Account::new(
            name,
            Provider::OpenAiCompatible,
            "http://127.0.0.1:1/v1",
            "fixture",
        )
        .unwrap();
        let id = a.id;
        s.add_account(a).unwrap();
        id
    }

    fn title_dot(state: &mut Snapshot, label: &str, suffix: &str) -> Id {
        let mut account =
            Account::new(label, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        account.remote_profile = Some(format!("fixture-profile-{suffix}"));
        account.remote_room = Some(format!("fixture-room-{suffix}"));
        let id = account.id;
        state.add_account(account).unwrap();
        id
    }
    #[test]
    fn direct_title_store_changes_only_the_exact_name() {
        use crate::local_sections::{SectionChangeReview, SectionChangeSummary};
        let mut state = Snapshot::default();
        let a = title_dot(&mut state, "Same", "a");
        let b = title_dot(&mut state, "Same", "b");
        let mut keys = crate::Credentials::default();
        keys.set(b, "synthetic-local".into()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        state.set_account_pinned(a, true).unwrap();
        state
            .append(
                a,
                Message::new(
                    Role::Assistant,
                    "history remains".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        state
            .append(
                b,
                Message::new(Role::User, "other history".into(), None, Delivery::Unknown).unwrap(),
            )
            .unwrap();
        state
            .add_schedule(
                Schedule::new(
                    state.account(b).unwrap().clone(),
                    "unrelated",
                    "draft",
                    1000,
                    10,
                    None,
                )
                .unwrap(),
            )
            .unwrap();
        store.save(&state).unwrap();
        store
            .enqueue_dot_unsent(&mut state, b, &keys, "other unsent".into())
            .unwrap();
        let section = SectionChangeReview::create(&state, "Local").unwrap();
        let SectionChangeSummary::Create { section: record } = section.summary() else {
            unreachable!()
        };
        let section_id = record.id();
        store
            .confirm_section_change(&mut state, section, true)
            .unwrap();
        let assign = SectionChangeReview::assign(&state, a, Some(section_id)).unwrap();
        store
            .confirm_section_change(&mut state, assign, true)
            .unwrap();
        let mut expected = state.clone();
        expected.account_mut(a).unwrap().name = "Renamed локально".into();
        let review =
            DirectTitleReview::prepare(&state, a, "  Renamed локально  ", &BTreeSet::from([b]))
                .unwrap();
        let before = serde_json::to_vec(&state).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let unlocked = Store::new(path.clone());
        assert!(
            unlocked
                .save_direct_title(&mut state, &review, &BTreeSet::new())
                .is_err()
        );
        assert_eq!(serde_json::to_vec(&state).unwrap(), before);
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        store
            .save_direct_title(&mut state, &review, &BTreeSet::from([b]))
            .unwrap();
        assert_eq!(
            serde_json::to_vec(&state).unwrap(),
            serde_json::to_vec(&expected).unwrap()
        );
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap()).unwrap(),
            serde_json::to_value(&expected).unwrap()
        );
        assert!(
            store
                .save_direct_title(&mut state, &review, &BTreeSet::new())
                .is_err()
        );
    }
    #[test]
    fn direct_title_rejects_target_and_historical_work_and_stale_routes() {
        let mut state = Snapshot::default();
        let a = title_dot(&mut state, "Old", "a");
        let b = title_dot(&mut state, "Other", "b");
        let mut keys = crate::Credentials::default();
        keys.set(a, "synthetic-local".into()).unwrap();
        keys.set(b, "synthetic-local-other".into()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        store.save(&state).unwrap();
        let idle = BTreeSet::new();
        let review = DirectTitleReview::prepare(&state, a, "New", &idle).unwrap();
        assert!(
            DirectTitleReview::prepare(
                &state,
                a,
                "bad
label",
                &idle
            )
            .is_err()
        );
        assert!(DirectTitleReview::prepare(&state, a, "Old", &idle).is_err());
        assert!(DirectTitleReview::eligible(&state, a, &BTreeSet::from([a])).is_err());
        let mut pending = state.clone();
        pending
            .append(
                a,
                Message::new(Role::User, "pending".into(), None, Delivery::Pending).unwrap(),
            )
            .unwrap();
        assert!(DirectTitleReview::eligible(&pending, a, &idle).is_err());
        let mut alias = state.clone();
        let profile = alias.account(a).unwrap().remote_profile.clone();
        alias.account_mut(b).unwrap().remote_profile = profile;
        assert!(DirectTitleReview::eligible(&alias, a, &idle).is_err());
        let mut grouped = state.clone();
        grouped
            .create_owned_room("group", vec![a], RoomMode::Manual)
            .unwrap();
        assert!(
            store
                .save_direct_title(&mut grouped, &review, &idle)
                .is_err()
        );
        let job = state
            .add_schedule(
                Schedule::new(
                    state.account(a).unwrap().clone(),
                    "job",
                    "prompt",
                    1000,
                    10,
                    None,
                )
                .unwrap(),
            )
            .unwrap();
        state.pause_schedule(job).unwrap();
        assert!(DirectTitleReview::eligible(&state, a, &idle).is_err());
        assert!(store.save_direct_title(&mut state, &review, &idle).is_err());
        let mut historical = state.clone();
        // A different local UUID once named the exact remote profile; its
        // paused snapshot still reserves that route for this narrow review.
        historical.account_mut(a).unwrap().remote_profile = Some("fixture-profile-changed".into());
        historical.account_mut(b).unwrap().remote_profile = Some("fixture-profile-a".into());
        assert!(DirectTitleReview::eligible(&historical, b, &idle).is_err());
        let mut queue_only = Snapshot::default();
        let q = title_dot(&mut queue_only, "Queued", "q");
        let other = title_dot(&mut queue_only, "Other", "other");
        keys.set(q, "synthetic-queue".into()).unwrap();
        let queue_dir = tempfile::tempdir().unwrap();
        let store = Store::new(queue_dir.path().join("queue.json"))
            .lock()
            .unwrap();
        store.save(&queue_only).unwrap();
        store
            .enqueue_dot_unsent(&mut queue_only, q, &keys, "parked".into())
            .unwrap();
        assert!(DirectTitleReview::eligible(&queue_only, q, &idle).is_err());
        queue_only.account_mut(q).unwrap().remote_profile =
            Some("fixture-profile-q-changed".into());
        queue_only.account_mut(q).unwrap().remote_room = Some("fixture-room-q-changed".into());
        queue_only.reconcile_unsent_routes();
        assert!(queue_only.dot_unsent.items()[0].route_invalidated());
        assert!(DirectTitleReview::eligible(&queue_only, q, &idle).is_err());
        queue_only.account_mut(other).unwrap().remote_room = Some("fixture-room-q".into());
        assert!(DirectTitleReview::eligible(&queue_only, other, &idle).is_err());
    }
    #[test]
    fn queue_change_invalidates_rename_review_and_commit_quarantines_exact_items() {
        let mut s = Snapshot::default();
        let mut a = Account::new(
            "old local name",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        a.remote_profile = Some("synthetic-profile".into());
        a.remote_room = Some("synthetic-room".into());
        let id = a.id;
        s.add_account(a).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("state.json")).lock().unwrap();
        let mut keys = crate::Credentials::default();
        keys.set(id, "SYNTHETIC_LOCAL_ONLY".into()).unwrap();
        store.save(&s).unwrap();
        let first = store
            .enqueue_dot_unsent(&mut s, id, &keys, "first local draft".into())
            .unwrap();
        let review =
            AccountRenameReview::prepare(&s, id, "new local name", &BTreeSet::new()).unwrap();
        assert_eq!(review.quarantined_queue(), &[first]);
        let second = store
            .enqueue_dot_unsent(&mut s, id, &keys, "second local draft".into())
            .unwrap();
        assert!(
            store
                .save_account_rename(&mut s, &review, &BTreeSet::new())
                .is_err()
        );
        let review =
            AccountRenameReview::prepare(&s, id, "new local name", &BTreeSet::new()).unwrap();
        assert_eq!(
            review
                .quarantined_queue()
                .iter()
                .copied()
                .collect::<BTreeSet<_>>(),
            BTreeSet::from([first, second])
        );
        store
            .save_account_rename(&mut s, &review, &BTreeSet::new())
            .unwrap();
        assert_eq!(s.account(id).unwrap().name, "new local name");
        assert_eq!(s.dot_unsent.items().len(), 2);
        assert!(
            s.dot_unsent
                .items()
                .iter()
                .all(|item| item.route_invalidated())
        );
        assert!(s.messages(id).is_empty());
    }
    #[test]
    fn exact_commit_only_name_and_reviewed_pauses() {
        let mut s = Snapshot::default();
        let a = add(&mut s, "Alpha");
        let b = add(&mut s, "Beta");
        s.set_account_pinned(a, true).unwrap();
        s.append(
            a,
            Message::new(
                Role::Assistant,
                "private".into(),
                Some(a),
                Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
        let pin = s.account(a).unwrap().clone();
        let job = s
            .add_schedule(Schedule::new(pin.clone(), "job", "later", 1000, 10, Some(10)).unwrap())
            .unwrap();
        let other = s
            .add_schedule(
                Schedule::new(
                    s.account(b).unwrap().clone(),
                    "other",
                    "later",
                    1000,
                    10,
                    None,
                )
                .unwrap(),
            )
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("state.json")).lock().unwrap();
        store.save(&s).unwrap();
        let review =
            AccountRenameReview::prepare(&s, a, "  New Alpha  ", &BTreeSet::new()).unwrap();
        assert_eq!(review.paused_schedules(), &[job]);
        let mut expected = s.clone();
        expected.account_mut(a).unwrap().name = "New Alpha".into();
        expected.pause_schedule(job).unwrap();
        store
            .save_account_rename(&mut s, &review, &BTreeSet::new())
            .unwrap();
        assert_eq!(
            serde_json::to_vec(&s).unwrap(),
            serde_json::to_vec(&expected).unwrap()
        );
        assert_eq!(
            serde_json::to_vec(&store.load().unwrap()).unwrap(),
            serde_json::to_vec(&expected).unwrap()
        );
        assert!(s.is_account_pinned(a));
        assert_eq!(
            s.schedules.iter().find(|j| j.id == job).unwrap().target,
            pin
        );
        assert!(
            s.schedules
                .iter()
                .find(|j| j.id == other)
                .unwrap()
                .next_at_ms
                .is_some()
        );
        assert!(s.resume_schedule(job, 2000).is_err());
    }
    #[test]
    fn group_collision_and_stale_members_fail_without_mutation() {
        let mut s = Snapshot::default();
        let a = add(&mut s, "Alpha");
        let b = add(&mut s, "Beta Bot");
        let group = s
            .create_owned_room("group", vec![a, b], RoomMode::Manual)
            .unwrap();
        for name in ["Beta_Bot!", "  ", "...", "@alias", "A\nB"] {
            assert!(
                AccountRenameReview::prepare(&s, a, name, &BTreeSet::new()).is_err(),
                "{name:?}"
            );
        }
        let review = AccountRenameReview::prepare(&s, a, "New Alpha", &BTreeSet::new()).unwrap();
        assert_eq!(review.owner(), RoomOwner::Group(group));
        let before = serde_json::to_vec(&s).unwrap();
        assert!(review.apply(&mut s, &BTreeSet::from([b])).is_err());
        assert_eq!(serde_json::to_vec(&s).unwrap(), before);
        s.account_mut(b).unwrap().name = "Different".into();
        assert!(review.apply(&mut s, &BTreeSet::new()).is_err());
        s.account_mut(b).unwrap().name = "Beta Bot".into();
        review.apply(&mut s, &BTreeSet::new()).unwrap();
        assert_eq!(
            crate::group_address::group_user_targets(&s, group, "@New_Alpha").unwrap(),
            vec![a]
        );
        assert!(crate::group_address::group_user_targets(&s, group, "@Alpha").is_err());
        assert_eq!(s.rooms[0].members, vec![a, b]);
        // A legacy ambiguous alias cannot be changed into a different
        // actionable recipient simply by renaming one participant.
        s.account_mut(b).unwrap().name = "New_Alpha".into();
        assert!(AccountRenameReview::prepare(&s, a, "Unambiguous", &BTreeSet::new()).is_err());
        assert!(crate::group_address::group_user_targets(&s, group, "@New_Alpha").is_err());
    }
    #[test]
    fn stale_account_or_enabled_schedule_or_unsaved_write_fails_closed() {
        let mut s = Snapshot::default();
        let a = add(&mut s, "Alpha");
        let review = AccountRenameReview::prepare(&s, a, "New", &BTreeSet::new()).unwrap();
        let before = serde_json::to_vec(&s).unwrap();
        assert!(review.apply(&mut s, &BTreeSet::from([a])).is_err());
        let dir = tempfile::tempdir().unwrap();
        assert!(
            Store::new(dir.path().join("state.json"))
                .save_account_rename(&mut s, &review, &BTreeSet::new())
                .is_err()
        );
        assert_eq!(serde_json::to_vec(&s).unwrap(), before);
        s.account_mut(a).unwrap().model = "changed".into();
        assert!(review.apply(&mut s, &BTreeSet::new()).is_err());
        s.account_mut(a).unwrap().model = "fixture".into();
        let job = s
            .add_schedule(
                Schedule::new(
                    s.account(a).unwrap().clone(),
                    "job",
                    "later",
                    1000,
                    10,
                    Some(10),
                )
                .unwrap(),
            )
            .unwrap();
        assert!(review.apply(&mut s, &BTreeSet::new()).is_err());
        let fresh = AccountRenameReview::prepare(&s, a, "New", &BTreeSet::new()).unwrap();
        s.claim_schedule(job, 601000, false, true).unwrap().unwrap();
        assert!(fresh.apply(&mut s, &BTreeSet::new()).is_err());
    }
}
