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
/// A small read-only preview of recorded local schedule slots. This is not
/// a scheduler, eligibility decision, credential check or promise to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpcomingSchedule<'a> {
    pub id: Id,
    pub name: &'a str,
    pub target_name: &'a str,
    pub slot_ms: u64,
    pub requires_review: bool,
    pub pending: bool,
    pub due_or_elapsed: bool,
}
impl UpcomingSchedule<'_> {
    pub fn slot_label(&self) -> String {
        crate::schedule::slot_label(self.slot_ms)
    }
}

/// Match BotArk's earliest-three enabled-slot preview, with exact local
/// route/TZDB and elapsed markers. Stable ties preserve stored row order.
/// No recurrence recomputation, state mutation or remote/credential access.
pub fn upcoming_schedules(state: &Snapshot, now: u64) -> Vec<UpcomingSchedule<'_>> {
    let mut slots: Vec<_> = state
        .schedules
        .iter()
        .filter_map(|schedule| schedule.next_at_ms.map(|slot| (schedule, slot)))
        .collect();
    slots.sort_by_key(|(_, slot)| *slot);
    slots.truncate(3);
    slots
        .into_iter()
        .map(|(schedule, slot_ms)| UpcomingSchedule {
            id: schedule.id,
            name: &schedule.name,
            target_name: &schedule.target.name,
            slot_ms,
            requires_review: !schedule.calendar_available()
                || state
                    .active_account_for(&schedule.target, crate::active_route::RouteUse::Direct)
                    .is_err(),
            pending: schedule.pending(),
            due_or_elapsed: slot_ms <= now,
        })
        .collect()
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
    // Reuse the same authoritative conflict detection used for the summary.
    // For a valid unique-account snapshot this is exactly room_owner's alias
    // and multiple-membership predicate; never use the display projection
    // for send admission or retain it across snapshot changes.
    let conflicts = state.room_ownership_conflicts();
    let conflicted: std::collections::BTreeSet<_> = conflicts.iter().map(|c| c.account).collect();
    let known: std::collections::BTreeSet<_> = state.accounts.iter().map(|a| a.id).collect();
    let mut memberships = BTreeMap::new();
    for room in &state.rooms {
        for member in &room.members {
            memberships.entry(*member).or_insert(room.id);
        }
    }
    // room_owner chooses the first matching Account, while conflict reports
    // may include another record with that malformed duplicate ID. Preserve
    // the old singleton lookup in that case instead of conflating records.
    let duplicate_accounts = known.len() != state.accounts.len();
    let owner_bulk = |id| {
        if duplicate_accounts {
            owner(state, id)
        } else if !known.contains(&id) || conflicted.contains(&id) {
            Target::Conflict(id)
        } else {
            memberships
                .get(&id)
                .copied()
                .map_or(Target::Account(id), Target::Group)
        }
    };
    for conflict in conflicts {
        out.routes
            .entry(Target::Conflict(conflict.account))
            .or_default()
            .ownership_conflict = true;
    }
    for id in workers {
        let target = if state.rooms.iter().any(|room| room.id == id) {
            Target::Group(id)
        } else if known.contains(&id) {
            owner_bulk(id)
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
        let route = owner_bulk(account.id);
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
        let route = owner_bulk(record.account());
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
                .entry(owner_bulk(schedule.target.id))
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
    // Direct differential oracle for the previous display aggregation.
    fn summarize_legacy(
        state: &Snapshot,
        workers: impl IntoIterator<Item = Id>,
    ) -> WorkspaceStatus {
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

    fn assert_legacy_summary(state: &Snapshot, workers: &[Id]) -> WorkspaceStatus {
        let expected = summarize_legacy(state, workers.iter().copied());
        let actual = summarize(state, workers.iter().copied());
        assert_eq!(actual.routes, expected.routes);
        assert_eq!(actual.active_routes, expected.active_routes);
        assert_eq!(actual.attention_records, expected.attention_records);
        actual
    }

    #[test]
    fn summary_bulk_owner_preserves_local_evidence_and_legacy_conflicts() {
        use crate::{
            Credentials, Error, Room, Store,
            account_lifecycle::{LifecycleReview, LifecycleState},
            dot_native_journal::NativeMode,
            schedule::Schedule,
        };
        use std::collections::BTreeSet;
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut state = Snapshot::default();
        let mut ids = Vec::new();
        for i in 0..8 {
            let mut a = Account::new(
                &format!("Fixture {i}"),
                Provider::Dot,
                Provider::Dot.default_url(),
                "",
            )
            .unwrap();
            a.remote_profile = Some(format!("profile-{i}"));
            a.remote_room = Some(format!("room-{i}"));
            ids.push(a.id);
            state.add_account(a).unwrap();
        }
        let [a, b, c, d, e, f, g, h] = ids[..] else {
            unreachable!()
        };
        let group_one = state
            .create_owned_room("First", vec![a, b], RoomMode::Manual)
            .unwrap();
        let group_two = state
            .create_owned_room("Second", vec![c], RoomMode::Manual)
            .unwrap();
        for id in ids {
            for (delivery, reviewed) in [
                (Delivery::Unknown, false),
                (Delivery::Unknown, true),
                (Delivery::Failed, false),
                (Delivery::Accepted, false),
            ] {
                let mut row =
                    Message::new(Role::User, "fixture row".into(), None, delivery).unwrap();
                if reviewed {
                    row.outbox_reviewed_at_ms = Some(row.created_at_ms);
                }
                state.append(id, row).unwrap();
            }
        }
        state.rooms[0]
            .submit("Local queued work".into(), &[a])
            .unwrap();
        state.rooms[1].paused = Some(PauseReason::DeliveryUnknown);
        for id in [d, e, f] {
            let account = state.account(id).unwrap().clone();
            let schedule =
                Schedule::new(account, "Local schedule", "fixture", 1000, 1, Some(5)).unwrap();
            let sid = schedule.id;
            let slot = schedule.next_at_ms.unwrap();
            state.add_schedule(schedule).unwrap();
            assert!(
                state
                    .claim_schedule(sid, slot, false, false)
                    .unwrap()
                    .is_none()
            );
            assert_eq!(
                state
                    .schedules
                    .last()
                    .unwrap()
                    .history
                    .last()
                    .unwrap()
                    .outcome,
                Outcome::MissingCredential
            );
            if id == d {
                // An older attention history does not count if the latest
                // recorded run was Busy.
                let next = state.schedules.last().unwrap().next_at_ms.unwrap();
                assert!(
                    state
                        .claim_schedule(sid, next, true, false)
                        .unwrap()
                        .is_none()
                );
            }
            if id == e {
                state.pause_schedule(sid).unwrap();
            }
        }
        let missing = Id::new_v4();
        let mut stale = state.schedules[2].clone();
        stale.id = Id::new_v4();
        stale.target.id = missing;
        stale.next_at_ms = None;
        state.schedules.push(stale);
        for id in [e, f] {
            let account = state.account(id).unwrap().clone();
            let claim = state
                .native_journal
                .claim(
                    &account,
                    "thread",
                    NativeMode::ExistingThread,
                    "mock",
                    "medium",
                    "fixture",
                    10,
                )
                .unwrap();
            state
                .native_journal
                .finish(claim.id(), claim.draft().target(), Err(Error::Protocol), 11)
                .unwrap();
        }
        state.validate().unwrap();
        store.save(&state).unwrap();
        let credentials = Credentials::default();
        let protected = BTreeSet::new();
        let review = LifecycleReview::prepare(
            &state,
            &credentials,
            e,
            LifecycleState::Archived,
            &protected,
        )
        .unwrap();
        let review_id = review.id();
        store
            .confirm_account_lifecycle(&mut state, &credentials, review, review_id, &protected)
            .unwrap();
        let state = store.load().unwrap();
        assert!(state.is_account_archived(e));
        let original = std::fs::read(store.path()).unwrap();
        let workers = [group_one, group_two, a, b, d, d, e, g, h, missing];
        let result = assert_legacy_summary(&state, &workers);
        assert_eq!(result.routes[&Target::Group(group_one)].local_workers, 3);
        assert_eq!(result.routes[&Target::Account(d)].local_workers, 2);
        assert_eq!(result.routes[&Target::Account(d)].schedule_attention, 0);
        assert_eq!(result.routes[&Target::Account(e)].schedule_attention, 1);
        assert_eq!(result.routes[&Target::Account(e)].native_unresolved, 1);
        assert_eq!(
            result.routes[&Target::Conflict(missing)].schedule_attention,
            1
        );
        assert_eq!(result.routes[&Target::Conflict(missing)].local_workers, 0);
        assert_eq!(
            result.routes[&Target::Group(group_one)].unresolved_delivery,
            2
        );
        assert_eq!(result.routes[&Target::Group(group_one)].failed_delivery, 2);
        // Archive is still a local retained route in this summary; the
        // separate dashboard visibility filter remains unchanged.
        assert_eq!(std::fs::read(store.path()).unwrap(), original);
        // A still active local Native claim joins the same display route.
        let mut state = state;
        let account = state.account(g).unwrap().clone();
        state
            .native_journal
            .claim(
                &account,
                "thread",
                NativeMode::ExistingThread,
                "mock",
                "medium",
                "fixture",
                20,
            )
            .unwrap();
        assert_eq!(
            assert_legacy_summary(&state, &workers).routes[&Target::Account(g)].native_active,
            1
        );
        // Two direct aliases without membership remain direct; grouped
        // aliases and multiple separate room memberships remain conflicts.
        state.accounts[5].remote_room = state.accounts[6].remote_room.clone();
        state.accounts[3].remote_profile = state.accounts[0].remote_profile.clone();
        let mut cross = Room::new("Legacy conflicting room", vec![a, c], RoomMode::Manual).unwrap();
        // A worker ID matching both room and account still denotes room.
        cross.id = h;
        state.rooms.push(cross);
        let legacy = assert_legacy_summary(&state, &workers);
        for id in [a, c, d] {
            assert!(legacy.routes[&Target::Conflict(id)].ownership_conflict);
        }
        assert!(legacy.routes.contains_key(&Target::Account(f)));
        assert!(legacy.routes.contains_key(&Target::Account(g)));
        assert_eq!(legacy.routes[&Target::Group(h)].local_workers, 1);
        // Malformed transient duplicate membership/room ID/unknown member,
        // then duplicate account ID, must retain singleton fallback semantics.
        state.rooms[1].members.extend([c, missing]);
        state.rooms[1].id = group_one;
        assert_legacy_summary(&state, &workers);
        let mut duplicate = state.accounts[5].clone();
        duplicate.id = a;
        state.accounts.push(duplicate);
        assert_legacy_summary(&state, &workers);
    }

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
