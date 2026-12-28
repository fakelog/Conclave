//! Pure item mapping for a future long group viewport. No message content,
//! retained history, credentials, UI state, or side effects are stored here.
use crate::{Error, Id, Result, Snapshot};
use std::collections::{BTreeMap, BTreeSet};

pub const VIRTUAL_GROUP_THRESHOLD: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum GroupItemKey {
    Retained {
        member: Id,
        epoch: Id,
        joined_at_ms: u64,
    },
    Public(Id),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupItemMap {
    group: Id,
    keys: Vec<GroupItemKey>,
    positions: BTreeMap<GroupItemKey, usize>,
    public_count: usize,
}
impl GroupItemMap {
    /// `retained_members` contains only members whose current exact local
    /// retained section is nonempty. The caller uses the existing visibility
    /// calculation; never infer a retained section from a remote ID.
    pub fn capture(state: &Snapshot, group: Id, retained_members: &BTreeSet<Id>) -> Result<Self> {
        let mut rooms = state.rooms.iter().filter(|r| r.id == group);
        let room = rooms.next().ok_or(Error::NotFound)?;
        if rooms.next().is_some()
            || room.members.len() > 32
            || room.messages.len() > 10_000
            || retained_members
                .iter()
                .any(|member| !room.members.contains(member))
        {
            return Err(Error::Conflict);
        }
        let mut members = BTreeSet::new();
        let mut keys = Vec::with_capacity(retained_members.len() + room.messages.len());
        for &member in &room.members {
            if !members.insert(member) {
                return Err(Error::Conflict);
            }
            state.require_group_owner(group, member)?;
            let epoch = room.member_epoch(member)?;
            if retained_members.contains(&member) {
                keys.push(GroupItemKey::Retained {
                    member,
                    epoch: epoch.id,
                    joined_at_ms: epoch.joined_at_ms,
                });
            }
        }
        keys.extend(room.messages.iter().map(|row| GroupItemKey::Public(row.id)));
        let mut positions = BTreeMap::new();
        for (position, &key) in keys.iter().enumerate() {
            if positions.insert(key, position).is_some() {
                return Err(Error::Conflict);
            }
        }
        Ok(Self {
            group,
            keys,
            positions,
            public_count: room.messages.len(),
        })
    }
    pub fn group(&self) -> Id {
        self.group
    }
    pub fn keys(&self) -> &[GroupItemKey] {
        &self.keys
    }
    pub fn position(&self, key: GroupItemKey) -> Option<usize> {
        self.positions.get(&key).copied()
    }
    /// Find/Goal may never address a retained section or private row.
    pub fn public_position(&self, id: Id) -> Option<usize> {
        self.position(GroupItemKey::Public(id))
    }
    pub fn should_virtualize(&self) -> bool {
        self.public_count > VIRTUAL_GROUP_THRESHOLD
    }
    /// Stable reading anchor after a model change. Prefer the same typed
    /// key, then its next surviving old neighbor, then the previous one.
    /// Never carry an offset to another group's history.
    pub fn anchor_after_change(&self, previous: &Self, old_position: usize) -> Option<usize> {
        if self.group != previous.group {
            return None;
        }
        let key = *previous.keys.get(old_position)?;
        self.position(key)
            .or_else(|| {
                previous.keys[old_position + 1..]
                    .iter()
                    .find_map(|&key| self.position(key))
            })
            .or_else(|| {
                previous.keys[..old_position]
                    .iter()
                    .rev()
                    .find_map(|&key| self.position(key))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Account, Delivery, Message, Provider, Role, RoomMode};
    fn fixture(members: usize, public: usize) -> (Snapshot, Id, Vec<Id>) {
        let mut state = Snapshot::default();
        let mut ids = Vec::new();
        for i in 0..members {
            let account = Account::new(
                &format!("Synthetic member {i}"),
                Provider::Dot,
                Provider::Dot.default_url(),
                "",
            )
            .unwrap();
            ids.push(account.id);
            state.add_account(account).unwrap();
        }
        let group = state
            .create_owned_room("Synthetic group", ids.clone(), RoomMode::Manual)
            .unwrap();
        for i in 0..public {
            let row = Message::new(
                Role::User,
                format!("Public row {i}"),
                None,
                Delivery::Accepted,
            )
            .unwrap();
            state.rooms[0].messages.push(row);
        }
        (state, group, ids)
    }
    #[test]
    fn group_item_map_exact_roster_order_private_exclusion_and_threshold() {
        let (mut state, group, members) = fixture(32, 256);
        let empty = GroupItemMap::capture(&state, group, &BTreeSet::new()).unwrap();
        assert_eq!(empty.keys().len(), 256);
        assert!(!empty.should_virtualize());
        let retained: BTreeSet<_> = members.iter().copied().collect();
        let full = GroupItemMap::capture(&state, group, &retained).unwrap();
        assert_eq!(full.keys().len(), 288);
        assert!(!full.should_virtualize());
        for (i, &member) in members.iter().enumerate() {
            let epoch = state.rooms[0].member_epoch(member).unwrap();
            assert_eq!(
                full.keys()[i],
                GroupItemKey::Retained {
                    member,
                    epoch: epoch.id,
                    joined_at_ms: epoch.joined_at_ms
                }
            );
            assert_eq!(full.public_position(member), None);
        }
        for (i, row) in state.rooms[0].messages.iter().enumerate() {
            assert_eq!(full.public_position(row.id), Some(i + 32));
            assert_eq!(empty.public_position(row.id), Some(i));
        }
        state.rooms[0].messages.push(
            Message::new(Role::User, "Threshold row".into(), None, Delivery::Accepted).unwrap(),
        );
        let over = GroupItemMap::capture(&state, group, &retained).unwrap();
        assert!(over.should_virtualize());
        assert_eq!(over.keys().len(), 289);
        assert!(GroupItemMap::capture(&state, group, &BTreeSet::from([Id::new_v4()])).is_err());
    }
    #[test]
    fn group_item_map_rejects_duplicates_and_preserves_surviving_anchor() {
        let (mut state, group, members) = fixture(2, 4);
        let retained = BTreeSet::from([members[0]]);
        let before = GroupItemMap::capture(&state, group, &retained).unwrap();
        let first = state.rooms[0].messages[0].id;
        let second = state.rooms[0].messages[1].id;
        let third = state.rooms[0].messages[2].id;
        assert_eq!(before.public_position(second), Some(2));
        let old_section = before.keys()[0];
        state.rooms[0]
            .member_epochs
            .get_mut(&members[0])
            .unwrap()
            .id = Id::new_v4();
        let new_epoch = GroupItemMap::capture(&state, group, &retained).unwrap();
        assert_eq!(new_epoch.position(old_section), None);
        assert_eq!(
            new_epoch.anchor_after_change(&before, 0),
            new_epoch.public_position(first)
        );
        state.rooms[0].messages.remove(1);
        let removed = GroupItemMap::capture(&state, group, &BTreeSet::new()).unwrap();
        assert_eq!(
            removed.anchor_after_change(&before, 2),
            removed.public_position(third)
        );
        assert_eq!(
            removed.anchor_after_change(&before, 1),
            removed.public_position(first)
        );
        let duplicate = state.rooms[0].messages[0].clone();
        state.rooms[0].messages.push(duplicate);
        assert!(GroupItemMap::capture(&state, group, &retained).is_err());
        let (other, other_group, _) = fixture(1, 1);
        let other = GroupItemMap::capture(&other, other_group, &BTreeSet::new()).unwrap();
        assert_eq!(other.anchor_after_change(&before, 1), None);
    }
}
