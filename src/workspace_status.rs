//! Local activity and attention summary. Never infers remote running state.
use crate::{
    Delivery, Id, Role, Snapshot, dot_native_journal::NativeState, room::PauseReason,
    room_ownership::RoomOwner, schedule::Outcome,
};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Target {
    Account(Id),
    Group(Id),
    Conflict(Id),
}
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Status {
    pub local_workers: usize,
    pub queued_turns: usize,
    pub unresolved_delivery: usize,
    pub failed_delivery: usize,
    pub native_active: usize,
    pub native_unresolved: usize,
    pub group_paused: bool,
    pub ownership_conflict: bool,
    pub schedule_attention: usize,
}
impl Status {
    pub fn active(&self) -> bool {
        self.local_workers > 0 || self.queued_turns > 0 || self.native_active > 0
    }
    pub fn attention(&self) -> usize {
        self.unresolved_delivery
            + self.failed_delivery
            + self.native_unresolved
            + usize::from(self.group_paused)
            + usize::from(self.ownership_conflict)
            + self.schedule_attention
    }
}
#[derive(Debug, Default)]
pub struct WorkspaceStatus {
    pub routes: BTreeMap<Target, Status>,
    pub active_routes: usize,
    pub attention_records: usize,
}
fn owner(state: &Snapshot, id: Id) -> Target {
    match state.room_owner(id) {
        Ok(RoomOwner::Direct) => Target::Account(id),
        Ok(RoomOwner::Group(room)) => Target::Group(room),
        Err(_) => Target::Conflict(id),
    }
}
pub fn summarize(state: &Snapshot, workers: impl IntoIterator<Item = Id>) -> WorkspaceStatus {
    let mut out = WorkspaceStatus::default();
    for conflict in state.room_ownership_conflicts() {
        out.routes
            .entry(Target::Conflict(conflict.account))
            .or_default()
            .ownership_conflict = true;
    }
    for id in workers {
        let target = if state.rooms.iter().any(|room| room.id == id) {
            Target::Group(id)
        } else if state.account(id).is_ok() {
            owner(state, id)
        } else {
            continue;
        };
        out.routes.entry(target).or_default().local_workers += 1;
    }
    for room in &state.rooms {
        let paused = matches!(
            room.paused,
            Some(PauseReason::DeliveryUnknown | PauseReason::ProviderError)
        );
        if !room.queue.is_empty() || room.active.is_some() || paused {
            let status = out.routes.entry(Target::Group(room.id)).or_default();
            status.queued_turns = room.queue.len() + usize::from(room.active.is_some());
            status.group_paused = paused;
        }
    }
    for account in &state.accounts {
        let route = owner(state, account.id);
        for row in state
            .messages(account.id)
            .iter()
            .filter(|m| m.role == Role::User)
        {
            match row.delivery {
                Delivery::Unknown if row.outbox_reviewed_at_ms.is_none() => {
                    out.routes.entry(route).or_default().unresolved_delivery += 1;
                }
                Delivery::Failed => out.routes.entry(route).or_default().failed_delivery += 1,
                _ => {}
            }
        }
    }
    for record in state.native_journal.records() {
        let route = owner(state, record.account());
        if record.state().active() {
            out.routes.entry(route).or_default().native_active += 1;
        } else if matches!(
            record.state(),
            NativeState::Unknown
                | NativeState::RemoteFailed
                | NativeState::RemoteCompletedWithoutResult
        ) {
            out.routes.entry(route).or_default().native_unresolved += 1;
        }
    }
    for schedule in &state.schedules {
        if schedule.history.last().is_some_and(|r| {
            matches!(
                r.outcome,
                Outcome::Unknown
                    | Outcome::Failed
                    | Outcome::MissingCredential
                    | Outcome::TargetChanged
            )
        }) {
            out.routes
                .entry(owner(state, schedule.target.id))
                .or_default()
                .schedule_attention += 1;
        }
    }
    out.active_routes = out.routes.values().filter(|s| s.active()).count();
    out.attention_records = out.routes.values().map(Status::attention).sum();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Account, Message, Provider, RoomMode};
    #[test]
    fn group_workers_count_one_route_and_reviewed_unknown_is_not_attention() {
        let mut state = Snapshot::default();
        let mut arow = Account::new("A", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        let mut brow = Account::new("B", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        let (a, b) = (arow.id, brow.id);
        arow.remote_profile = Some("a".into());
        arow.remote_room = Some("room-a".into());
        brow.remote_profile = Some("b".into());
        brow.remote_room = Some("room-b".into());
        state.add_account(arow).unwrap();
        state.add_account(brow).unwrap();
        let mut archive =
            Message::new(Role::User, "reviewed".into(), None, Delivery::Unknown).unwrap();
        archive.outbox_reviewed_at_ms = Some(crate::now_ms());
        state.append(b, archive).unwrap();
        state
            .append(
                a,
                Message::new(Role::User, "unresolved".into(), None, Delivery::Unknown).unwrap(),
            )
            .unwrap();
        let room = state
            .create_owned_room("Test", vec![a, b], RoomMode::Manual)
            .unwrap();
        let summary = summarize(&state, [room, a, b]);
        assert_eq!(summary.active_routes, 1);
        assert_eq!(summary.attention_records, 1);
        assert_eq!(summary.routes[&Target::Group(room)].local_workers, 3);
        assert_eq!(summary.routes.len(), 1);
    }
    #[test]
    fn unresolved_paused_group_and_local_queue_are_not_remote_work_claims() {
        let mut state = Snapshot::default();
        let a = Account::new(
            "fixture",
            Provider::Hermes,
            Provider::Hermes.default_url(),
            "hermes",
        )
        .unwrap();
        let id = a.id;
        state.add_account(a).unwrap();
        let room = state
            .create_owned_room("Test", vec![id], RoomMode::Manual)
            .unwrap();
        state.rooms[0].submit("fixture".into(), &[id]).unwrap();
        let queued = summarize(&state, []);
        assert_eq!(queued.routes[&Target::Group(room)].queued_turns, 1);
        assert_eq!(queued.routes[&Target::Group(room)].local_workers, 0);
        state.rooms[0].stop();
        state.rooms[0].paused = Some(PauseReason::DeliveryUnknown);
        let paused = summarize(&state, []);
        assert_eq!(paused.active_routes, 0);
        assert_eq!(paused.attention_records, 1);
    }
}
