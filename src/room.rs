//! Bounded relay state, adapted from BotArk's roomRelayCaps.ts (MIT).
use crate::{Delivery, Error, Id, Message, Result, Role, model::validate_messages};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoomMode {
    Manual,
    Autonomous,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelayCaps {
    pub max_hops: u8,
    pub max_revisits: u8,
    pub allow_return: bool,
    pub max_turns: u16,
}
impl Default for RelayCaps {
    fn default() -> Self {
        Self {
            max_hops: 6,
            max_revisits: 3,
            allow_return: true,
            max_turns: 12,
        }
    }
}
impl RelayCaps {
    pub fn validate(&self) -> Result<()> {
        if !(1..=15).contains(&self.max_hops)
            || !(1..=10).contains(&self.max_revisits)
            || !(1..=100).contains(&self.max_turns)
        {
            Err(Error::Invalid("relay limits"))
        } else {
            Ok(())
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PauseReason {
    Stopped,
    TurnLimit,
    HopLimit,
    RevisitLimit,
    RelayReturn,
    DeliveryUnknown,
    ProviderError,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoomTurn {
    pub id: Id,
    pub member: Id,
    pub prompt: String,
    pub depth: u8,
    pub invoked_by: Option<Id>,
}
/// Durable identity of one continuous membership. A later rejoin gets
/// a new identity even when it happens in the same millisecond.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemberEpoch {
    pub id: Id,
    pub joined_at_ms: u64,
}
/// Last validated user delivery for one exact membership, not an assistant reply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemberDelivery {
    pub epoch: Id,
    pub turn: Id,
    pub remote_id: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Room {
    pub id: Id,
    pub name: String,
    pub members: Vec<Id>,
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        deserialize_with = "crate::model::deserialize_unique_map"
    )]
    pub member_epochs: BTreeMap<Id, MemberEpoch>,
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        deserialize_with = "crate::model::deserialize_unique_map"
    )]
    pub member_deliveries: BTreeMap<Id, MemberDelivery>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forward_provenance: Vec<crate::room_forward::ForwardProvenance>,
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        deserialize_with = "crate::model::deserialize_unique_map"
    )]
    pub projection_provenance: BTreeMap<Id, crate::room_projected_provenance::ProjectionProvenance>,
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        deserialize_with = "crate::model::deserialize_unique_map"
    )]
    pub(crate) reference_presentations:
        BTreeMap<Id, crate::group_text_reference::ReferencePresentation>,
    pub mode: RoomMode,
    pub caps: RelayCaps,
    pub messages: Vec<Message>,
    pub queue: VecDeque<RoomTurn>,
    pub active: Option<RoomTurn>,
    pub turns: u16,
    #[serde(deserialize_with = "crate::model::deserialize_unique_map")]
    pub visits: BTreeMap<Id, u8>,
    pub max_depth: u8,
    pub paused: Option<PauseReason>,
}
impl Room {
    pub fn new(name: &str, members: Vec<Id>, mode: RoomMode) -> Result<Self> {
        let ids = members.iter().copied().collect::<BTreeSet<_>>();
        if members.is_empty() {
            return Err(Error::Invalid("room members"));
        }
        let mut r = Self {
            id: Uuid::new_v4(),
            name: name.trim().into(),
            members,
            member_epochs: BTreeMap::new(),
            member_deliveries: BTreeMap::new(),
            forward_provenance: Vec::new(),
            projection_provenance: BTreeMap::new(),
            reference_presentations: BTreeMap::new(),
            mode,
            caps: RelayCaps::default(),
            messages: vec![],
            queue: VecDeque::new(),
            active: None,
            turns: 0,
            visits: BTreeMap::new(),
            max_depth: 0,
            paused: None,
        };
        r.reconcile_member_epochs(crate::now_ms());
        r.validate(&ids)?;
        Ok(r)
    }
    /// Legacy snapshots have no epochs. Initialize only present members,
    /// using the current observation boundary rather than invented join times.
    /// Never promote archived or removed memberships.
    pub fn reconcile_member_epochs(&mut self, now: u64) {
        self.member_epochs.retain(|id, _| self.members.contains(id));
        self.member_deliveries.retain(|id, delivery| {
            self.member_epochs
                .get(id)
                .is_some_and(|epoch| epoch.id == delivery.epoch)
        });
        for id in &self.members {
            self.member_epochs
                .entry(*id)
                .or_insert_with(|| MemberEpoch {
                    id: Uuid::new_v4(),
                    joined_at_ms: now.max(1),
                });
        }
    }
    pub fn member_epoch(&self, member: Id) -> Result<MemberEpoch> {
        self.member_epochs
            .get(&member)
            .copied()
            .filter(|_| self.members.contains(&member))
            .ok_or(Error::Conflict)
    }
    pub fn validate(&self, known: &BTreeSet<Id>) -> Result<()> {
        self.caps.validate()?;
        let members = self.members.iter().copied().collect::<BTreeSet<_>>();
        if self.name.is_empty()
            || self.name.len() > 100
            || (self.members.is_empty()
                && (self.active.is_some() || !self.queue.is_empty() || !self.visits.is_empty()))
            || self.member_deliveries.iter().any(|(id, d)| {
                self.member_epochs
                    .get(id)
                    .is_none_or(|epoch| epoch.id != d.epoch)
                    || d.turn.is_nil()
                    || !crate::dot::valid_id(&d.remote_id)
            })
            || self.member_epochs.iter().any(|(id, epoch)| {
                !members.contains(id) || epoch.id.is_nil() || epoch.joined_at_ms == 0
            })
            || self
                .member_epochs
                .values()
                .map(|epoch| epoch.id)
                .collect::<BTreeSet<_>>()
                .len()
                != self.member_epochs.len()
            || self.members.len() > 32
            || members.len() != self.members.len()
            || !members.is_subset(known)
            || self.messages.len() > 10000
            || self.queue.len() > 100
            || self.turns > 100
            || self.max_depth > 15
            || self
                .visits
                .iter()
                .any(|(id, n)| !members.contains(id) || *n > 100)
        {
            return Err(Error::Conflict);
        }
        for t in self.queue.iter().chain(self.active.iter()) {
            if !members.contains(&t.member)
                || t.depth > 15
                || t.prompt.len() > crate::MAX_TEXT
                || t.prompt.trim().is_empty()
            {
                return Err(Error::Conflict);
            }
        }
        validate_messages(&self.messages, known)?;
        crate::room_forward::validate_room(self, known)?;
        crate::room_projected_provenance::validate_room(self, known)?;
        crate::group_text_reference::validate_room_presentations(self)
    }
    pub fn submit(&mut self, prompt: String, targets: &[Id]) -> Result<()> {
        if self.active.is_some() || !self.queue.is_empty() {
            return Err(Error::Conflict);
        }
        if targets.is_empty() || targets.iter().any(|t| !self.members.contains(t)) {
            return Err(Error::Invalid("room targets"));
        }
        if prompt.trim().is_empty() || prompt.len() > crate::MAX_TEXT {
            return Err(Error::Invalid("room prompt"));
        }
        // BotArk queues targets in first mention occurrence. IDs are only
        // for deduplication; their random order must not reorder execution.
        let mut seen = BTreeSet::new();
        let unique = targets
            .iter()
            .copied()
            .filter(|id| seen.insert(*id))
            .collect::<Vec<_>>();
        if unique.len() > usize::from(self.caps.max_turns) {
            return Err(Error::Limit);
        }
        self.paused = None;
        self.turns = 0;
        self.visits.clear();
        self.max_depth = 0;
        self.messages.push(Message::new(
            Role::User,
            prompt.clone(),
            None,
            Delivery::Accepted,
        )?);
        for t in unique {
            self.queue.push_back(RoomTurn {
                id: Uuid::new_v4(),
                member: t,
                prompt: prompt.clone(),
                depth: 0,
                invoked_by: None,
            });
        }
        Ok(())
    }
    pub fn next_turn(&mut self) -> Result<Option<RoomTurn>> {
        if self.paused.is_some() || self.active.is_some() {
            return Ok(None);
        }
        if self.turns >= self.caps.max_turns {
            self.paused = Some(PauseReason::TurnLimit);
            return Ok(None);
        }
        let Some(t) = self.queue.pop_front() else {
            return Ok(None);
        };
        self.active = Some(t.clone());
        Ok(Some(t))
    }
    pub fn finish(&mut self, id: Id, reply: String, targets: &[Id]) -> Result<()> {
        let t = self
            .active
            .as_ref()
            .filter(|t| t.id == id)
            .ok_or(Error::Conflict)?
            .clone();
        let message = Message::new(
            Role::Assistant,
            reply.clone(),
            Some(t.member),
            Delivery::Accepted,
        )?;
        let is_final = message.final_deliverable;
        self.messages.push(message);
        self.active = None;
        self.turns += 1;
        *self.visits.entry(t.member).or_default() += 1;
        self.max_depth = self.max_depth.max(t.depth);
        if is_final {
            self.queue.clear();
            return Ok(());
        }
        // A manually reviewed forward is one selected user action even
        // when the room otherwise allows autonomous relay.
        if self.forward_provenance.iter().any(|p| p.turn == id)
            || self.mode != RoomMode::Autonomous
            || targets.is_empty()
        {
            return Ok(());
        }
        let depth = t.depth.saturating_add(1);
        let mut seen = BTreeSet::new();
        let mut allowed = Vec::new();
        for &target in targets {
            if target != t.member && self.members.contains(&target) && seen.insert(target) {
                allowed.push(target);
            }
        }
        if allowed.is_empty() {
            return Ok(());
        }
        if self.max_depth >= self.caps.max_hops || depth > self.caps.max_hops {
            self.paused = Some(PauseReason::HopLimit);
            return Ok(());
        }
        if allowed
            .iter()
            .any(|id| self.visits.get(id).copied().unwrap_or(0) >= self.caps.max_revisits)
        {
            self.paused = Some(PauseReason::RevisitLimit);
            return Ok(());
        }
        if !self.caps.allow_return
            && let Some(from) = t.invoked_by
        {
            allowed.retain(|member| *member != from);
        }
        if allowed.is_empty() {
            self.paused = Some(PauseReason::RelayReturn);
            return Ok(());
        }
        if self.queue.len() + allowed.len() > 100 {
            self.paused = Some(PauseReason::TurnLimit);
            return Ok(());
        }
        for member in allowed {
            self.queue.push_back(RoomTurn {
                id: Uuid::new_v4(),
                member,
                prompt: reply.clone(),
                depth,
                invoked_by: Some(t.member),
            });
        }
        Ok(())
    }
    pub fn fail(&mut self, id: Id, ambiguous: bool) -> Result<()> {
        if self.active.as_ref().is_none_or(|t| t.id != id) {
            return Err(Error::Conflict);
        }
        self.active = None;
        self.paused = Some(if ambiguous {
            PauseReason::DeliveryUnknown
        } else {
            PauseReason::ProviderError
        });
        Ok(())
    }
    pub fn stop(&mut self) {
        self.queue.clear();
        self.active = None;
        self.paused = Some(PauseReason::Stopped)
    }
    pub fn recover_after_restart(&mut self) {
        self.reconcile_member_epochs(crate::now_ms());
        if self.active.take().is_some() || !self.queue.is_empty() {
            self.queue.clear();
            self.paused = Some(PauseReason::DeliveryUnknown)
        }
    }
}
/// Exact @alias only; never dispatch text containing a partial name.
pub fn mentions(text: &str, names: &BTreeMap<String, Id>) -> Vec<Id> {
    let mut ids = BTreeSet::new();
    for token in text.split_whitespace() {
        if let Some(name) = token.strip_prefix('@') {
            let name = name.trim_end_matches([',', '.', ':', ';', '!', '?']);
            if let Some(id) = names.get(name) {
                ids.insert(*id);
            }
        }
    }
    ids.into_iter().collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn membership_epochs_survive_roundtrip_and_change_on_rejoin() {
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let mut room = Room::new("x", vec![a, b], RoomMode::Manual).unwrap();
        let old = room.member_epoch(a).unwrap();
        let encoded = serde_json::to_string(&room).unwrap();
        room = serde_json::from_str(&encoded).unwrap();
        assert_eq!(room.member_epoch(a).unwrap(), old);
        room.members.retain(|id| *id != a);
        room.reconcile_member_epochs(old.joined_at_ms);
        assert!(room.member_epoch(a).is_err());
        room.members.push(a);
        room.reconcile_member_epochs(old.joined_at_ms);
        assert_ne!(room.member_epoch(a).unwrap().id, old.id);
        assert_eq!(room.member_epoch(a).unwrap().joined_at_ms, old.joined_at_ms);
        room.members.clear();
        room.reconcile_member_epochs(old.joined_at_ms);
        assert!(room.validate(&BTreeSet::from([a, b])).is_ok());
        assert!(Room::new("empty", vec![], RoomMode::Manual).is_err());
    }
    #[test]
    fn legacy_membership_never_invents_past_join_date() {
        let a = Uuid::new_v4();
        let room = Room::new("legacy", vec![a], RoomMode::Manual).unwrap();
        let mut json = serde_json::to_value(room).unwrap();
        json.as_object_mut().unwrap().remove("member_epochs");
        let mut decoded: Room = serde_json::from_value(json).unwrap();
        decoded.validate(&BTreeSet::from([a])).unwrap();
        assert!(decoded.member_epoch(a).is_err());
        decoded.reconcile_member_epochs(500);
        assert_eq!(decoded.member_epoch(a).unwrap().joined_at_ms, 500);
    }
    #[test]
    fn bounded_hops_and_final() {
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let mut r = Room::new("x", vec![a, b], RoomMode::Autonomous).unwrap();
        r.caps.max_hops = 1;
        r.submit("start".into(), &[a]).unwrap();
        let t = r.next_turn().unwrap().unwrap();
        r.finish(t.id, "pass".into(), &[b]).unwrap();
        let t = r.next_turn().unwrap().unwrap();
        r.finish(t.id, "back".into(), &[a]).unwrap();
        assert_eq!(r.paused, Some(PauseReason::HopLimit));
        r.submit("again".into(), &[a]).unwrap();
        let t = r.next_turn().unwrap().unwrap();
        r.finish(t.id, "[FINAL] done".into(), &[b]).unwrap();
        assert!(r.queue.is_empty());
        assert!(r.messages.last().unwrap().final_deliverable);
    }
    #[test]
    fn group_turn_fifo_preserves_first_occurrence_and_caps() {
        let a = Uuid::from_u128(1);
        let b = Uuid::from_u128(2);
        let c = Uuid::from_u128(3);
        let mut r = Room::new("ordered", vec![a, b, c], RoomMode::Autonomous).unwrap();
        r.caps.max_turns = 2;
        assert!(r.submit("too many".into(), &[c, b, a, c]).is_err());
        assert!(r.messages.is_empty() && r.queue.is_empty());
        r.submit("first".into(), &[c, b, c, b]).unwrap();
        assert_eq!(
            r.queue.iter().map(|t| t.member).collect::<Vec<_>>(),
            vec![c, b]
        );
        let t = r.next_turn().unwrap().unwrap();
        assert_eq!(t.member, c);
        r.finish(t.id, "done".into(), &[]).unwrap();
        assert_eq!(r.next_turn().unwrap().unwrap().member, b);
        let mut r = Room::new("relay", vec![a, b, c], RoomMode::Autonomous).unwrap();
        r.submit("first".into(), &[a]).unwrap();
        let t = r.next_turn().unwrap().unwrap();
        r.finish(t.id, "delegate".into(), &[c, b, c, a]).unwrap();
        assert_eq!(
            r.queue.iter().map(|t| t.member).collect::<Vec<_>>(),
            vec![c, b]
        );
    }
    #[test]
    fn rejects_unknown_and_manual_does_not_relay() {
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let mut r = Room::new("x", vec![a, b], RoomMode::Manual).unwrap();
        assert!(r.submit("x".into(), &[Uuid::new_v4()]).is_err());
        r.submit("x".into(), &[a]).unwrap();
        let t = r.next_turn().unwrap().unwrap();
        r.finish(t.id, "pass".into(), &[b]).unwrap();
        assert!(r.next_turn().unwrap().is_none());
    }
}
