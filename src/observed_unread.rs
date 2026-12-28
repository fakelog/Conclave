//! Session-only markers for exact new direct Dot assistant observations.
//! Never a remote read receipt, historical backfill, or background watcher.
use crate::{
    Account, Credentials, Delivery, Id, Message, Provider, Role, Snapshot, active_route::RouteUse,
};
use std::collections::{BTreeMap, BTreeSet};

const MAX_ROUTES: usize = 512;
const MAX_ROWS_PER_ROUTE: usize = 256;

fn visible_assistant(state: &Snapshot, account: Id, row: &Message) -> bool {
    row.role == Role::Assistant
        && row.member.is_none()
        && row.delivery == Delivery::Accepted
        && row.remote_id.as_deref().is_some_and(|remote| {
            crate::dot::valid_id(remote) && state.dot_message_deleted_at(account, remote).is_none()
        })
        && state
            .account(account)
            .ok()
            .and_then(|a| a.remote_room.as_deref())
            .and_then(|room| crate::dot_observation::verified_created_at_ns(row, room))
            .is_some()
        && !row
            .dot_observation
            .as_ref()
            .is_some_and(|o| o.elicitation.is_some())
}

/// Shared conservative freshness rule for the authenticated SSE/Celsius
/// callback **only**. It does not authorize a subscription or prove an
/// assistant message is a response to a particular request.
pub(crate) fn fresh_live_dot_message_ids(
    before: &Snapshot,
    after: &Snapshot,
    id: Id,
    started_ms: u64,
    now_ms: u64,
) -> Vec<Id> {
    if started_ms == 0 || now_ms < started_ms {
        return vec![];
    }
    let Ok(route) = before.active_account(id, RouteUse::Direct) else {
        return vec![];
    };
    let account = route.account();
    if account.provider != Provider::Dot
        || account.remote_profile.is_none()
        || account.remote_room.is_none()
        || after.active_account_for(account, RouteUse::Direct).is_err()
    {
        return vec![];
    }
    let known_remote: BTreeSet<_> = before
        .messages(id)
        .iter()
        .filter_map(|m| m.remote_id.as_deref())
        .collect();
    let known_local: BTreeSet<_> = before.messages(id).iter().map(|m| m.id).collect();
    after
        .messages(id)
        .iter()
        .filter(|m| {
            visible_assistant(after, id, m)
                && m.created_at_ms >= started_ms
                && m.created_at_ms <= now_ms
                && now_ms.saturating_sub(m.created_at_ms) <= 60_000
                && !known_local.contains(&m.id)
                && m.remote_id.as_deref().is_some_and(|remote| {
                    !known_remote.contains(remote)
                        && before.dot_message_deleted_at(id, remote).is_none()
                })
        })
        .map(|m| m.id)
        .collect()
}

/// The live callback has already checked its exact registered cancellation
/// lease and room/actor proof. No secret or message content is stored here.
pub struct Observation<'a> {
    pub account: &'a Account,
    pub generation: Id,
    pub started_ms: u64,
    pub now_ms: u64,
    pub window_inactive: bool,
}
#[derive(Default)]
pub struct ObservedUnread {
    routes: BTreeMap<Id, RouteMarkers>,
}
struct RouteMarkers {
    account: Account,
    generation: Id,
    revision: Id,
    rows: BTreeMap<Id, String>,
    limit_reached: bool,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Summary {
    pub count: usize,
    /// Additional observed rows were not tracked due to the session cap;
    /// the count is not an exact total when this is true.
    pub limit_reached: bool,
}
#[derive(Clone, PartialEq, Eq)]
pub struct ReadPin {
    account: Id,
    generation: Id,
    revision: Id,
    rows: BTreeMap<Id, String>,
    limit_reached: bool,
}
impl ReadPin {
    pub fn account(&self) -> Id {
        self.account
    }
    pub fn summary(&self) -> Summary {
        Summary {
            count: self.rows.len(),
            limit_reached: self.limit_reached,
        }
    }
}
impl RouteMarkers {
    fn current(&self, state: &Snapshot, credentials: &Credentials) -> bool {
        state
            .active_account_for(&self.account, RouteUse::Direct)
            .is_ok()
            && credentials.generation(self.account.id) == Some(self.generation)
    }
    fn visible_rows(&self, state: &Snapshot) -> BTreeMap<Id, String> {
        state
            .messages(self.account.id)
            .iter()
            .filter_map(|row| {
                let expected = self.rows.get(&row.id)?;
                (row.remote_id.as_ref() == Some(expected)
                    && visible_assistant(state, self.account.id, row))
                .then(|| (row.id, expected.clone()))
            })
            .collect()
    }
}
impl ObservedUnread {
    /// Reconcile after every successful owner/route/credential mutation,
    /// including temporary changes later reverted to an identical route.
    /// This permanently drops old direct markers on joining a group.
    pub fn reconcile(&mut self, state: &Snapshot, credentials: &Credentials) {
        self.routes.retain(|_, route| {
            if !route.current(state, credentials) {
                return false;
            }
            let visible = route.visible_rows(state);
            if route.rows != visible {
                route.rows = visible;
                route.revision = Id::new_v4();
            }
            !route.rows.is_empty() || route.limit_reached
        });
    }
    /// Called only **after** the actual live merge has durably saved. A
    /// failed Store write cannot create a marker. No history read calls this.
    pub fn observe_live(
        &mut self,
        before: &Snapshot,
        after: &Snapshot,
        credentials: &Credentials,
        observation: Observation<'_>,
    ) {
        self.reconcile(after, credentials);
        let id = observation.account.id;
        if !observation.window_inactive
            || credentials.generation(id) != Some(observation.generation)
            || before
                .active_account_for(observation.account, RouteUse::Direct)
                .is_err()
            || after
                .active_account_for(observation.account, RouteUse::Direct)
                .is_err()
        {
            return;
        }
        let fresh = fresh_live_dot_message_ids(
            before,
            after,
            id,
            observation.started_ms,
            observation.now_ms,
        );
        if fresh.is_empty() {
            return;
        }
        if !self.routes.contains_key(&id) && self.routes.len() >= MAX_ROUTES {
            return;
        }
        let route = self.routes.entry(id).or_insert_with(|| RouteMarkers {
            account: observation.account.clone(),
            generation: observation.generation,
            revision: Id::new_v4(),
            rows: BTreeMap::new(),
            limit_reached: false,
        });
        let fresh: BTreeSet<_> = fresh.into_iter().collect();
        let mut changed = false;
        for row in after.messages(id).iter().filter(|m| fresh.contains(&m.id)) {
            let Some(remote) = row.remote_id.as_ref() else {
                continue;
            };
            if route.rows.contains_key(&row.id) {
                continue;
            }
            if route.rows.len() >= MAX_ROWS_PER_ROUTE {
                // Every newer untracked observation also invalidates a
                // painted Mark read action, even with an unchanged badge.
                changed = true;
                route.limit_reached = true;
                continue;
            }
            route.rows.insert(row.id, remote.clone());
            changed = true;
        }
        if changed {
            route.revision = Id::new_v4();
        }
    }
    /// Exact currently visible markers, or none for an invalid/private route.
    /// No mutation in rendering; never carries transcript text.
    pub fn read_pin(&self, state: &Snapshot, credentials: &Credentials, id: Id) -> Option<ReadPin> {
        let route = self.routes.get(&id)?;
        if !route.current(state, credentials) {
            return None;
        }
        let rows = route.visible_rows(state);
        if rows.is_empty() && !route.limit_reached {
            return None;
        }
        Some(ReadPin {
            account: id,
            generation: route.generation,
            revision: route.revision,
            rows,
            limit_reached: route.limit_reached,
        })
    }
    pub fn summary(&self, state: &Snapshot, credentials: &Credentials, id: Id) -> Option<Summary> {
        self.read_pin(state, credentials, id)
            .map(|pin| pin.summary())
    }
    /// Local acknowledgement of precisely the painted set; stale actions
    /// cannot consume a later observation, different account or rekey.
    pub fn mark_read(
        &mut self,
        state: &Snapshot,
        credentials: &Credentials,
        pin: &ReadPin,
    ) -> bool {
        if self.read_pin(state, credentials, pin.account).as_ref() != Some(pin) {
            return false;
        }
        self.routes.remove(&pin.account);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RoomMode;
    fn fixture() -> (Snapshot, Account, Credentials) {
        let mut state = Snapshot::default();
        let mut a =
            Account::new("fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some("fixture-profile".into());
        a.remote_room = Some("fixture-room".into());
        state.add_account(a.clone()).unwrap();
        let mut credentials = Credentials::default();
        credentials.set(a.id, "synthetic-only".into()).unwrap();
        (state, a, credentials)
    }
    fn row(remote: &str, ms: u64, role: Role, delivery: Delivery) -> Message {
        let mut m = Message::new(role, "synthetic local text".into(), None, delivery).unwrap();
        m.remote_id = Some(remote.into());
        m.created_at_ms = ms;
        if delivery == Delivery::Accepted && matches!(role, Role::Assistant | Role::User) && ms != 0
        {
            crate::dot_observation::record_verified_created_at(
                &mut m,
                "fixture-room",
                ms * 1_000_000,
            )
            .unwrap();
        }
        m
    }
    fn observe(
        markers: &mut ObservedUnread,
        before: &Snapshot,
        after: &Snapshot,
        a: &Account,
        credentials: &Credentials,
        inactive: bool,
    ) {
        markers.observe_live(
            before,
            after,
            credentials,
            Observation {
                account: a,
                generation: credentials.generation(a.id).unwrap(),
                started_ms: 100_000,
                now_ms: 100_100,
                window_inactive: inactive,
            },
        );
    }
    #[test]
    fn fresh_direct_only_and_exact_local_mark_read() {
        let (mut before, a, mut credentials) = fixture();
        let known = row("known", 99_999, Role::Assistant, Delivery::Accepted);
        before.append(a.id, known.clone()).unwrap();
        let mut after = before.clone();
        for m in [
            row("fresh", 100_020, Role::Assistant, Delivery::Accepted),
            row("old", 99_998, Role::Assistant, Delivery::Accepted),
            row("echo", 100_021, Role::User, Delivery::Accepted),
            row("unknown", 0, Role::Assistant, Delivery::Accepted),
            row("future", 100_101, Role::Assistant, Delivery::Accepted),
        ] {
            after.append(a.id, m).unwrap();
        }
        let mut unproven = row("unproven", 100_050, Role::Assistant, Delivery::Accepted);
        unproven.dot_observation = None;
        after.append(a.id, unproven).unwrap();
        let mut markers = ObservedUnread::default();
        observe(&mut markers, &before, &after, &a, &credentials, false);
        assert!(markers.summary(&after, &credentials, a.id).is_none());
        observe(&mut markers, &before, &after, &a, &credentials, true);
        let old = markers.read_pin(&after, &credentials, a.id).unwrap();
        assert_eq!(old.summary().count, 1);
        assert!(!after.local_settings.dot_live_notifications);
        observe(&mut markers, &after, &after, &a, &credentials, true);
        assert!(markers.read_pin(&after, &credentials, a.id).as_ref() == Some(&old));
        let mut updated = after.clone();
        updated
            .append(
                a.id,
                row("second", 100_030, Role::Assistant, Delivery::Accepted),
            )
            .unwrap();
        observe(&mut markers, &after, &updated, &a, &credentials, true);
        assert!(!markers.mark_read(&updated, &credentials, &old));
        let current = markers.read_pin(&updated, &credentials, a.id).unwrap();
        assert_eq!(current.summary().count, 2);
        assert!(markers.mark_read(&updated, &credentials, &current));
        assert!(markers.summary(&updated, &credentials, a.id).is_none());
        assert!(!markers.mark_read(&updated, &credentials, &current));
        // Fresh merge again only for the local synthetic route; a credential
        // rotation invalidates prior markers permanently.
        observe(&mut markers, &before, &after, &a, &credentials, true);
        credentials.set(a.id, "rotated-synthetic".into()).unwrap();
        markers.reconcile(&after, &credentials);
        assert!(markers.summary(&after, &credentials, a.id).is_none());
    }
    #[test]
    fn group_join_leave_does_not_revive_private_markers() {
        let (before, a, credentials) = fixture();
        let mut after = before.clone();
        after
            .append(
                a.id,
                row("fresh", 100_020, Role::Assistant, Delivery::Accepted),
            )
            .unwrap();
        let mut markers = ObservedUnread::default();
        observe(&mut markers, &before, &after, &a, &credentials, true);
        assert_eq!(
            markers.summary(&after, &credentials, a.id).unwrap().count,
            1
        );
        let group = after
            .create_owned_room("group", vec![a.id], RoomMode::Manual)
            .unwrap();
        markers.reconcile(&after, &credentials);
        assert!(markers.summary(&after, &credentials, a.id).is_none());
        after.remove_owned_member(group, a.id).unwrap();
        markers.reconcile(&after, &credentials);
        assert!(markers.summary(&after, &credentials, a.id).is_none());
    }
    #[test]
    fn tombstone_and_route_aba_cannot_reuse_marker() {
        let (before, a, credentials) = fixture();
        let mut after = before.clone();
        after
            .append(
                a.id,
                row("fresh", 100_020, Role::Assistant, Delivery::Accepted),
            )
            .unwrap();
        let mut markers = ObservedUnread::default();
        observe(&mut markers, &before, &after, &a, &credentials, true);
        let pin = markers.read_pin(&after, &credentials, a.id).unwrap();
        let tombstone = crate::dot_tombstone::RemoteTombstone::from_wire(
            &a,
            &serde_json::json!({
                "id":"fresh","room_id":"fixture-room","deleted_at":"2026-01-01T00:00:00Z"
            }),
        )
        .unwrap()
        .unwrap();
        let mut deleted = after.clone();
        deleted.dot_tombstones.insert(&a, tombstone).unwrap();
        assert!(markers.summary(&deleted, &credentials, a.id).is_none());
        assert!(!markers.mark_read(&deleted, &credentials, &pin));
        markers.reconcile(&deleted, &credentials);
        assert!(markers.summary(&after, &credentials, a.id).is_none());
        observe(&mut markers, &before, &after, &a, &credentials, true);
        let mut alternate = after.clone();
        alternate.account_mut(a.id).unwrap().remote_room = Some("other-room".into());
        markers.reconcile(&alternate, &credentials);
        assert!(markers.summary(&after, &credentials, a.id).is_none());
    }
    #[test]
    fn bounded_marker_limit_is_explicit_and_no_silent_eviction() {
        let (before, a, credentials) = fixture();
        let mut after = before.clone();
        for i in 0..MAX_ROWS_PER_ROUTE + 1 {
            after
                .append(
                    a.id,
                    row(
                        &format!("new-{i}"),
                        100_020,
                        Role::Assistant,
                        Delivery::Accepted,
                    ),
                )
                .unwrap();
        }
        let mut markers = ObservedUnread::default();
        observe(&mut markers, &before, &after, &a, &credentials, true);
        let pin = markers.read_pin(&after, &credentials, a.id).unwrap();
        assert_eq!(pin.summary().count, MAX_ROWS_PER_ROUTE);
        assert!(pin.summary().limit_reached);
        let mut later = after.clone();
        later
            .append(
                a.id,
                row("new-over-cap", 100_040, Role::Assistant, Delivery::Accepted),
            )
            .unwrap();
        observe(&mut markers, &after, &later, &a, &credentials, true);
        assert!(!markers.mark_read(&later, &credentials, &pin));
        let latest = markers.read_pin(&later, &credentials, a.id).unwrap();
        assert!(latest.summary().limit_reached);
        assert!(markers.mark_read(&later, &credentials, &latest));
        assert!(markers.summary(&after, &credentials, a.id).is_none());
    }
}
