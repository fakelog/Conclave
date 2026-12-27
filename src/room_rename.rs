//! Reviewed local room title only (BotArk RoomInspectorPanel/renameRoom).
//! Reuse the exact idle room scope: never changes ownership, epochs, history,
//! delivery, schedule, counters, mode, caps or provider state.
use crate::{Error, Id, Result, Snapshot, Store, room_caps_edit::RoomCapsScope};
use std::collections::BTreeSet;

pub fn normalize_room_name(raw: &str) -> Result<&str> {
    let name = raw.trim();
    if raw.chars().any(char::is_control) || name.is_empty() || name.len() > 100 {
        return Err(Error::Invalid(
            "group name (1–100 UTF-8 bytes, no control characters)",
        ));
    }
    Ok(name)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomRenameReview {
    scope: RoomCapsScope,
    name: String,
}
impl RoomRenameReview {
    pub fn prepare(
        state: &Snapshot,
        scope: &RoomCapsScope,
        raw_name: &str,
        busy: &BTreeSet<Id>,
    ) -> Result<Self> {
        let name = normalize_room_name(raw_name)?;
        if name == scope.name() {
            return Err(Error::Invalid("unchanged group name"));
        }
        if !scope.matches(state, busy) {
            return Err(Error::Conflict);
        }
        Ok(Self {
            scope: scope.clone(),
            name: name.to_owned(),
        })
    }
    pub fn room(&self) -> Id {
        self.scope.room()
    }
    pub fn previous_name(&self) -> &str {
        self.scope.name()
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    fn apply(&self, state: &mut Snapshot, busy: &BTreeSet<Id>) -> Result<()> {
        if Self::prepare(state, &self.scope, &self.name, busy)? != *self {
            return Err(Error::Conflict);
        }
        state
            .rooms
            .iter_mut()
            .find(|r| r.id == self.room())
            .ok_or(Error::NotFound)?
            .name = self.name.clone();
        Ok(())
    }
}
impl Store {
    pub fn save_room_rename(
        &self,
        state: &mut Snapshot,
        review: &RoomRenameReview,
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
    use crate::{
        Account, Credentials, Delivery, Message, Provider, Role, RoomMode,
        local_drafts::{DraftStore, DraftTarget, RoutePin},
        room::PauseReason,
    };
    fn fixture() -> (Snapshot, Credentials, Id, Id, Id) {
        let mut state = Snapshot::default();
        let mut credentials = Credentials::default();
        let mut ids = Vec::new();
        for name in ["one", "two"] {
            let mut account =
                Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            account.remote_profile = Some(format!("profile-{name}"));
            account.remote_room = Some(format!("room-{name}"));
            credentials
                .set(account.id, format!("synthetic-{name}"))
                .unwrap();
            ids.push(account.id);
            state.add_account(account).unwrap();
        }
        let group = state
            .create_owned_room("Before", ids.clone(), RoomMode::Manual)
            .unwrap();
        let room = &mut state.rooms[0];
        room.messages.push(
            Message::new(
                Role::Assistant,
                "preserved group contribution".into(),
                Some(ids[0]),
                Delivery::Accepted,
            )
            .unwrap(),
        );
        room.paused = Some(PauseReason::Stopped);
        room.turns = 3;
        room.visits.insert(ids[0], 2);
        room.max_depth = 2;
        (state, credentials, group, ids[0], ids[1])
    }
    #[test]
    fn local_group_rename_changes_only_title_and_quarantines_old_text_pin() {
        let (mut state, credentials, group, a, b) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        store.save(&state).unwrap();
        let old_pin = RoutePin::capture(&state, &credentials, DraftTarget::Group(group)).unwrap();
        let mut drafts = DraftStore::default();
        let draft = drafts
            .keep(old_pin.clone(), "private kept draft".into())
            .unwrap();
        let before = serde_json::to_value(&state).unwrap();
        let idle = BTreeSet::new();
        let scope = RoomCapsScope::capture(&state, group, &idle).unwrap();
        let review = RoomRenameReview::prepare(&state, &scope, "  После  ", &idle).unwrap();
        assert_eq!(review.previous_name(), "Before");
        assert_eq!(review.name(), "После");
        assert!(
            Store::new(dir.path().join("unlocked.json"))
                .save_room_rename(&mut state, &review, &idle)
                .is_err()
        );
        assert_eq!(serde_json::to_value(&state).unwrap(), before);
        store.save_room_rename(&mut state, &review, &idle).unwrap();
        let mut expected = before;
        expected["rooms"][0]["name"] = serde_json::json!("После");
        assert_eq!(serde_json::to_value(&state).unwrap(), expected);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap()).unwrap(),
            expected
        );
        for member in [a, b] {
            assert!(state.require_group_owner(group, member).is_ok());
            assert!(state.require_direct_owner(member).is_err());
        }
        drafts.reconcile(&state, &credentials);
        assert!(drafts.entries()[0].quarantined());
        assert_eq!(drafts.entries()[0].text(), "private kept draft");
        assert!(
            drafts
                .restore(draft, &old_pin, &state, &credentials)
                .is_err()
        );
        let new_scope = RoomCapsScope::capture(&state, group, &idle).unwrap();
        let return_name = RoomRenameReview::prepare(&state, &new_scope, "Before", &idle).unwrap();
        store
            .save_room_rename(&mut state, &return_name, &idle)
            .unwrap();
        assert!(old_pin.matches(&state, &credentials));
        assert!(
            drafts
                .restore(draft, &old_pin, &state, &credentials)
                .is_err(),
            "no silent reattachment"
        );
    }
    #[test]
    fn stale_rename_review_rejects_invalid_label_worker_epoch_and_prior_title() {
        let (state, _, group, a, b) = fixture();
        let idle = BTreeSet::new();
        let scope = RoomCapsScope::capture(&state, group, &idle).unwrap();
        let review = RoomRenameReview::prepare(&state, &scope, "New", &idle).unwrap();
        for raw in [
            "",
            " \t ",
            "Before",
            "line\nbreak",
            "embedded\0null",
            &"é".repeat(51),
        ] {
            assert!(RoomRenameReview::prepare(&state, &scope, raw, &idle).is_err());
        }
        for id in [group, a, b] {
            let mut changed = state.clone();
            assert!(review.apply(&mut changed, &BTreeSet::from([id])).is_err());
            assert_eq!(
                serde_json::to_value(&changed).unwrap(),
                serde_json::to_value(&state).unwrap()
            );
        }
        let mut changed = state.clone();
        changed.remove_owned_member(group, b).unwrap();
        changed.add_owned_member(group, b).unwrap();
        assert!(review.apply(&mut changed, &idle).is_err());
        let mut changed = state.clone();
        changed.rooms[0].name = "Different".into();
        assert!(review.apply(&mut changed, &idle).is_err());
    }
}
