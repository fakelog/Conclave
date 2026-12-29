//! Session-only markers for exact new direct Dot assistant observations.
//! Never a remote read receipt, historical backfill, or background watcher.
use crate::{
    Account, Credentials, Delivery, Id, Message, Provider, Role, Snapshot, active_route::RouteUse,
};
use std::{
    cell::OnceCell,
    collections::{BTreeMap, BTreeSet},
};

const MAX_ROUTES: usize = 512;
const MAX_ROWS_PER_ROUTE: usize = 256;

fn visible_assistant(deleted: impl Fn(&str) -> bool, room: Option<&str>, row: &Message) -> bool {
    row.role == Role::Assistant
        && row.member.is_none()
        && row.delivery == Delivery::Accepted
        && row
            .remote_id
            .as_deref()
            .is_some_and(|remote| crate::dot::valid_id(remote) && !deleted(remote))
        && room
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
    // Lazily reuse one exact deletion projection from each immutable snapshot.
    // Compare freshness/known IDs before the verified-row hash, particularly
    // for a live merge that repeats an already retained full transcript.
    let before_deleted = OnceCell::new();
    let after_deleted = OnceCell::new();
    let room = account.remote_room.as_deref();
    after
        .messages(id)
        .iter()
        .filter(|m| {
            m.created_at_ms >= started_ms
                && m.created_at_ms <= now_ms
                && now_ms.saturating_sub(m.created_at_ms) <= 60_000
                && !known_local.contains(&m.id)
                && m.remote_id.as_deref().is_some_and(|remote| {
                    !known_remote.contains(remote)
                        && !before_deleted
                            .get_or_init(|| before.dot_direct_deletion_index(id))
                            .contains(remote)
                })
                && visible_assistant(
                    |remote| {
                        after_deleted
                            .get_or_init(|| after.dot_direct_deletion_index(id))
                            .contains(remote)
                    },
                    room,
                    m,
                )
        })
        .map(|m| m.id)
        .collect()
}

/// Exact fresh Assistant suffix for the local Jump latest badge. The caller
/// must supply an already verified live observation and the instant the
/// current exact viewport was first measured away from its tail. This is
/// not a generic history-diff primitive or a read receipt.
pub fn fresh_live_dot_tail_ids(
    before: &Snapshot,
    after: &Snapshot,
    id: Id,
    started_ms: u64,
    away_since_ms: u64,
    now_ms: u64,
) -> Vec<Id> {
    let old = before.messages(id);
    let new = after.messages(id);
    let Some(lower) = started_ms.max(away_since_ms).checked_add(1) else {
        return vec![];
    };
    // Do not infer an append from a change in length, a partial suffix,
    // or a previously empty/unmeasured conversation.
    if started_ms == 0
        || away_since_ms == 0
        || lower > now_ms
        || old.is_empty()
        || new.len() <= old.len()
        || new.len() - old.len() > MAX_ROWS_PER_ROUTE
        || !old.iter().zip(new).all(|(a, b)| {
            a.id == b.id && a.remote_id == b.remote_id && a.role == b.role && a.member == b.member
        })
    {
        return vec![];
    }
    let Ok(route) = before.active_account(id, RouteUse::Direct) else {
        return vec![];
    };
    let account = route.account();
    if after.active_account_for(account, RouteUse::Direct).is_err()
        || before.account_lifecycle_revision(id).ok() != after.account_lifecycle_revision(id).ok()
        || [before, after].iter().any(|state| {
            state
                .accounts
                .iter()
                .any(|other| crate::room_dispatch_fence::dot_alias(account, other))
        })
    {
        return vec![];
    }
    // Even a malformed duplicate introduced wholly within the new suffix
    // must not become two locally counted messages.
    let mut local = BTreeSet::new();
    let mut remote = BTreeSet::new();
    if new.iter().any(|row| {
        !local.insert(row.id) || row.remote_id.as_deref().is_some_and(|r| !remote.insert(r))
    }) {
        return vec![];
    }
    let fresh = fresh_live_dot_message_ids(before, after, id, lower, now_ms);
    // Reject the entire delta if any suffix row is unidentified, old,
    // unverified, deleted or otherwise ineligible. Never count a mixed
    // historical catch-up as fresh append.
    if fresh.len() == new.len() - old.len()
        && fresh
            .iter()
            .copied()
            .eq(new[old.len()..].iter().map(|row| row.id))
    {
        fresh
    } else {
        vec![]
    }
}

/// Prune previously tracked exact local/remote pairs; never add records.
pub fn retain_live_dot_tail_rows(state: &Snapshot, id: Id, rows: &mut BTreeMap<Id, String>) {
    if rows.is_empty() {
        return;
    }
    let room = state
        .account(id)
        .ok()
        .and_then(|a| a.remote_room.as_deref());
    let deleted = state.dot_direct_deletion_index(id);
    let visible: BTreeSet<_> = state
        .messages(id)
        .iter()
        .filter_map(|row| {
            let remote = rows.get(&row.id)?;
            (row.remote_id.as_ref() == Some(remote)
                && visible_assistant(|remote| deleted.contains(remote), room, row))
            .then_some(row.id)
        })
        .collect();
    rows.retain(|id, _| visible.contains(id));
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
        let deleted = OnceCell::new();
        let room = state
            .account(self.account.id)
            .ok()
            .and_then(|a| a.remote_room.as_deref());
        state
            .messages(self.account.id)
            .iter()
            .filter_map(|row| {
                let expected = self.rows.get(&row.id)?;
                (row.remote_id.as_ref() == Some(expected)
                    && visible_assistant(
                        |remote| {
                            if self.rows.len() <= 1 {
                                // One marker cannot amortize building a set.
                                state
                                    .dot_message_deleted_at(self.account.id, remote)
                                    .is_some()
                            } else {
                                deleted
                                    .get_or_init(|| {
                                        state.dot_direct_deletion_index(self.account.id)
                                    })
                                    .contains(remote)
                            }
                        },
                        room,
                        row,
                    ))
                .then(|| (row.id, expected.clone()))
            })
            .collect()
    }
}
impl ObservedUnread {
    /// Retire only the exact local route; unrelated markers stay intact.
    pub fn forget(&mut self, id: Id) {
        self.routes.remove(&id);
    }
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

    // Exact previous linear predicates retained only as a differential test oracle.
    fn legacy_visible_assistant(state: &Snapshot, account: Id, row: &Message) -> bool {
        row.role == Role::Assistant
            && row.member.is_none()
            && row.delivery == Delivery::Accepted
            && row.remote_id.as_deref().is_some_and(|remote| {
                crate::dot::valid_id(remote)
                    && state.dot_message_deleted_at(account, remote).is_none()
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

    fn legacy_fresh_live_dot_message_ids(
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
                legacy_visible_assistant(after, id, m)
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

    fn legacy_visible_rows(route: &RouteMarkers, state: &Snapshot) -> BTreeMap<Id, String> {
        state
            .messages(route.account.id)
            .iter()
            .filter_map(|row| {
                let expected = route.rows.get(&row.id)?;
                (row.remote_id.as_ref() == Some(expected)
                    && legacy_visible_assistant(state, route.account.id, row))
                .then(|| (row.id, expected.clone()))
            })
            .collect()
    }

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
    fn insert_deletion(state: &mut Snapshot, a: &Account, remote: &str) {
        let tombstone = crate::dot_tombstone::RemoteTombstone::from_wire(
            a,
            &serde_json::json!({
                "id":remote,"room_id":a.remote_room,"deleted_at":"2026-01-01T00:00:00Z"
            }),
        )
        .unwrap()
        .unwrap();
        state.dot_tombstones.insert(a, tombstone).unwrap();
    }

    #[test]
    fn fresh_tail_is_exact_bounded_and_rejects_mixed_or_ambiguous_deltas() {
        let (mut before, a, _) = fixture();
        let id = a.id;
        before
            .append(id, row("old", 99_900, Role::Assistant, Delivery::Accepted))
            .unwrap();
        let mut after = before.clone();
        let first = row("new-a", 100_020, Role::Assistant, Delivery::Accepted);
        let second = row("new-b", 100_030, Role::Assistant, Delivery::Accepted);
        after.append(id, first.clone()).unwrap();
        after.append(id, second.clone()).unwrap();
        let check = |before: &Snapshot, after: &Snapshot| {
            fresh_live_dot_tail_ids(before, after, id, 100_000, 100_010, 100_100)
        };
        let expected = vec![first.id, second.id];
        assert_eq!(check(&before, &after), expected);
        assert!(check(&after, &after).is_empty());
        assert!(check(&Snapshot::default(), &after).is_empty());

        // Text edits neither create messages nor invalidate real independent
        // new identities. The historical record must remain in its place.
        let mut edited = before.clone();
        edited.conversations.get_mut(&id).unwrap().messages[0].text = "updated".into();
        assert!(check(&before, &edited).is_empty());
        edited.append(id, first.clone()).unwrap();
        edited.append(id, second.clone()).unwrap();
        assert_eq!(check(&before, &edited), expected);

        for bad in [
            row("same-away-ms", 100_010, Role::Assistant, Delivery::Accepted),
            row("old-history", 99_999, Role::Assistant, Delivery::Accepted),
            row("undated", 0, Role::Assistant, Delivery::Accepted),
            row("user", 100_035, Role::User, Delivery::Accepted),
            row("future", 100_101, Role::Assistant, Delivery::Accepted),
        ] {
            let mut mixed = after.clone();
            mixed.append(id, bad).unwrap();
            assert!(check(&before, &mixed).is_empty());
        }
        let mut prepended = after.clone();
        prepended
            .conversations
            .get_mut(&id)
            .unwrap()
            .messages
            .swap(0, 1);
        assert!(check(&before, &prepended).is_empty());
        let mut reordered = before.clone();
        reordered
            .append(
                id,
                row("other-old", 99_950, Role::Assistant, Delivery::Accepted),
            )
            .unwrap();
        let mut reordered_after = reordered.clone();
        reordered_after.append(id, first.clone()).unwrap();
        reordered_after
            .conversations
            .get_mut(&id)
            .unwrap()
            .messages
            .swap(0, 1);
        assert!(check(&reordered, &reordered_after).is_empty());

        for duplicate in [
            first.clone(),
            row("new-a", 100_040, Role::Assistant, Delivery::Accepted),
        ] {
            let mut malformed = after.clone();
            malformed
                .conversations
                .get_mut(&id)
                .unwrap()
                .messages
                .push(duplicate);
            assert!(check(&before, &malformed).is_empty());
        }
        let mut deleted = after.clone();
        insert_deletion(&mut deleted, &a, "new-b");
        assert!(check(&before, &deleted).is_empty());
        let mut replaced = after.clone();
        replaced.conversations.get_mut(&id).unwrap().messages[0].remote_id =
            Some("other-old-id".into());
        assert!(check(&before, &replaced).is_empty());

        let mut alias = after.clone();
        let mut other =
            Account::new("alias", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        other.remote_profile = a.remote_profile.clone();
        other.remote_room = Some("different-room".into());
        alias.add_account(other).unwrap();
        assert!(check(&before, &alias).is_empty());
        let mut too_many = before.clone();
        for n in 0..=MAX_ROWS_PER_ROUTE {
            too_many
                .append(
                    id,
                    row(
                        &format!("many-{n}"),
                        100_050,
                        Role::Assistant,
                        Delivery::Accepted,
                    ),
                )
                .unwrap();
        }
        assert!(check(&before, &too_many).is_empty());
        too_many.conversations.get_mut(&id).unwrap().messages.pop();
        assert_eq!(check(&before, &too_many).len(), MAX_ROWS_PER_ROUTE);
        assert!(
            fresh_live_dot_tail_ids(&before, &after, id, 100_000, u64::MAX, 100_100).is_empty()
        );
    }

    #[test]
    fn indexed_observation_matches_linear_oracle_with_mixed_exact_scope_evidence() {
        let (mut before, a, credentials) = fixture();
        let known = row("known", 99_999, Role::Assistant, Delivery::Accepted);
        before.append(a.id, known.clone()).unwrap();
        let mut after = before.clone();
        // Evaluate independent tombstone sets; a deleted identity on either
        // snapshot must exclude a fresh observation. Other route scopes don't.
        insert_deletion(&mut before, &a, "before-deleted");
        insert_deletion(&mut after, &a, "after-deleted");
        let mut other_route = a.clone();
        other_route.remote_room = Some("old-room".into());
        insert_deletion(&mut after, &other_route, "fresh");
        let fresh = row("fresh", 100_020, Role::Assistant, Delivery::Accepted);
        let at_start = row("at-start", 100_000, Role::Assistant, Delivery::Accepted);
        let at_end = row("at-end", 100_100, Role::Assistant, Delivery::Accepted);
        let expected = vec![fresh.id, at_start.id, at_end.id];
        let mut unproven = row("unproven", 100_020, Role::Assistant, Delivery::Accepted);
        unproven.dot_observation = None;
        let mut wrong_room = row("wrong-room", 100_020, Role::Assistant, Delivery::Accepted);
        crate::dot_observation::record_verified_created_at(
            &mut wrong_room,
            "other-room",
            100_020_000_000,
        )
        .unwrap();
        let mut wrong_member = row("wrong-member", 100_020, Role::Assistant, Delivery::Accepted);
        wrong_member.member = Some(a.id);
        let mut elicitation = row("elicitation", 100_020, Role::Assistant, Delivery::Accepted);
        elicitation.dot_observation.as_mut().unwrap().elicitation =
            Some(crate::dot_elicitation::PassiveElicitation::Cleared);
        let mut missing_remote = row(
            "missing-remote",
            100_020,
            Role::Assistant,
            Delivery::Accepted,
        );
        missing_remote.remote_id = None;
        let mut invalid_remote = row(
            "valid-before-edit",
            100_020,
            Role::Assistant,
            Delivery::Accepted,
        );
        invalid_remote.remote_id = Some("invalid remote".into());
        let mut changed_date = row("changed-date", 100_020, Role::Assistant, Delivery::Accepted);
        changed_date.created_at_ms += 1;
        let mut reused_local = row("edited-local", 100_020, Role::Assistant, Delivery::Accepted);
        reused_local.id = known.id;
        // Include intentionally malformed rows to compare the exact local
        // predicate, not to make such a snapshot persistable.
        after.conversations.get_mut(&a.id).unwrap().messages = vec![
            reused_local,
            fresh,
            row("known", 100_020, Role::Assistant, Delivery::Accepted),
            row(
                "before-deleted",
                100_020,
                Role::Assistant,
                Delivery::Accepted,
            ),
            row(
                "after-deleted",
                100_020,
                Role::Assistant,
                Delivery::Accepted,
            ),
            row("old", 99_999, Role::Assistant, Delivery::Accepted),
            row("future", 100_101, Role::Assistant, Delivery::Accepted),
            row("user", 100_020, Role::User, Delivery::Accepted),
            row("failed", 100_020, Role::Assistant, Delivery::Failed),
            row("zero", 0, Role::Assistant, Delivery::Accepted),
            unproven,
            wrong_room,
            wrong_member,
            elicitation,
            missing_remote,
            invalid_remote,
            changed_date,
            at_start,
            at_end,
        ];
        for (start, now) in [
            (100_000, 100_100),
            (0, 100_100),
            (100_101, 100_100),
            (1, 100_100),
            (100_020, 100_020),
        ] {
            let result = fresh_live_dot_message_ids(&before, &after, a.id, start, now);
            assert_eq!(
                result,
                legacy_fresh_live_dot_message_ids(&before, &after, a.id, start, now)
            );
        }
        assert_eq!(
            fresh_live_dot_message_ids(&before, &after, a.id, 100_000, 100_100),
            expected
        );
        before.local_settings.dot_live_notifications = true;
        assert!(crate::local_settings::fresh_live_dot_reply(
            &before, &after, a.id, 100_000, 100_100
        ));
        let mut markers = ObservedUnread::default();
        observe(&mut markers, &before, &after, &a, &credentials, true);
        assert_eq!(
            markers.summary(&after, &credentials, a.id).unwrap().count,
            expected.len()
        );
        // A deliberately overinclusive row map independently verifies the
        // read-pin projection against the predecessor's visible-row oracle.
        let route = RouteMarkers {
            account: a.clone(),
            generation: credentials.generation(a.id).unwrap(),
            revision: Id::new_v4(),
            rows: after
                .messages(a.id)
                .iter()
                .filter_map(|m| Some((m.id, m.remote_id.clone()?)))
                .collect(),
            limit_reached: false,
        };
        assert_eq!(
            route.visible_rows(&after),
            legacy_visible_rows(&route, &after)
        );
        assert!(
            !route
                .visible_rows(&after)
                .values()
                .any(|v| v == "after-deleted")
        );
        assert!(route.visible_rows(&after).values().any(|v| v == "fresh"));
        let mut changed_route = after.clone();
        changed_route.account_mut(a.id).unwrap().remote_room = Some("different-room".into());
        assert_eq!(
            fresh_live_dot_message_ids(&before, &changed_route, a.id, 100_000, 100_100),
            legacy_fresh_live_dot_message_ids(&before, &changed_route, a.id, 100_000, 100_100)
        );
        assert_eq!(
            route.visible_rows(&changed_route),
            legacy_visible_rows(&route, &changed_route)
        );
        let mut grouped = before.clone();
        grouped
            .create_owned_room("new owner", vec![a.id], RoomMode::Manual)
            .unwrap();
        assert_eq!(
            fresh_live_dot_message_ids(&grouped, &after, a.id, 100_000, 100_100),
            legacy_fresh_live_dot_message_ids(&grouped, &after, a.id, 100_000, 100_100)
        );
    }

    #[test]
    #[ignore = "explicit synthetic timing fixture; not a CI performance assertion"]
    fn benchmark_indexed_observation_against_linear_oracle() {
        use std::{hint::black_box, time::Instant};
        let (mut state, a, credentials) = fixture();
        state.conversations.insert(
            a.id,
            crate::Conversation {
                account: a.id,
                messages: (0..10_000)
                    .map(|i| {
                        row(
                            &format!("existing-{i}"),
                            100_020,
                            Role::Assistant,
                            Delivery::Accepted,
                        )
                    })
                    .collect(),
            },
        );
        for i in 0..4096 {
            insert_deletion(&mut state, &a, &format!("deleted-other-{i}"));
        }
        state.validate().unwrap();
        let mut route = RouteMarkers {
            account: a.clone(),
            generation: credentials.generation(a.id).unwrap(),
            revision: Id::new_v4(),
            rows: state
                .messages(a.id)
                .iter()
                .take(MAX_ROWS_PER_ROUTE)
                .map(|m| (m.id, m.remote_id.clone().unwrap()))
                .collect(),
            limit_reached: false,
        };
        let old_fresh = || {
            legacy_fresh_live_dot_message_ids(
                black_box(&state),
                black_box(&state),
                a.id,
                100_000,
                100_100,
            )
        };
        let new_fresh = || {
            fresh_live_dot_message_ids(black_box(&state), black_box(&state), a.id, 100_000, 100_100)
        };
        assert!(old_fresh().is_empty());
        assert_eq!(old_fresh(), new_fresh());
        assert_eq!(
            route.visible_rows(&state),
            legacy_visible_rows(&route, &state)
        );
        fn paired<T: PartialEq + std::fmt::Debug>(
            name: &str,
            old: impl Fn() -> T,
            new: impl Fn() -> T,
        ) {
            assert_eq!(old(), new()); // untimed warm-up
            let mut baseline = Vec::new();
            let mut indexed = Vec::new();
            for i in 0..7 {
                let run = |f: &dyn Fn() -> T| {
                    let start = Instant::now();
                    black_box(f());
                    start.elapsed().as_secs_f64() * 1000.0
                };
                if i % 2 == 0 {
                    baseline.push(run(&old));
                    indexed.push(run(&new));
                } else {
                    indexed.push(run(&new));
                    baseline.push(run(&old));
                }
            }
            baseline.sort_by(f64::total_cmp);
            indexed.sort_by(f64::total_cmp);
            eprintln!(
                "{name}: old {:.3} ms [{:.3}–{:.3}], index {:.3} ms [{:.3}–{:.3}]",
                baseline[3], baseline[0], baseline[6], indexed[3], indexed[0], indexed[6]
            );
        }
        paired(
            "freshness 10k existing, 4096 unrelated tombstones",
            old_fresh,
            new_fresh,
        );
        paired(
            "read projection 256 tracked, 10k history, 4096 unrelated tombstones",
            || legacy_visible_rows(black_box(&route), black_box(&state)),
            || black_box(&route).visible_rows(black_box(&state)),
        );
        // Common sparse badge on the same large transcript. The single-row
        // path should not pay for building an entire deletion set.
        route.rows.retain(|id, _| *id == state.messages(a.id)[0].id);
        paired(
            "read projection 1 tracked, 10k history, 4096 unrelated tombstones",
            || legacy_visible_rows(black_box(&route), black_box(&state)),
            || black_box(&route).visible_rows(black_box(&state)),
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
