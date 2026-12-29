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
        || state.native_journal.active_account(id)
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
