//! Durable display-only group pin, independent from account pin and ownership.
use crate::{Id, Result, Snapshot, Store};

impl Store {
    /// Atomically apply the exact painted group pin value; no provider,
    /// credential, membership, history or queue mutation is performed.
    pub fn save_room_pin(
        &self,
        state: &mut Snapshot,
        id: Id,
        expected: bool,
        desired: bool,
    ) -> Result<()> {
        let mut next = state.clone();
        next.set_room_pinned(id, expected, desired)?;
        self.save(&next)?;
        *state = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Account, Delivery, Message, Provider, Role, RoomMode};
    use serde_json::json;
    fn add(state: &mut Snapshot, name: &str) -> Id {
        let account = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        let id = account.id;
        state.add_account(account).unwrap();
        id
    }
    #[test]
    fn legacy_default_exact_same_name_and_stale_values() {
        let mut state = Snapshot::default();
        let a = add(&mut state, "A");
        let b = add(&mut state, "B");
        let first = state
            .create_owned_room("Same name", vec![a], RoomMode::Manual)
            .unwrap();
        let second = state
            .create_owned_room("Same name", vec![b], RoomMode::Manual)
            .unwrap();
        let legacy = serde_json::to_value(&state).unwrap();
        assert!(legacy.get("pinned_rooms").is_none());
        let mut restored: Snapshot = serde_json::from_value(legacy.clone()).unwrap();
        assert!(!restored.is_room_pinned(first));
        assert!(!restored.is_room_pinned(second));
        restored.set_room_pinned(first, false, true).unwrap();
        assert!(restored.is_room_pinned(first));
        assert!(!restored.is_room_pinned(second));
        assert!(restored.set_room_pinned(first, false, true).is_err());
        assert!(restored.set_room_pinned(Id::new_v4(), false, true).is_err());
        assert!(restored.set_room_pinned(Id::nil(), false, true).is_err());
        let mut after = serde_json::to_value(&restored).unwrap();
        assert_eq!(
            after.as_object_mut().unwrap().remove("pinned_rooms"),
            Some(json!([first]))
        );
        assert_eq!(after, legacy);
        let mut duplicate = restored.clone();
        duplicate.rooms.push(duplicate.rooms[0].clone());
        assert!(!duplicate.is_room_pinned(first));
        assert!(duplicate.set_room_pinned(first, true, false).is_err());
        restored.set_room_pinned(first, true, false).unwrap();
        assert!(!restored.is_room_pinned(first));
        assert_eq!(serde_json::to_value(&restored).unwrap(), legacy);
    }

    #[test]
    fn membership_and_archived_group_pins_independent_of_direct_pin() {
        let mut state = Snapshot::default();
        let a = add(&mut state, "Pinned direct");
        state.set_account_pinned(a, true).unwrap();
        state
            .append(
                a,
                Message::new(
                    Role::Assistant,
                    "Retained private fixture".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        let group = state
            .create_owned_room("Owning group", vec![a], RoomMode::Manual)
            .unwrap();
        assert!(!state.is_account_pinned(a));
        assert!(!state.is_room_pinned(group));
        state.set_room_pinned(group, false, true).unwrap();
        assert!(!state.is_account_pinned(a));
        assert!(state.is_room_pinned(group));
        let reopened: Snapshot =
            serde_json::from_value(serde_json::to_value(&state).unwrap()).unwrap();
        assert!(reopened.is_room_pinned(group));
        let mut state = reopened;
        state.remove_owned_member(group, a).unwrap();
        assert!(state.rooms[0].members.is_empty());
        assert!(state.is_account_pinned(a));
        assert!(state.is_room_pinned(group));
        state.add_owned_member(group, a).unwrap();
        assert!(!state.is_account_pinned(a));
        assert!(state.is_room_pinned(group));
        assert_eq!(state.messages(a)[0].text, "Retained private fixture");
        assert!(state.rooms[0].messages.is_empty());
        state.validate().unwrap();
    }

    #[test]
    fn invalid_pins_rejected_and_atomic_store_expected_value() {
        let mut state = Snapshot::default();
        let a = add(&mut state, "A");
        let group = state
            .create_owned_room("Group", vec![a], RoomMode::Manual)
            .unwrap();
        let base = serde_json::to_value(&state).unwrap();
        for invalid in [
            json!([group, group]),
            json!([Id::nil()]),
            json!([Id::new_v4()]),
            json!(vec![group; 513]),
        ] {
            let mut value = base.clone();
            value["pinned_rooms"] = invalid;
            let bad: Snapshot = serde_json::from_value(value).unwrap();
            assert!(bad.validate().is_err());
        }
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(&state).unwrap();
        let before = std::fs::read(store.path()).unwrap();
        let unlocked = Store::new(store.path().to_owned());
        assert!(
            unlocked
                .save_room_pin(&mut state, group, false, true)
                .is_err()
        );
        assert_eq!(std::fs::read(store.path()).unwrap(), before);
        assert!(!state.is_room_pinned(group));
        store.save_room_pin(&mut state, group, false, true).unwrap();
        assert!(store.load().unwrap().is_room_pinned(group));
        let bytes = std::fs::read(store.path()).unwrap();
        assert!(
            store
                .save_room_pin(&mut state, group, false, false)
                .is_err()
        );
        assert_eq!(std::fs::read(store.path()).unwrap(), bytes);
        assert!(state.is_room_pinned(group));
        store.save_room_pin(&mut state, group, true, false).unwrap();
        assert!(!store.load().unwrap().is_room_pinned(group));
    }
}
