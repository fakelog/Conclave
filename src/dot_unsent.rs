//! Durable local UNSENT text queue, distinct from the observed delivery journal.
//! Adapted from BotArk MIT shared/outbox.ts target/size/order model. No transport,
//! automatic dispatch, retry, hidden send or credential material on disk.
use crate::{
    Account, Credentials, Delivery, Error, Id, Message, Provider, Result, Role, Snapshot, Store,
    active_route::RouteUse,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_ITEMS: usize = 100;
pub const MAX_PER_ACCOUNT: usize = 50;
pub const MAX_TEXT_BYTES: usize = 32_000;
pub const MAX_TOTAL_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnsentItem {
    id: Id,
    target: Account,
    text: String,
    created_at_ms: u64,
    // Random identifier from in-memory Credentials (not a credential hash).
    // A restarted process necessarily assigns a different generation.
    credential_generation: Option<Id>,
    revision: Id,
    #[serde(default)]
    route_invalidated: bool,
}
impl UnsentItem {
    pub fn id(&self) -> Id {
        self.id
    }
    pub fn target(&self) -> &Account {
        &self.target
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn created_at_ms(&self) -> u64 {
        self.created_at_ms
    }
    /// Bounded painted-row identity for a local edit affordance.
    pub fn revision(&self) -> Id {
        self.revision
    }
    pub fn route_invalidated(&self) -> bool {
        self.route_invalidated
    }
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnsentQueue {
    items: Vec<UnsentItem>,
}
fn exact_dot(a: &Account) -> Result<()> {
    a.validate()?;
    if a.provider != Provider::Dot
        || !a
            .remote_profile
            .as_deref()
            .is_some_and(crate::dot::valid_id)
        || !a.remote_room.as_deref().is_some_and(crate::dot::valid_id)
    {
        return Err(Error::Invalid("exact direct Dot profile and room"));
    }
    Ok(())
}
fn valid_text(text: &str) -> Result<()> {
    if text.trim().is_empty() || text.contains('\0') {
        return Err(Error::Invalid("queued text"));
    }
    if text.len() > MAX_TEXT_BYTES {
        return Err(Error::Limit);
    }
    Ok(())
}
impl UnsentQueue {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    pub fn items(&self) -> &[UnsentItem] {
        &self.items
    }
    fn validate_items(&self) -> Result<BTreeSet<Id>> {
        if self.items.len() > MAX_ITEMS {
            return Err(Error::Limit);
        }
        let mut ids = BTreeSet::new();
        let mut counts = BTreeMap::<Id, usize>::new();
        let mut total = 0usize;
        for item in &self.items {
            exact_dot(&item.target)?;
            valid_text(&item.text)?;
            if item.id.is_nil()
                || item.revision.is_nil()
                || item.created_at_ms == 0
                || item.credential_generation.is_some_and(|g| g.is_nil())
                || !ids.insert(item.id)
            {
                return Err(Error::Conflict);
            }
            total = total.checked_add(item.text.len()).ok_or(Error::Limit)?;
            let n = counts.entry(item.target.id).or_default();
            *n += 1;
            if *n > MAX_PER_ACCOUNT || total > MAX_TOTAL_BYTES {
                return Err(Error::Limit);
            }
        }
        Ok(ids)
    }
    pub(crate) fn validate_for_snapshot(&self, state: &Snapshot) -> Result<()> {
        let ids = self.validate_items()?;
        for item in &self.items {
            if state.account(item.target.id).is_err()
                || (!item.route_invalidated
                    && state
                        .active_account_for(&item.target, RouteUse::Direct)
                        .is_err())
            {
                return Err(Error::Conflict);
            }
        }
        // A queue ID can never coexist with a claimed transcript row.
        for m in state
            .conversations
            .values()
            .chain(state.saved_sessions.values())
            .flat_map(|c| &c.messages)
            .chain(state.rooms.iter().flat_map(|r| &r.messages))
        {
            if ids.contains(&m.id) {
                return Err(Error::Conflict);
            }
        }
        Ok(())
    }
    /// Ordinary workspace writes may preserve the exact ordered queue or
    /// irreversibly invalidate a target as part of a real route/owner change.
    /// All other mutations require a dedicated, exact-prior queue transaction.
    pub(crate) fn require_ordinary_successor(&self, next: &Snapshot) -> Result<()> {
        self.validate_items()?;
        let items = &next.dot_unsent.items;
        if self.items.len() != items.len() {
            return Err(Error::Conflict);
        }
        for (old, new) in self.items.iter().zip(items) {
            if old == new {
                continue;
            }
            if old.route_invalidated
                || !new.route_invalidated
                || old.id != new.id
                || old.target != new.target
                || old.text != new.text
                || old.created_at_ms != new.created_at_ms
                || old.credential_generation != new.credential_generation
                || old.revision == new.revision
                || next
                    .active_account_for(&old.target, RouteUse::Direct)
                    .is_ok()
            {
                return Err(Error::Conflict);
            }
        }
        Ok(())
    }
    fn revise_account(&mut self, account: Id) {
        for item in &mut self.items {
            if item.target.id == account {
                item.revision = Id::new_v4();
            }
        }
    }
    /// Route/membership invalidation is irreversible even if the original
    /// route later returns. The unsent text remains available for local copy
    /// and explicit cancellation, not dispatch.
    fn invalidate(&mut self, item_ids: &BTreeSet<Id>) {
        for item in &mut self.items {
            if item_ids.contains(&item.id) && !item.route_invalidated {
                item.route_invalidated = true;
                item.revision = Id::new_v4();
            }
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueueMove {
    Up,
    Down,
}
/// An ephemeral exact review of the first item for one local account. It is
/// never persisted; a changed head, order, route or credential rejects it.
pub struct QueueReview {
    item: UnsentItem,
    generation: Id,
    approval_sha256: String,
}
impl QueueReview {
    pub fn item(&self) -> &UnsentItem {
        &self.item
    }
    pub fn approval_sha256(&self) -> &str {
        &self.approval_sha256
    }
    pub fn requires_credential_reauthorization(&self) -> bool {
        self.item.credential_generation != Some(self.generation)
    }
}
/// Local, session-only edit of one exact unsent row. This is not a send
/// review or a credential authorization, and cannot retarget a row.
pub struct UnsentEditReview {
    item: UnsentItem,
    store: Id,
}
impl UnsentEditReview {
    pub fn item(&self) -> &UnsentItem {
        &self.item
    }
    /// Pure in-memory check for display; Save also checks the Store identity
    /// and complete durable prior snapshot.
    pub fn matches_current(&self, state: &Snapshot) -> bool {
        state
            .active_account_for(&self.item.target, RouteUse::Direct)
            .is_ok()
            && !self.item.route_invalidated
            && state
                .dot_unsent
                .items
                .iter()
                .filter(|i| i.id == self.item.id)
                .eq(std::iter::once(&self.item))
    }
}
/// Single durable handoff to caller's existing transport worker. The queue
/// item is already gone and its same local UUID is Sending in the transcript.
pub struct QueueClaim {
    target: Account,
    message: Message,
    generation: Id,
}
impl QueueClaim {
    pub fn target(&self) -> &Account {
        &self.target
    }
    pub fn message_id(&self) -> Id {
        self.message.id
    }
    /// Exact immutable claimed row for the shared Direct text completion.
    pub fn message(&self) -> &Message {
        &self.message
    }
    pub fn matches_credential(&self, credentials: &Credentials) -> bool {
        credentials.generation(self.target.id) == Some(self.generation)
    }
}
impl Snapshot {
    /// Call on the staged snapshot immediately after any actual account
    /// route or ownership mutation, before Store::save. Never re-enable an
    /// invalidated item even if the same account metadata is later restored.
    pub fn reconcile_unsent_routes(&mut self) {
        let invalid = self
            .dot_unsent
            .items
            .iter()
            .filter(|item| {
                self.active_account_for(&item.target, RouteUse::Direct)
                    .is_err()
            })
            .map(|item| item.id)
            .collect::<BTreeSet<_>>();
        self.dot_unsent.invalidate(&invalid);
    }
    /// Capture a fresh review only for the first item of this account. A
    /// stale head is never silently skipped in favor of another item.
    pub fn preview_dot_unsent(
        &self,
        account: Id,
        credentials: &Credentials,
    ) -> Result<QueueReview> {
        let current = self.active_account(account, RouteUse::Direct)?.account();
        exact_dot(current)?;
        let generation = credentials
            .generation(account)
            .ok_or(Error::MissingCredential)?;
        let item = self
            .dot_unsent
            .items
            .iter()
            .find(|i| i.target.id == account)
            .ok_or(Error::NotFound)?;
        if item.route_invalidated || item.target != *current {
            return Err(Error::Conflict);
        }
        let bytes = serde_json::to_vec(&("conclave.dot-unsent-review.v1", item, generation))
            .map_err(|_| Error::Local)?;
        let approval_sha256 = ring::digest::digest(&ring::digest::SHA256, &bytes)
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        Ok(QueueReview {
            item: item.clone(),
            generation,
            approval_sha256,
        })
    }
}
impl Store {
    pub fn enqueue_dot_unsent(
        &self,
        state: &mut Snapshot,
        account: Id,
        credentials: &Credentials,
        text: String,
    ) -> Result<Id> {
        let target = state
            .active_account(account, RouteUse::Direct)?
            .account()
            .clone();
        exact_dot(&target)?;
        valid_text(&text)?;
        let mut next = state.clone();
        // Validate prior bounds before allocating another item.
        next.dot_unsent.validate_for_snapshot(&next)?;
        let id = Id::new_v4();
        next.dot_unsent.items.push(UnsentItem {
            id,
            target,
            text,
            created_at_ms: crate::now_ms().max(1),
            credential_generation: credentials.generation(account),
            revision: Id::new_v4(),
            route_invalidated: false,
        });
        next.dot_unsent.revise_account(account);
        self.save_unsent_exact(state, &next, true)?;
        *state = next;
        Ok(id)
    }
    pub fn move_dot_unsent(
        &self,
        state: &mut Snapshot,
        account: Id,
        id: Id,
        direction: QueueMove,
    ) -> Result<()> {
        let mut next = state.clone();
        let indices = next
            .dot_unsent
            .items
            .iter()
            .enumerate()
            .filter(|(_, i)| i.target.id == account)
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        let pos = indices
            .iter()
            .position(|ix| next.dot_unsent.items[*ix].id == id)
            .ok_or(Error::NotFound)?;
        let other = match direction {
            QueueMove::Up => pos.checked_sub(1),
            QueueMove::Down => pos.checked_add(1).filter(|n| *n < indices.len()),
        }
        .ok_or(Error::Conflict)?;
        next.dot_unsent.items.swap(indices[pos], indices[other]);
        next.dot_unsent.revise_account(account);
        self.save_unsent_exact(state, &next, false)?;
        *state = next;
        Ok(())
    }
    /// Prepare a local text edit of the exact current unsent row. Claimed
    /// rows and irreversibly invalidated targets have no edit capability.
    pub fn prepare_dot_unsent_edit(
        &self,
        state: &Snapshot,
        account: Id,
        id: Id,
    ) -> Result<UnsentEditReview> {
        let store = self.unsent_edit_store_identity()?;
        let current = state.active_account(account, RouteUse::Direct)?.account();
        exact_dot(current)?;
        let item = state
            .dot_unsent
            .items
            .iter()
            .find(|i| i.id == id && i.target.id == account)
            .ok_or(Error::NotFound)?;
        let review = UnsentEditReview {
            item: item.clone(),
            store,
        };
        if !review.matches_current(state) || item.target != *current {
            return Err(Error::Conflict);
        }
        Ok(review)
    }

    /// Explicit Save of the edited literal, not dispatch. Preserve the row's
    /// identity, order, target, original creation time and credential pin.
    /// Every same-account revision changes on an actual edit, just as for
    /// reorder/remove, invalidating outstanding Send Next reviews.
    pub fn confirm_dot_unsent_edit(
        &self,
        state: &mut Snapshot,
        review: UnsentEditReview,
        text: String,
    ) -> Result<()> {
        if review.store != self.unsent_edit_store_identity()? || !review.matches_current(state) {
            return Err(Error::Conflict);
        }
        valid_text(&text)?;
        let mut next = state.clone();
        if text != review.item.text {
            let row = next
                .dot_unsent
                .items
                .iter_mut()
                .find(|i| i.id == review.item.id)
                .ok_or(Error::Conflict)?;
            row.text = text;
            next.dot_unsent.revise_account(review.item.target.id);
        }
        self.save_unsent_exact(state, &next, false)?;
        *state = next;
        Ok(())
    }
    /// Explicit local cancellation, including invalidated entries. Not a
    /// remote cancellation or a modification to any delivery evidence.
    pub fn cancel_dot_unsent(
        &self,
        state: &mut Snapshot,
        account: Id,
        id: Id,
        confirmed: bool,
    ) -> Result<()> {
        if !confirmed {
            return Err(Error::Conflict);
        }
        let mut next = state.clone();
        let ix = next
            .dot_unsent
            .items
            .iter()
            .position(|i| i.id == id && i.target.id == account)
            .ok_or(Error::NotFound)?;
        next.dot_unsent.items.remove(ix);
        next.dot_unsent.revise_account(account);
        self.save_unsent_exact(state, &next, false)?;
        *state = next;
        Ok(())
    }
    /// Explicit user approval of the fresh review is required, including
    /// after restart/rekey. No provider access here. Persist removal and the
    /// Sending journal row atomically before returning a dispatch handoff.
    pub fn claim_dot_unsent(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        review: &QueueReview,
        approved_sha256: &str,
        busy: bool,
    ) -> Result<QueueClaim> {
        let account = review.item.target.id;
        let target = state
            .active_account_for(&review.item.target, RouteUse::Direct)?
            .account();
        // The supplied busy flag includes live caller leases (including
        // aliases). Also reject durable claims on exact account or any remote
        // profile/room alias, including saved conversations/native/schedules.
        if busy
            || state
                .accounts
                .iter()
                .filter(|other| {
                    other.id == account || crate::room_dispatch_fence::dot_alias(target, other)
                })
                .any(|other| crate::room_dispatch_fence::pending_account(state, other.id))
        {
            return Err(Error::Conflict);
        }
        if approved_sha256 != review.approval_sha256 {
            return Err(Error::Conflict);
        }
        let current = state.preview_dot_unsent(account, credentials)?;
        if current.approval_sha256 != review.approval_sha256
            || current.item != review.item
            || current.generation != review.generation
        {
            return Err(Error::Conflict);
        }
        let mut next = state.clone();
        let ix = next
            .dot_unsent
            .items
            .iter()
            .position(|i| i.id == current.item.id && i.target.id == account)
            .ok_or(Error::Conflict)?;
        let item = next.dot_unsent.items.remove(ix);
        next.dot_unsent.revise_account(account);
        let mut message = Message::new(Role::User, item.text, None, Delivery::Sending)?;
        message.id = item.id;
        next.append(account, message.clone())?;
        self.save_unsent_exact(state, &next, false)?;
        *state = next;
        Ok(QueueClaim {
            target: item.target,
            message,
            generation: current.generation,
        })
    }

    /// Consume the exact claim associated with the already-issued request.
    /// A successful acknowledgement requires a valid unique remote message
    /// ID, the same route and credential generation, and the exact original
    /// Sending row. Anything ambiguous becomes Unknown. Never enqueue again.
    pub fn finish_dot_unsent_claim(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        claim: QueueClaim,
        result: Result<crate::SendOutcome>,
    ) -> Result<Delivery> {
        let account = claim.target.id;
        state.active_account_for(&claim.target, RouteUse::Direct)?;
        if claim.message.delivery != Delivery::Sending
            || !state
                .messages(account)
                .iter()
                .any(|row| row == &claim.message)
        {
            return Err(Error::Conflict);
        }
        let remote = match result {
            Ok(crate::SendOutcome::Accepted {
                remote_id: Some(remote),
            }) if claim.matches_credential(credentials)
                && crate::dot::valid_id(&remote)
                && !state
                    .messages(account)
                    .iter()
                    .any(|m| m.remote_id.as_deref() == Some(remote.as_str())) =>
            {
                Some(remote)
            }
            _ => None,
        };
        let delivery = if remote.is_some() {
            Delivery::Accepted
        } else {
            Delivery::Unknown
        };
        let mut next = state.clone();
        next.transition(account, claim.message.id, delivery)?;
        if let Some(remote) = remote {
            next.conversations
                .get_mut(&account)
                .and_then(|c| c.messages.iter_mut().find(|m| m.id == claim.message.id))
                .ok_or(Error::Conflict)?
                .remote_id = Some(remote);
        }
        self.save_unsent_exact(state, &next, false)?;
        *state = next;
        Ok(delivery)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (Snapshot, Credentials, Id, Id) {
        let mut state = Snapshot::default();
        let mut credentials = Credentials::default();
        let mut ids = vec![];
        for suffix in ["one", "two"] {
            let mut a =
                Account::new(suffix, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("profile-{suffix}"));
            a.remote_room = Some(format!("room-{suffix}"));
            credentials
                .set(a.id, format!("SYNTHETIC_SECRET_{suffix}"))
                .unwrap();
            ids.push(a.id);
            state.add_account(a).unwrap();
        }
        (state, credentials, ids[0], ids[1])
    }
    fn items(s: &Snapshot, account: Id) -> Vec<Id> {
        s.dot_unsent
            .items()
            .iter()
            .filter(|i| i.target().id == account)
            .map(UnsentItem::id)
            .collect()
    }
    #[test]
    fn durable_order_review_rekey_and_claim_once_after_restart() {
        let (mut state, mut credentials, a, b) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");
        let store = Store::new(path.clone()).lock().unwrap();
        store.save(&state).unwrap();
        let first = store
            .enqueue_dot_unsent(&mut state, a, &credentials, "first private text".into())
            .unwrap();
        let other = store
            .enqueue_dot_unsent(&mut state, b, &credentials, "other text".into())
            .unwrap();
        let second = store
            .enqueue_dot_unsent(&mut state, a, &credentials, "second private text".into())
            .unwrap();
        assert_eq!(items(&state, a), vec![first, second]);
        assert!(state.messages(a).is_empty());
        let review = state.preview_dot_unsent(a, &credentials).unwrap();
        assert!(!review.requires_credential_reauthorization());
        assert_eq!(review.item().id(), first);
        assert!(
            store
                .claim_dot_unsent(&mut state, &credentials, &review, "wrong", false)
                .is_err()
        );
        assert!(
            store
                .claim_dot_unsent(
                    &mut state,
                    &credentials,
                    &review,
                    review.approval_sha256(),
                    true
                )
                .is_err()
        );
        store
            .move_dot_unsent(&mut state, a, second, QueueMove::Up)
            .unwrap();
        assert_eq!(items(&state, a), vec![second, first]);
        store
            .move_dot_unsent(&mut state, a, first, QueueMove::Up)
            .unwrap();
        assert!(
            store
                .claim_dot_unsent(
                    &mut state,
                    &credentials,
                    &review,
                    review.approval_sha256(),
                    false
                )
                .is_err()
        );
        assert_eq!(items(&state, b), vec![other]);
        let fresh = state.preview_dot_unsent(a, &credentials).unwrap();
        let old_generation = credentials.generation(a).unwrap();
        credentials.set(a, "SYNTHETIC_SECRET_one".into()).unwrap();
        assert_eq!(credentials.generation(a), Some(old_generation));
        credentials.set(a, "changed".into()).unwrap();
        credentials.set(a, "SYNTHETIC_SECRET_one".into()).unwrap();
        assert_ne!(credentials.generation(a), Some(old_generation));
        assert!(
            store
                .claim_dot_unsent(
                    &mut state,
                    &credentials,
                    &fresh,
                    fresh.approval_sha256(),
                    false
                )
                .is_err()
        );
        let rekeyed = state.preview_dot_unsent(a, &credentials).unwrap();
        assert!(rekeyed.requires_credential_reauthorization());
        let persisted = std::fs::read_to_string(&path).unwrap();
        assert!(!persisted.contains("SYNTHETIC_SECRET"));
        let secret_hash = ring::digest::digest(&ring::digest::SHA256, b"SYNTHETIC_SECRET_one")
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        assert!(!persisted.contains(&secret_hash));
        drop(store);
        let store = Store::new(path.clone()).lock().unwrap();
        let mut state = store.load().unwrap();
        // No persisted credential proof, even same bytes after restart.
        let mut credentials = Credentials::default();
        credentials.set(a, "SYNTHETIC_SECRET_one".into()).unwrap();
        assert!(
            store
                .claim_dot_unsent(
                    &mut state,
                    &credentials,
                    &rekeyed,
                    rekeyed.approval_sha256(),
                    false
                )
                .is_err()
        );
        let review = state.preview_dot_unsent(a, &credentials).unwrap();
        assert!(review.requires_credential_reauthorization());
        let claim = store
            .claim_dot_unsent(
                &mut state,
                &credentials,
                &review,
                review.approval_sha256(),
                false,
            )
            .unwrap();
        assert_eq!(claim.message_id(), first);
        assert!(claim.matches_credential(&credentials));
        assert_eq!(claim.target().id, a);
        assert_eq!(items(&state, a), vec![second]);
        assert_eq!(state.messages(a)[0].delivery, Delivery::Sending);
        assert_eq!(state.messages(a)[0].id, first);
        assert_eq!(state.messages(a)[0].text, "first private text");
        assert!(
            store
                .claim_dot_unsent(
                    &mut state,
                    &credentials,
                    &review,
                    review.approval_sha256(),
                    false
                )
                .is_err()
        );
        drop(store);
        let store = Store::new(path).lock().unwrap();
        let mut recovered = store.load().unwrap();
        assert_eq!(recovered.messages(a)[0].delivery, Delivery::Unknown);
        assert_eq!(items(&recovered, a), vec![second]);
        assert!(
            store
                .claim_dot_unsent(
                    &mut recovered,
                    &credentials,
                    &review,
                    review.approval_sha256(),
                    false
                )
                .is_err()
        );
        assert!(
            store
                .cancel_dot_unsent(&mut recovered, a, second, false)
                .is_err()
        );
        store
            .cancel_dot_unsent(&mut recovered, a, second, true)
            .unwrap();
        assert_eq!(items(&recovered, b), vec![other]);
        assert!(items(&recovered, a).is_empty());
        assert_eq!(recovered.messages(a)[0].delivery, Delivery::Unknown);
    }
    #[test]
    fn owner_route_invalidation_persists_and_wrong_scope_cannot_claim() {
        let (mut state, credentials, a, b) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("state.json")).lock().unwrap();
        let old = store
            .enqueue_dot_unsent(&mut state, a, &credentials, "old DM".into())
            .unwrap();
        let review = state.preview_dot_unsent(a, &credentials).unwrap();
        let room = state
            .create_owned_room("group", vec![a, b], crate::RoomMode::Manual)
            .unwrap();
        store.save(&state).unwrap();
        assert!(state.dot_unsent.items()[0].route_invalidated());
        assert!(state.preview_dot_unsent(a, &credentials).is_err());
        assert!(
            store
                .enqueue_dot_unsent(&mut state, a, &credentials, "never queue grouped".into())
                .is_err()
        );
        assert!(
            store
                .claim_dot_unsent(
                    &mut state,
                    &credentials,
                    &review,
                    review.approval_sha256(),
                    false
                )
                .is_err()
        );
        state.remove_owned_member(room, a).unwrap();
        store.save(&state).unwrap();
        assert!(state.preview_dot_unsent(a, &credentials).is_err());
        store.cancel_dot_unsent(&mut state, a, old, true).unwrap();
        let old_route = store
            .enqueue_dot_unsent(&mut state, a, &credentials, "old route text".into())
            .unwrap();
        state.account_mut(a).unwrap().remote_room = Some("new-room".into());
        assert!(
            store.save(&state).is_err(),
            "unreconciled route change must fail closed"
        );
        state.reconcile_unsent_routes();
        store.save(&state).unwrap();
        let newer = store
            .enqueue_dot_unsent(&mut state, a, &credentials, "new route text".into())
            .unwrap();
        // Invalidated old entry must not poison newer exact route items.
        state.reconcile_unsent_routes();
        assert!(
            !state
                .dot_unsent
                .items()
                .iter()
                .find(|i| i.id() == newer)
                .unwrap()
                .route_invalidated()
        );
        store
            .cancel_dot_unsent(&mut state, a, old_route, true)
            .unwrap();
        let review = state.preview_dot_unsent(a, &credentials).unwrap();
        assert_eq!(review.item().id(), newer);
        assert!(store.cancel_dot_unsent(&mut state, b, newer, true).is_err());
        assert!(state.messages(a).is_empty());
    }
    #[test]
    fn local_limits_atomic_failures_and_native_claim_guard() {
        let (mut state, credentials, a, b) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");
        let store = Store::new(path.clone()).lock().unwrap();
        store.save(&state).unwrap();
        let before = std::fs::read(&path).unwrap();
        assert!(
            store
                .enqueue_dot_unsent(&mut state, a, &credentials, "x".repeat(MAX_TEXT_BYTES + 1))
                .is_err()
        );
        assert!(
            store
                .enqueue_dot_unsent(&mut state, a, &credentials, "".into())
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert!(
            Store::new(path.clone())
                .enqueue_dot_unsent(&mut state, a, &credentials, "unlocked".into())
                .is_err()
        );
        assert!(state.dot_unsent.is_empty());
        let id = store
            .enqueue_dot_unsent(&mut state, a, &credentials, "once".into())
            .unwrap();
        let review = state.preview_dot_unsent(a, &credentials).unwrap();
        let file = std::fs::read(&path).unwrap();
        assert!(
            Store::new(path.clone())
                .claim_dot_unsent(
                    &mut state,
                    &credentials,
                    &review,
                    review.approval_sha256(),
                    false
                )
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), file);
        assert_eq!(items(&state, a), vec![id]);
        assert!(state.messages(a).is_empty());
        let arow = state.account(a).unwrap().clone();
        state
            .native_journal
            .claim(
                &arow,
                "native-thread",
                crate::dot_native_journal::NativeMode::ExistingThread,
                "model",
                "medium",
                "fixture",
                10,
            )
            .unwrap();
        assert!(
            store
                .claim_dot_unsent(
                    &mut state,
                    &credentials,
                    &review,
                    review.approval_sha256(),
                    false
                )
                .is_err()
        );
        // Test count and byte bounds without disk writes or evictions.
        let mut test = state.clone();
        let template = test.dot_unsent.items[0].clone();
        for _ in 1..MAX_PER_ACCOUNT {
            let mut item = template.clone();
            item.id = Id::new_v4();
            test.dot_unsent.items.push(item);
        }
        test.dot_unsent.validate_for_snapshot(&test).unwrap();
        let mut over = template.clone();
        over.id = Id::new_v4();
        test.dot_unsent.items.push(over);
        assert!(test.dot_unsent.validate_for_snapshot(&test).is_err());
        test.dot_unsent.items.pop();
        let brow = test.account(b).unwrap().clone();
        for _ in 0..MAX_PER_ACCOUNT {
            let mut item = template.clone();
            item.id = Id::new_v4();
            item.target = brow.clone();
            test.dot_unsent.items.push(item);
        }
        test.dot_unsent.validate_for_snapshot(&test).unwrap();
        for item in &mut test.dot_unsent.items {
            item.text = "x".repeat(MAX_TEXT_BYTES);
        }
        assert!(test.dot_unsent.validate_for_snapshot(&test).is_err());
    }
    #[test]
    fn exact_claim_finish_accepted_unknown_and_duplicate_ack_reject() {
        use crate::SendOutcome;
        let (mut state, mut credentials, a, _) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        fn claim(
            store: &Store,
            state: &mut Snapshot,
            credentials: &Credentials,
            id: Id,
            text: &str,
        ) -> QueueClaim {
            store
                .enqueue_dot_unsent(state, id, credentials, text.into())
                .unwrap();
            let r = state.preview_dot_unsent(id, credentials).unwrap();
            store
                .claim_dot_unsent(state, credentials, &r, r.approval_sha256(), false)
                .unwrap()
        }
        fn duplicate(claim: &QueueClaim) -> QueueClaim {
            // Only this test can construct a duplicate callback capability.
            QueueClaim {
                target: claim.target.clone(),
                message: claim.message.clone(),
                generation: claim.generation,
            }
        }
        let first = claim(&store, &mut state, &credentials, a, "accepted once");
        let first_id = first.message_id();
        let ack = || {
            Ok(SendOutcome::Accepted {
                remote_id: Some("remote-fixture".into()),
            })
        };
        let bytes = std::fs::read(&path).unwrap();
        assert!(
            Store::new(path.clone())
                .finish_dot_unsent_claim(&mut state, &credentials, duplicate(&first), ack())
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert_eq!(state.messages(a)[0].delivery, Delivery::Sending);
        let repeated = duplicate(&first);
        assert_eq!(
            store
                .finish_dot_unsent_claim(&mut state, &credentials, first, ack())
                .unwrap(),
            Delivery::Accepted
        );
        assert_eq!(state.messages(a)[0].id, first_id);
        assert_eq!(
            state.messages(a)[0].remote_id.as_deref(),
            Some("remote-fixture")
        );
        let bytes = std::fs::read(&path).unwrap();
        assert!(
            store
                .finish_dot_unsent_claim(&mut state, &credentials, repeated, ack())
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        let second = claim(&store, &mut state, &credentials, a, "duplicate remote id");
        assert_eq!(
            store
                .finish_dot_unsent_claim(&mut state, &credentials, second, ack())
                .unwrap(),
            Delivery::Unknown
        );
        assert!(state.messages(a)[1].remote_id.is_none());
        let third = claim(&store, &mut state, &credentials, a, "missing id");
        assert_eq!(
            store
                .finish_dot_unsent_claim(
                    &mut state,
                    &credentials,
                    third,
                    Ok(SendOutcome::Accepted { remote_id: None })
                )
                .unwrap(),
            Delivery::Unknown
        );
        let fourth = claim(&store, &mut state, &credentials, a, "changed credential");
        credentials.set(a, "rotated".into()).unwrap();
        assert_eq!(
            store
                .finish_dot_unsent_claim(
                    &mut state,
                    &credentials,
                    fourth,
                    Ok(SendOutcome::Accepted {
                        remote_id: Some("other".into())
                    })
                )
                .unwrap(),
            Delivery::Unknown
        );
        let fifth = claim(&store, &mut state, &credentials, a, "row check");
        let id = fifth.message_id();
        let mut changed = state.clone();
        changed
            .conversations
            .get_mut(&a)
            .unwrap()
            .messages
            .last_mut()
            .unwrap()
            .text = "tampered".into();
        assert!(
            store
                .finish_dot_unsent_claim(&mut changed, &credentials, duplicate(&fifth), ack())
                .is_err()
        );
        assert_eq!(
            changed.messages(a).last().unwrap().delivery,
            Delivery::Sending
        );
        assert_eq!(
            store
                .finish_dot_unsent_claim(&mut state, &credentials, fifth, Err(Error::Transport))
                .unwrap(),
            Delivery::Unknown
        );
        assert!(state.dot_unsent.is_empty());
        assert_eq!(state.messages(a).last().unwrap().id, id);
        assert_eq!(
            store.load().unwrap().messages(a).last().unwrap().delivery,
            Delivery::Unknown
        );
    }
    #[test]
    fn local_proxy_edit_staged_reconcile_does_not_repin_text() {
        let (mut state, credentials, a, _) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let id = store
            .enqueue_dot_unsent(&mut state, a, &credentials, "private unsent".into())
            .unwrap();
        let review = state.preview_dot_unsent(a, &credentials).unwrap();
        let mut next = state.clone();
        next.account_mut(a)
            .unwrap()
            .set_proxy("http://127.0.0.1:9010")
            .unwrap();
        next.reconcile_unsent_routes();
        store.save(&next).unwrap();
        state = next;
        assert!(state.dot_unsent.items()[0].route_invalidated());
        assert!(state.dot_unsent.items()[0].target().proxy.is_none());
        state.account_mut(a).unwrap().set_proxy("").unwrap();
        state.reconcile_unsent_routes();
        store.save(&state).unwrap();
        assert!(state.preview_dot_unsent(a, &credentials).is_err());
        assert!(
            store
                .claim_dot_unsent(
                    &mut state,
                    &credentials,
                    &review,
                    review.approval_sha256(),
                    false
                )
                .is_err()
        );
        assert_eq!(state.dot_unsent.items()[0].id(), id);
        assert_eq!(state.dot_unsent.items()[0].text(), "private unsent");
    }
    #[test]
    fn edit_preserves_exact_identity_order_and_credential_pin_expires_send_review() {
        let (mut state, mut credentials, a, b) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("queue.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let first = store
            .enqueue_dot_unsent(&mut state, a, &credentials, "first".into())
            .unwrap();
        let other = store
            .enqueue_dot_unsent(&mut state, b, &credentials, "other".into())
            .unwrap();
        let second = store
            .enqueue_dot_unsent(&mut state, a, &credentials, "second".into())
            .unwrap();
        let queued = state.dot_unsent.items.clone();
        let mut stale = state.clone();
        let approved = state.preview_dot_unsent(a, &credentials).unwrap();
        let old_credentials = credentials.clone();
        let review = store.prepare_dot_unsent_edit(&state, a, second).unwrap();
        assert_eq!(review.item(), &queued[2]);
        assert!(review.matches_current(&state));
        assert!(store.prepare_dot_unsent_edit(&state, b, second).is_err());

        // Editing after credential rotation does not authorize the new key.
        credentials.set(a, "SYNTHETIC_ROTATED".into()).unwrap();
        let text = "  exact UTF-8 Ω\nline two  ";
        store
            .confirm_dot_unsent_edit(&mut state, review, text.into())
            .unwrap();
        assert_eq!(items(&state, a), vec![first, second]);
        assert_eq!(items(&state, b), vec![other]);
        assert_eq!(state.dot_unsent.items[1], queued[1]);
        let mut expected_first = queued[0].clone();
        expected_first.revision = state.dot_unsent.items[0].revision;
        assert_ne!(expected_first.revision, queued[0].revision);
        assert_eq!(state.dot_unsent.items[0], expected_first);
        let mut expected_second = queued[2].clone();
        expected_second.revision = state.dot_unsent.items[2].revision;
        expected_second.text = text.into();
        assert_ne!(expected_second.revision, queued[2].revision);
        assert_eq!(state.dot_unsent.items[2], expected_second);
        assert!(state.messages(a).is_empty());
        assert!(
            state
                .preview_dot_unsent(a, &credentials)
                .unwrap()
                .requires_credential_reauthorization()
        );
        let before = std::fs::read(&path).unwrap();
        assert!(store.save(&stale).is_err());
        assert!(
            store
                .claim_dot_unsent(
                    &mut stale,
                    &old_credentials,
                    &approved,
                    approved.approval_sha256(),
                    false
                )
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);
        let exact = store.prepare_dot_unsent_edit(&state, a, second).unwrap();
        store
            .confirm_dot_unsent_edit(&mut state, exact, text.into())
            .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), before);
        drop(store);
        let store = Store::new(path).lock().unwrap();
        let loaded = store.load().unwrap();
        assert_eq!(loaded.dot_unsent, state.dot_unsent);
    }

    #[test]
    fn edited_head_never_admits_pre_edit_literal_even_from_stale_snapshot() {
        let (mut state, credentials, a, _) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("queue.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let id = store
            .enqueue_dot_unsent(&mut state, a, &credentials, "old literal".into())
            .unwrap();
        let old = state.preview_dot_unsent(a, &credentials).unwrap();
        let mut stale = state.clone();
        let edit = store.prepare_dot_unsent_edit(&state, a, id).unwrap();
        store
            .confirm_dot_unsent_edit(&mut state, edit, "new literal".into())
            .unwrap();
        let before = std::fs::read(&path).unwrap();
        for current in [&mut stale, &mut state] {
            assert!(
                store
                    .claim_dot_unsent(current, &credentials, &old, old.approval_sha256(), false)
                    .is_err()
            );
            assert!(current.messages(a).is_empty());
            assert_eq!(std::fs::read(&path).unwrap(), before);
        }
        let fresh = state.preview_dot_unsent(a, &credentials).unwrap();
        let claim = store
            .claim_dot_unsent(
                &mut state,
                &credentials,
                &fresh,
                fresh.approval_sha256(),
                false,
            )
            .unwrap();
        assert_eq!(claim.message_id(), id);
        assert_eq!(state.messages(a)[0].text, "new literal");
        assert_eq!(state.messages(a)[0].delivery, Delivery::Sending);
        // A claim is local persistence, not actual transport.
        assert!(state.dot_unsent.is_empty());
    }

    #[test]
    fn edits_fail_closed_after_queue_change_claim_route_owner_or_store_reopen() {
        let (mut state, credentials, a, b) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("queue.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let first = store
            .enqueue_dot_unsent(&mut state, a, &credentials, "first".into())
            .unwrap();
        let second = store
            .enqueue_dot_unsent(&mut state, a, &credentials, "second".into())
            .unwrap();
        let reviewed = store.prepare_dot_unsent_edit(&state, a, first).unwrap();
        store
            .move_dot_unsent(&mut state, a, second, QueueMove::Up)
            .unwrap();
        store
            .move_dot_unsent(&mut state, a, second, QueueMove::Down)
            .unwrap();
        assert!(!reviewed.matches_current(&state));
        assert!(
            store
                .confirm_dot_unsent_edit(&mut state, reviewed, "stale order".into())
                .is_err()
        );
        let reviewed = store.prepare_dot_unsent_edit(&state, a, first).unwrap();
        let mut old = state.clone();
        let send = state.preview_dot_unsent(a, &credentials).unwrap();
        let claim = store
            .claim_dot_unsent(
                &mut state,
                &credentials,
                &send,
                send.approval_sha256(),
                false,
            )
            .unwrap();
        assert!(store.prepare_dot_unsent_edit(&state, a, first).is_err());
        let before = std::fs::read(&path).unwrap();
        assert!(
            store
                .confirm_dot_unsent_edit(&mut old, reviewed, "stale claimed".into())
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);
        // Use another account for ownership ABA while a's claim is active.
        // A group requires two eligible direct members, so finish the claim
        // conservatively before joining; no transport occurs.
        store
            .finish_dot_unsent_claim(&mut state, &credentials, claim, Err(Error::Local))
            .unwrap();
        let review = store.prepare_dot_unsent_edit(&state, a, second).unwrap();
        let room = state
            .create_owned_room("Group", vec![a, b], crate::RoomMode::Manual)
            .unwrap();
        store.save(&state).unwrap();
        assert!(!review.matches_current(&state));
        state.remove_owned_member(room, a).unwrap();
        store.save(&state).unwrap();
        assert!(store.prepare_dot_unsent_edit(&state, a, second).is_err());
        assert!(
            store
                .confirm_dot_unsent_edit(&mut state, review, "cannot rearm".into())
                .is_err()
        );
        store
            .cancel_dot_unsent(&mut state, a, second, true)
            .unwrap();
        let newer = store
            .enqueue_dot_unsent(&mut state, a, &credentials, "new route".into())
            .unwrap();
        let review = store.prepare_dot_unsent_edit(&state, a, newer).unwrap();
        state.account_mut(a).unwrap().remote_room = Some("changed-room".into());
        state.reconcile_unsent_routes();
        store.save(&state).unwrap();
        state.account_mut(a).unwrap().remote_room = Some("room-one".into());
        state.reconcile_unsent_routes();
        store.save(&state).unwrap();
        assert!(
            store
                .confirm_dot_unsent_edit(&mut state, review, "route ABA".into())
                .is_err()
        );
        store.cancel_dot_unsent(&mut state, a, newer, true).unwrap();
        let last = store
            .enqueue_dot_unsent(&mut state, a, &credentials, "restart".into())
            .unwrap();
        let review = store.prepare_dot_unsent_edit(&state, a, last).unwrap();
        drop(store);
        let store = Store::new(path.clone()).lock().unwrap();
        let mut loaded = store.load().unwrap();
        assert!(review.matches_current(&loaded));
        let before = std::fs::read(&path).unwrap();
        assert!(
            store
                .confirm_dot_unsent_edit(&mut loaded, review, "stale opened Store".into())
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);
        let review = store.prepare_dot_unsent_edit(&loaded, a, last).unwrap();
        store
            .confirm_dot_unsent_edit(&mut loaded, review, "fresh edit".into())
            .unwrap();
        assert_eq!(loaded.dot_unsent.items[0].text(), "fresh edit");
    }

    #[test]
    fn edit_text_limits_and_concurrent_stale_review_never_modify_disk_on_failure() {
        let (mut state, credentials, a, _) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("queue.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let id = store
            .enqueue_dot_unsent(&mut state, a, &credentials, "one".into())
            .unwrap();
        for text in [
            "".into(),
            " \n ".into(),
            "bad\0text".into(),
            "Ω".repeat(MAX_TEXT_BYTES / 2 + 1),
        ] {
            let before = std::fs::read(&path).unwrap();
            let original = state.dot_unsent.clone();
            let review = store.prepare_dot_unsent_edit(&state, a, id).unwrap();
            assert!(
                store
                    .confirm_dot_unsent_edit(&mut state, review, text)
                    .is_err()
            );
            assert_eq!(state.dot_unsent, original);
            assert_eq!(std::fs::read(&path).unwrap(), before);
        }
        let barrier = std::sync::Barrier::new(2);
        let (x, y) = std::thread::scope(|scope| {
            let race = |literal: &str| {
                let mut state = state.clone();
                let review = store.prepare_dot_unsent_edit(&state, a, id).unwrap();
                barrier.wait();
                store
                    .confirm_dot_unsent_edit(&mut state, review, literal.into())
                    .is_ok()
            };
            let x = scope.spawn(move || race("left"));
            let y = scope.spawn(move || race("right"));
            (x.join().unwrap(), y.join().unwrap())
        });
        assert_ne!(x, y);
        let persisted = store.load().unwrap();
        assert_eq!(persisted.dot_unsent.items[0].id(), id);
        assert_eq!(
            persisted.dot_unsent.items[0].text(),
            if x { "left" } else { "right" }
        );
        assert!(persisted.messages(a).is_empty());
    }

    #[test]
    fn edit_aggregate_byte_cap_exact_boundary() {
        let (mut state, credentials, a, b) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("queue.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let id = store
            .enqueue_dot_unsent(&mut state, a, &credentials, "x".into())
            .unwrap();
        // Construct only local synthetic fixture rows, then load the valid
        // pre-existing workspace. No production mutation bypass is exercised.
        let template = state.dot_unsent.items[0].clone();
        let btarget = state.account(b).unwrap().clone();
        for n in 0..65 {
            let mut item = template.clone();
            item.id = Id::new_v4();
            item.revision = Id::new_v4();
            item.text = "x".repeat(MAX_TEXT_BYTES);
            if n >= 32 {
                item.target = btarget.clone();
            }
            state.dot_unsent.items.push(item);
        }
        state.validate().unwrap();
        drop(store);
        std::fs::write(&path, serde_json::to_vec_pretty(&state).unwrap()).unwrap();
        let store = Store::new(path.clone()).lock().unwrap();
        let mut loaded = store.load().unwrap();
        let max = MAX_TOTAL_BYTES - 65 * MAX_TEXT_BYTES;
        let before = std::fs::read(&path).unwrap();
        let review = store.prepare_dot_unsent_edit(&loaded, a, id).unwrap();
        assert!(
            store
                .confirm_dot_unsent_edit(&mut loaded, review, "z".repeat(max + 1))
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);
        let review = store.prepare_dot_unsent_edit(&loaded, a, id).unwrap();
        store
            .confirm_dot_unsent_edit(&mut loaded, review, "z".repeat(max))
            .unwrap();
        assert_eq!(
            loaded
                .dot_unsent
                .items
                .iter()
                .map(|i| i.text.len())
                .sum::<usize>(),
            MAX_TOTAL_BYTES
        );
        assert!(loaded.messages(a).is_empty());
    }

    #[test]
    fn exact_queue_mutations_and_ordinary_save_reject_stale_clones() {
        let (mut state, credentials, a, b) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("queue.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let empty = state.clone();
        let first = store
            .enqueue_dot_unsent(&mut state, a, &credentials, "first".into())
            .unwrap();
        let mut stale_empty = empty;
        let before = std::fs::read(&path).unwrap();
        assert!(store.save(&stale_empty).is_err());
        assert!(
            store
                .enqueue_dot_unsent(&mut stale_empty, b, &credentials, "stale append".into())
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);
        let second = store
            .enqueue_dot_unsent(&mut state, a, &credentials, "second".into())
            .unwrap();
        let mut stale = state.clone();
        let old_review = stale.preview_dot_unsent(a, &credentials).unwrap();
        store
            .move_dot_unsent(&mut state, a, second, QueueMove::Up)
            .unwrap();
        let before = std::fs::read(&path).unwrap();
        assert!(store.save(&stale).is_err());
        assert!(
            store
                .move_dot_unsent(&mut stale, a, second, QueueMove::Up)
                .is_err()
        );
        assert!(store.cancel_dot_unsent(&mut stale, a, first, true).is_err());
        assert!(
            store
                .claim_dot_unsent(
                    &mut stale,
                    &credentials,
                    &old_review,
                    old_review.approval_sha256(),
                    false
                )
                .is_err()
        );
        assert!(stale.messages(a).is_empty());
        assert_eq!(std::fs::read(&path).unwrap(), before);
        // No ordinary mechanism can rewrite text/revision, even if the
        // replacement remains structurally valid.
        for mutation in 0..3 {
            let mut changed = state.clone();
            match mutation {
                0 => changed.dot_unsent.items[0].text = "edited outside queue".into(),
                1 => changed.dot_unsent.items[0].revision = Id::new_v4(),
                _ => {
                    changed.dot_unsent.items[0].route_invalidated = true;
                    changed.dot_unsent.items[0].revision = Id::new_v4();
                }
            }
            assert!(store.save(&changed).is_err());
            assert_eq!(std::fs::read(&path).unwrap(), before);
        }
        // Unrelated regular persistence stays legal.
        state.account_mut(b).unwrap().name = "Other renamed".into();
        store.save(&state).unwrap();
        let mut stale_claim = state.clone();
        let second_review = state.preview_dot_unsent(a, &credentials).unwrap();
        let claim = store
            .claim_dot_unsent(
                &mut state,
                &credentials,
                &second_review,
                second_review.approval_sha256(),
                false,
            )
            .unwrap();
        let before = std::fs::read(&path).unwrap();
        assert_eq!(claim.message_id(), second);
        assert!(
            store
                .claim_dot_unsent(
                    &mut stale_claim,
                    &credentials,
                    &second_review,
                    second_review.approval_sha256(),
                    false
                )
                .is_err()
        );
        assert!(store.save(&stale_claim).is_err());
        assert!(stale_claim.messages(a).is_empty());
        assert_eq!(std::fs::read(&path).unwrap(), before);
        let mut stale_finish = state.clone();
        let still_sending = QueueClaim {
            target: claim.target.clone(),
            message: claim.message.clone(),
            generation: claim.generation,
        };
        store
            .finish_dot_unsent_claim(&mut state, &credentials, claim, Err(Error::Local))
            .unwrap();
        let before = std::fs::read(&path).unwrap();
        assert!(
            store
                .finish_dot_unsent_claim(
                    &mut stale_finish,
                    &credentials,
                    still_sending,
                    Err(Error::Local)
                )
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);
        let stale_cancel = state.clone();
        store.cancel_dot_unsent(&mut state, a, first, true).unwrap();
        let before = std::fs::read(&path).unwrap();
        assert!(store.save(&stale_cancel).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert!(state.dot_unsent.is_empty());
    }

    #[test]
    fn ordinary_route_invalidation_is_exact_irreversible_and_never_reorders() {
        let (mut state, credentials, a, b) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("queue.json")).lock().unwrap();
        let first = store
            .enqueue_dot_unsent(&mut state, a, &credentials, "first".into())
            .unwrap();
        let other = store
            .enqueue_dot_unsent(&mut state, b, &credentials, "other".into())
            .unwrap();
        let stale = state.clone();
        let room = state
            .create_owned_room("Group", vec![a, b], crate::RoomMode::Manual)
            .unwrap();
        for mutation in 0..4 {
            let mut invalid = state.clone();
            match mutation {
                0 => invalid.dot_unsent.items[0].text = "altered".into(),
                1 => invalid.dot_unsent.items[0].credential_generation = None,
                2 => invalid.dot_unsent.items[0].revision = stale.dot_unsent.items[0].revision,
                _ => invalid.dot_unsent.items.swap(0, 1),
            }
            assert!(store.save(&invalid).is_err());
        }
        store.save(&state).unwrap();
        assert_eq!(items(&state, a), vec![first]);
        assert_eq!(items(&state, b), vec![other]);
        assert!(state.dot_unsent.items.iter().all(|i| i.route_invalidated));
        state.remove_owned_member(room, a).unwrap();
        store.save(&state).unwrap();
        assert!(store.save(&stale).is_err());
        let mut rearmed = state.clone();
        rearmed.dot_unsent.items[0].route_invalidated = false;
        rearmed.dot_unsent.items[0].revision = Id::new_v4();
        assert!(store.save(&rearmed).is_err());
        assert!(state.preview_dot_unsent(a, &credentials).is_err());
    }

    #[test]
    fn initial_load_queue_recovery_witness_consumed_and_never_reissued_after_write() {
        let (mut state, credentials, a, b) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("queue.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let first = store
            .enqueue_dot_unsent(&mut state, a, &credentials, "possibly sent".into())
            .unwrap();
        let second = store
            .enqueue_dot_unsent(&mut state, a, &credentials, "remaining".into())
            .unwrap();
        let review = state.preview_dot_unsent(a, &credentials).unwrap();
        let _claim = store
            .claim_dot_unsent(
                &mut state,
                &credentials,
                &review,
                review.approval_sha256(),
                false,
            )
            .unwrap();
        let mut same_store_recovered = store.load().unwrap();
        assert_eq!(
            same_store_recovered.messages(a)[0].delivery,
            Delivery::Unknown
        );
        let before = std::fs::read(&path).unwrap();
        assert!(
            store
                .cancel_dot_unsent(&mut same_store_recovered, a, second, true)
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);
        drop(store);

        let store = Store::new(path.clone()).lock().unwrap();
        let mut old_raw = state;
        let mut recovered = store.load().unwrap();
        assert_eq!(recovered.messages(a)[0].id, first);
        assert_eq!(recovered.messages(a)[0].delivery, Delivery::Unknown);
        assert!(
            store
                .cancel_dot_unsent(&mut old_raw, a, second, true)
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);
        let mut stale_recovered = recovered.clone();
        store
            .cancel_dot_unsent(&mut recovered, a, second, true)
            .unwrap();
        let after = std::fs::read(&path).unwrap();
        assert!(
            store
                .enqueue_dot_unsent(&mut stale_recovered, b, &credentials, "stale".into())
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), after);
        assert!(recovered.dot_unsent.is_empty());

        // Initial load from a file with no queue also permits first enqueue
        // after crash recovery of a Sending row; not only queue removals.
        let mut pending = recovered.clone();
        pending
            .append(
                b,
                Message::new(
                    Role::User,
                    "other uncertain".into(),
                    None,
                    Delivery::Sending,
                )
                .unwrap(),
            )
            .unwrap();
        store.save(&pending).unwrap();
        drop(store);
        let store = Store::new(path.clone()).lock().unwrap();
        let mut loaded = store.load().unwrap();
        assert_eq!(loaded.messages(b)[0].delivery, Delivery::Unknown);
        assert!(loaded.dot_unsent.is_empty());
        store
            .enqueue_dot_unsent(&mut loaded, b, &credentials, "fresh".into())
            .unwrap();
        assert_eq!(loaded.messages(b)[0].delivery, Delivery::Unknown);
        assert_eq!(loaded.dot_unsent.items.len(), 1);
    }

    #[test]
    fn initial_recovery_witness_never_accepts_changed_raw_or_intervening_save() {
        let (mut state, credentials, a, b) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("queue.json");
        let store = Store::new(path.clone()).lock().unwrap();
        state
            .append(
                a,
                Message::new(Role::User, "uncertain".into(), None, Delivery::Sending).unwrap(),
            )
            .unwrap();
        store.save(&state).unwrap();
        drop(store);
        let store = Store::new(path.clone()).lock().unwrap();
        let mut recovered = store.load().unwrap();
        let mut changed_raw = state.clone();
        changed_raw.account_mut(b).unwrap().name = "changed".into();
        // Deliberate test-only external file mutation. No digest fallback
        // is allowed when initial raw bytes no longer match.
        std::fs::write(&path, serde_json::to_vec_pretty(&changed_raw).unwrap()).unwrap();
        let before = std::fs::read(&path).unwrap();
        assert!(
            store
                .enqueue_dot_unsent(&mut recovered, b, &credentials, "blocked".into())
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);
        // Explicit ordinary save of the exact currently recovered queue
        // clears the witness; even raw byte ABA can't reactivate it.
        store.save(&changed_raw).unwrap();
        std::fs::write(&path, serde_json::to_vec_pretty(&state).unwrap()).unwrap();
        let before = std::fs::read(&path).unwrap();
        assert!(
            store
                .enqueue_dot_unsent(&mut recovered, b, &credentials, "blocked again".into())
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }

    #[test]
    fn first_enqueue_bootstrap_only_for_genuinely_absent_workspace() {
        let (mut state, credentials, a, _) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("queue.json");
        let store = Store::new(path.clone()).lock().unwrap();
        store.save(&state).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(
            store
                .enqueue_dot_unsent(&mut state, a, &credentials, "must not recreate".into())
                .is_err()
        );
        assert!(!path.exists());
        assert!(state.dot_unsent.is_empty());
        store.save(&state).unwrap();
        drop(store);
        let store = Store::new(path.clone()).lock().unwrap();
        let mut loaded = store.load().unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(
            store
                .enqueue_dot_unsent(
                    &mut loaded,
                    a,
                    &credentials,
                    "must not recreate loaded".into()
                )
                .is_err()
        );
        assert!(!path.exists());
        assert!(loaded.dot_unsent.is_empty());
        drop(store);
        let store = Store::new(path.clone()).lock().unwrap();
        store
            .enqueue_dot_unsent(&mut loaded, a, &credentials, "genuine bootstrap".into())
            .unwrap();
        assert_eq!(loaded.dot_unsent.items.len(), 1);
    }

    #[test]
    fn ordinary_save_rejects_duplicate_and_malformed_raw_queue_witnesses() {
        let (mut state, credentials, a, _) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("queue.json");
        let store = Store::new(path.clone()).lock().unwrap();
        store
            .enqueue_dot_unsent(&mut state, a, &credentials, "fixture".into())
            .unwrap();
        let valid = std::fs::read(&path).unwrap();
        let mut duplicate = String::from_utf8(valid.clone()).unwrap();
        assert_eq!(duplicate.pop(), Some('}'));
        duplicate.push_str(r#","dot_unsent":{"items":[]}}"#);
        let mut malformed: serde_json::Value = serde_json::from_slice(&valid).unwrap();
        malformed["dot_unsent"]["items"][0]["revision"] = serde_json::json!(Id::nil());
        let malformed = serde_json::to_vec(&malformed).unwrap();
        for bytes in [duplicate.into_bytes(), malformed] {
            std::fs::write(&path, &bytes).unwrap();
            assert!(store.save(&state).is_err());
            assert_eq!(std::fs::read(&path).unwrap(), bytes);
        }
        std::fs::write(&path, &valid).unwrap();
        store.save(&state).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), valid);
    }

    #[test]
    fn concurrent_exact_claim_admits_only_one_stale_snapshot() {
        let (mut state, credentials, a, _) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("queue.json")).lock().unwrap();
        let id = store
            .enqueue_dot_unsent(&mut state, a, &credentials, "one claim".into())
            .unwrap();
        let barrier = std::sync::Barrier::new(2);
        let (x, y) = std::thread::scope(|scope| {
            let race = || {
                let mut state = state.clone();
                let review = state.preview_dot_unsent(a, &credentials).unwrap();
                barrier.wait();
                store
                    .claim_dot_unsent(
                        &mut state,
                        &credentials,
                        &review,
                        review.approval_sha256(),
                        false,
                    )
                    .is_ok()
            };
            let x = scope.spawn(race);
            let y = scope.spawn(race);
            (x.join().unwrap(), y.join().unwrap())
        });
        assert_ne!(x, y);
        // Read the literal persisted bytes, not the recovered load view.
        let persisted: Snapshot =
            serde_json::from_slice(&std::fs::read(store.path()).unwrap()).unwrap();
        assert!(persisted.dot_unsent.is_empty());
        assert_eq!(persisted.messages(a).len(), 1);
        assert_eq!(persisted.messages(a)[0].id, id);
        assert_eq!(persisted.messages(a)[0].delivery, Delivery::Sending);
    }

    #[test]
    fn credential_fence_rebases_old_cloned_generation() {
        let (mut state, mut credentials, a, _) = fixture();
        let stale = credentials.clone();
        let previous = credentials.generation(a).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("state.json")).lock().unwrap();
        let expected = state.accounts.clone();
        let mut changed = credentials.clone();
        changed.set(a, "rotated".into()).unwrap();
        store
            .replace_credentials_fenced(
                &mut state,
                &mut credentials,
                changed,
                &expected,
                &BTreeSet::new(),
            )
            .unwrap();
        store
            .replace_credentials_fenced(
                &mut state,
                &mut credentials,
                stale,
                &expected,
                &BTreeSet::new(),
            )
            .unwrap();
        assert_ne!(credentials.generation(a), Some(previous));
        let current = credentials.generation(a);
        let same = credentials.clone();
        store
            .replace_credentials_fenced(
                &mut state,
                &mut credentials,
                same,
                &expected,
                &BTreeSet::new(),
            )
            .unwrap();
        assert_eq!(credentials.generation(a), current);
    }
}
