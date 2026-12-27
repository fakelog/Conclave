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
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoomTurn {
    pub id: Id,
    pub member: Id,
    pub prompt: String,
    pub depth: u8,
    pub invoked_by: Option<Id>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Room {
    pub id: Id,
    pub name: String,
    pub members: Vec<Id>,
    pub mode: RoomMode,
    pub caps: RelayCaps,
    pub messages: Vec<Message>,
    pub queue: VecDeque<RoomTurn>,
    pub active: Option<RoomTurn>,
    pub turns: u16,
    pub visits: BTreeMap<Id, u8>,
    pub max_depth: u8,
    pub paused: Option<PauseReason>,
}
impl Room {
    pub fn new(name: &str, members: Vec<Id>, mode: RoomMode) -> Result<Self> {
        let ids = members.iter().copied().collect::<BTreeSet<_>>();
        let r = Self {
            id: Uuid::new_v4(),
            name: name.trim().into(),
            members,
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
        r.validate(&ids)?;
        Ok(r)
    }
    pub fn validate(&self, known: &BTreeSet<Id>) -> Result<()> {
        self.caps.validate()?;
        let members = self.members.iter().copied().collect::<BTreeSet<_>>();
        if self.name.is_empty()
            || self.name.len() > 100
            || self.members.is_empty()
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
        validate_messages(&self.messages, known)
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
        let unique = targets.iter().copied().collect::<BTreeSet<_>>();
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
        if self.mode != RoomMode::Autonomous || targets.is_empty() {
            return Ok(());
        }
        let depth = t.depth.saturating_add(1);
        let mut allowed = BTreeSet::new();
        for &target in targets {
            if target != t.member && self.members.contains(&target) {
                allowed.insert(target);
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
            allowed.remove(&from);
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
