//! Explicit, durable Dot group dispatch. A provider ACK is only evidence that
//! a user message was accepted, never an assistant reply or relay instruction.
//! Group ownership is UI routing; per-member conversations remain canonical,
//! while the group shows its user prompt and separately observed new replies.
use crate::{
    Account, Adapter, Credentials, Delivery, Error, Id, Message, Provider, Result, Role,
    SendOutcome, Snapshot, Store,
    active_route::{RouteUse, WorkerRoutePin},
    room::{PauseReason, Room, RoomTurn},
};
use std::{
    collections::BTreeSet,
    sync::{Arc, atomic::AtomicBool},
};

/// Single-use capability returned only after the Sending row is committed.
pub struct DotRoomDispatch {
    room: Id,
    account: Account,
    turn: RoomTurn,
    message: Message,
    // In-flight echo may arrive before ACK. Never consume a known older row
    // as an echo of this new request, even if text happens to match.
    known_remote_ids: BTreeSet<String>,
    epoch: crate::MemberEpoch,
}
pub struct DotRoomCompletion {
    dispatch: DotRoomDispatch,
    result: Result<SendOutcome>,
}
impl DotRoomCompletion {
    /// Exact typed transport marker, not current authorization. A caller
    /// must not fall through to ordinary completion if its proof is stale.
    pub fn is_dot_challenge(&self) -> bool {
        matches!(&self.result, Err(Error::DotChallenge))
    }

    /// Current ephemeral proof for installing an in-memory hold before the
    /// durable write. The two leases must be the actual registered room and
    /// member entries belonging to the same original worker pin.
    pub fn current_dot_challenge_account(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        pin: &WorkerRoutePin,
        room_lease: Option<&Arc<AtomicBool>>,
        member_lease: Option<&Arc<AtomicBool>>,
    ) -> Option<Id> {
        self.require_current_challenge(state, credentials, pin, room_lease, member_lease)
            .ok()
            .map(|()| self.dispatch.account.id)
    }

    fn require_current_challenge(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        pin: &WorkerRoutePin,
        room_lease: Option<&Arc<AtomicBool>>,
        member_lease: Option<&Arc<AtomicBool>>,
    ) -> Result<()> {
        let d = &self.dispatch;
        let aid = d.account.id;
        let mid = d.message.id;
        if !self.is_dot_challenge()
            || d.room == aid
            || pin.account() != &d.account
            || pin.purpose() != RouteUse::Group(d.room)
            || !pin.owns_lease(room_lease)
            || !credentials.contains(aid)
            || mid.is_nil()
            || d.turn.id != mid
            || d.turn.member != aid
            || d.turn.depth != 0
            || d.turn.invoked_by.is_some()
            || d.turn.prompt != d.message.text
            || d.message.role != Role::User
            || d.message.delivery != Delivery::Sending
            || d.message.member != Some(aid)
            || d.message.remote_id.is_some()
            || d.message.image.is_some()
            || d.message.dot_image_approval.is_some()
            || d.message.dot_file_upload.is_some()
            || d.message.dot_reply_send.is_some()
            || d.message.dot_observation.is_some()
            || d.message.outbox_reviewed_at_ms.is_some()
            || d.message.final_deliverable
            || !d.message.dot_attachments.is_empty()
            || !state.conversations.get(&aid).is_some_and(|conversation| {
                conversation.account == aid
                    && conversation
                        .messages
                        .iter()
                        .filter(|row| row.id == mid)
                        .eq(std::iter::once(&d.message))
            })
            || state
                .conversations
                .iter()
                .filter(|(id, _)| **id != aid)
                .flat_map(|(_, conversation)| &conversation.messages)
                .chain(
                    state
                        .saved_sessions
                        .values()
                        .flat_map(|conversation| &conversation.messages),
                )
                .chain(state.rooms.iter().flat_map(|room| &room.messages))
                .any(|row| row.id == mid)
            || state
                .schedules
                .iter()
                .any(|job| job.history.iter().any(|run| run.id == mid))
            || state.dot_unsent.items().iter().any(|item| item.id() == mid)
        {
            return Err(Error::Conflict);
        }
        dot_target(&d.account)?;
        pin.require_current_callback(state, credentials, member_lease)?;
        let mut rooms = state.rooms.iter().filter(|room| room.id == d.room);
        let room = rooms.next().ok_or(Error::Conflict)?;
        if rooms.next().is_some()
            || room.member_epoch(aid)? != d.epoch
            || room.paused.is_some()
            || room.active.as_ref() != Some(&d.turn)
            || state.rooms.iter().any(|other| {
                other.queue.iter().any(|turn| turn.id == mid)
                    || (other.id != d.room
                        && other.active.as_ref().is_some_and(|turn| turn.id == mid))
                    || other
                        .member_deliveries
                        .values()
                        .any(|delivery| delivery.turn == mid)
            })
        {
            return Err(Error::Conflict);
        }
        Ok(())
    }

    /// Coarse first-party diagnostic only. The UI must still prove the exact
    /// current worker, route, ownership, credential and lease before pausing.
    pub fn reported_challenge(&self, account: &Account, room: Id) -> bool {
        self.dispatch.account == *account
            && self.dispatch.room == room
            && matches!(&self.result, Err(Error::DotChallenge))
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DotRoomAck {
    pub room: Id,
    pub member: Id,
    pub turn: Id,
    pub remote_id: String,
}
impl DotRoomDispatch {
    pub fn room(&self) -> Id {
        self.room
    }
    pub fn account(&self) -> &Account {
        &self.account
    }
    pub fn turn(&self) -> Id {
        self.turn.id
    }
    pub fn message(&self) -> &Message {
        &self.message
    }

    /// Unit-test transport injection only: consume the same immutable
    /// dispatch capability and hand its exact pinned input to private DotHttp.
    #[cfg(test)]
    pub(crate) fn send_via_fixture(
        self,
        send: impl FnOnce(&Account, &Message) -> Result<SendOutcome>,
    ) -> DotRoomCompletion {
        let result = send(&self.account, &self.message);
        DotRoomCompletion {
            dispatch: self,
            result,
        }
    }

    /// Deterministic desktop fixture only: consume a genuine durable
    /// synthetic group claim without constructing any provider transport.
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    #[doc(hidden)]
    pub fn challenge_before_transport_fixture(self, secret: &str) -> Result<DotRoomCompletion> {
        let account = &self.account;
        if account.provider != Provider::Dot
            || account.name != "fixture-group-challenge"
            || account.base_url != Provider::Dot.default_url()
            || account.remote_profile.as_deref() != Some("fixture-group-challenge-profile")
            || account.remote_room.as_deref() != Some("fixture-group-challenge-room")
            || account.dot_account_id.as_deref() != Some("fixture-group-challenge-workspace")
            || account.proxy.is_some()
            || secret != "synthetic-group-challenge-token"
            || account.id == self.room
            || self.turn.member != account.id
            || self.turn.id != self.message.id
            || self.turn.prompt != self.message.text
            || self.turn.depth != 0
            || self.turn.invoked_by.is_some()
            || self.message.role != Role::User
            || self.message.member != Some(account.id)
            || self.message.delivery != Delivery::Sending
            || self.message.remote_id.is_some()
        {
            return Err(Error::Conflict);
        }
        Ok(DotRoomCompletion {
            dispatch: self,
            result: Err(Error::DotChallenge),
        })
    }

    /// Existing native Dot adapter, fixed provider/room/profile/route and
    /// exact journaled user message UUID. No implicit observation or retries.
    pub fn send(self, secret: Option<&str>, cancel: &AtomicBool) -> DotRoomCompletion {
        let result = Adapter::for_account(&self.account).and_then(|adapter| {
            adapter.send(
                &self.account,
                secret,
                std::slice::from_ref(&self.message),
                self.message.id,
                cancel,
            )
        });
        DotRoomCompletion {
            dispatch: self,
            result,
        }
    }
}
fn dot_target(account: &Account) -> Result<()> {
    account.validate()?;
    if account.provider != Provider::Dot {
        return Err(Error::Unsupported);
    }
    if account
        .remote_profile
        .as_deref()
        .is_none_or(|s| !crate::dot::valid_id(s))
        || account
            .remote_room
            .as_deref()
            .is_none_or(|s| !crate::dot::valid_id(s))
    {
        return Err(Error::Invalid("select exact Dot profile and room"));
    }
    Ok(())
}
fn room_at(state: &Snapshot, id: Id) -> Result<&Room> {
    state
        .rooms
        .iter()
        .find(|r| r.id == id)
        .ok_or(Error::NotFound)
}
fn room_at_mut(state: &mut Snapshot, id: Id) -> Result<&mut Room> {
    state
        .rooms
        .iter_mut()
        .find(|r| r.id == id)
        .ok_or(Error::NotFound)
}
fn same_turn(left: &RoomTurn, right: &RoomTurn) -> bool {
    left.id == right.id
        && left.member == right.member
        && left.prompt == right.prompt
        && left.depth == right.depth
        && left.invoked_by == right.invoked_by
}

impl Store {
    /// Claim exactly the next explicitly selected Dot member in the owning
    /// group. The caller must prevent concurrent direct sends, account/route
    /// edits and membership changes for this member during dispatch. No
    /// provider call or secret storage occurs here.
    pub fn claim_dot_room_turn(
        &self,
        state: &mut Snapshot,
        room: Id,
        credential_available: bool,
    ) -> Result<Option<DotRoomDispatch>> {
        let r = room_at(state, room)?;
        if r.paused.is_some() || r.active.is_some() || r.queue.is_empty() {
            return Ok(None);
        }
        let front = r.queue.front().ok_or(Error::Conflict)?.clone();
        crate::room_forward::require_undeleted_forward(state, r, front.id)?;
        let account = state
            .active_account(front.member, crate::active_route::RouteUse::Group(room))?
            .account()
            .clone();
        let epoch = r.member_epoch(front.member)?;
        dot_target(&account)?;
        // New Dot work is explicit user-selected only. An uncorrelated
        // assistant message or legacy autonomous relay is not authorization.
        if front.depth != 0 || front.invoked_by.is_some() {
            return Err(Error::Conflict);
        }
        if !credential_available {
            return Err(Error::MissingCredential);
        }
        // Match the durable member-idle fence used by ownership and queue
        // transitions. Legacy/staged saved sessions, native claims and
        // claimed schedules must not overlap a new group dispatch.
        if crate::room_dispatch_fence::pending_account(state, account.id) {
            return Err(Error::Conflict);
        }

        let mut next = state.clone();
        let Some(turn) = room_at_mut(&mut next, room)?.next_turn()? else {
            // Persist a turn-limit pause if next_turn produced one.
            self.save(&next)?;
            *state = next;
            return Ok(None);
        };
        if !same_turn(&turn, &front) {
            return Err(Error::Conflict);
        }
        let mut message = Message::new(
            Role::User,
            turn.prompt.clone(),
            Some(account.id),
            Delivery::Sending,
        )?;
        message.id = turn.id;
        let known_remote_ids = state
            .messages(account.id)
            .iter()
            .filter_map(|m| m.remote_id.clone())
            .collect();
        // Canonical account history remains private; group projection does not
        // duplicate user ACKs or earlier DM content.
        next.append(account.id, message.clone())?;
        self.save(&next)?;
        *state = next;
        Ok(Some(DotRoomDispatch {
            room,
            account,
            turn,
            message,
            known_remote_ids,
            epoch,
        }))
    }

    /// Settle an exact current challenge in one durable transaction, before
    /// retiring the worker leases. No ACK or automatic queue advancement.
    /// A stale/failed proof leaves the original pending and never falls back
    /// to ordinary completion. Recovery remains conservative after restart.
    pub fn finish_dot_room_challenge(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        pin: &WorkerRoutePin,
        room_lease: Option<&Arc<AtomicBool>>,
        member_lease: Option<&Arc<AtomicBool>>,
        completion: &DotRoomCompletion,
    ) -> Result<usize> {
        completion.require_current_challenge(state, credentials, pin, room_lease, member_lease)?;
        let d = &completion.dispatch;
        let mut next = state.clone();
        next.transition(d.account.id, d.message.id, Delivery::Unknown)?;
        room_at_mut(&mut next, d.room)?.fail(d.turn.id, true)?;
        let paused = next.pause_enabled_dot_schedules(&d.account);
        self.save_schedule_challenge_exact(state, &next)?;
        *state = next;
        Ok(paused)
    }

    /// Commit only a correlated ACK (user delivery). Do not call Room::finish,
    /// parse mentions, make a reply, or automatically advance on success.
    /// The caller may later present *observed* assistant messages through its
    /// exact owner projection. No correlation to this turn is inferred.
    pub fn finish_dot_room_dispatch(
        &self,
        state: &mut Snapshot,
        completion: DotRoomCompletion,
    ) -> Result<DotRoomAck> {
        // A true challenge needs the separate exact route/lease and CAS
        // transaction. Never silently settle it through the ordinary path.
        if completion.is_dot_challenge() {
            return Err(Error::DotChallenge);
        }
        let DotRoomCompletion {
            dispatch: d,
            result,
        } = completion;
        state.active_account_for(&d.account, crate::active_route::RouteUse::Group(d.room))?;
        if !state.messages(d.account.id).iter().any(|m| m == &d.message) {
            return Err(Error::Conflict);
        }
        let r = room_at(state, d.room)?;
        if r.member_epoch(d.account.id)? != d.epoch {
            return Err(Error::Conflict);
        }
        // Stop cannot unsend a POST. If the exact journal is still Sending,
        // retain a known ACK even when the group was explicitly stopped.
        let stopped =
            r.active.is_none() && r.paused == Some(PauseReason::Stopped) && r.queue.is_empty();
        if !stopped && r.active.as_ref().is_none_or(|t| !same_turn(t, &d.turn)) {
            return Err(Error::Conflict);
        }
        let mut next = state.clone();
        let accepted = match result {
            Ok(SendOutcome::Accepted {
                remote_id: Some(remote),
            }) if crate::dot::valid_id(&remote) && !d.known_remote_ids.contains(&remote) => {
                check_echo(&mut next, &d, &remote).map(|()| remote)
            }
            Ok(_) => Err(Error::Protocol),
            Err(e) => Err(e),
        };
        match accepted {
            Ok(remote_id) => {
                next.transition(d.account.id, d.message.id, Delivery::Accepted)?;
                let row = next
                    .conversations
                    .get_mut(&d.account.id)
                    .and_then(|c| c.messages.iter_mut().find(|m| m.id == d.message.id))
                    .ok_or(Error::Conflict)?;
                row.remote_id = Some(remote_id.clone());
                let r = room_at_mut(&mut next, d.room)?;
                r.active = None;
                r.member_deliveries.insert(
                    d.account.id,
                    crate::MemberDelivery {
                        epoch: d.epoch.id,
                        turn: d.turn.id,
                        remote_id: remote_id.clone(),
                    },
                );
                // A dispatched/accepted turn consumes the bounded turn count,
                // but no assistant reply/final status or relay is fabricated.
                r.turns = r.turns.checked_add(1).ok_or(Error::Limit)?;
                let visits = r.visits.entry(d.account.id).or_default();
                *visits = visits.checked_add(1).ok_or(Error::Limit)?;
                r.max_depth = r.max_depth.max(d.turn.depth);
                self.save(&next)?;
                *state = next;
                Ok(DotRoomAck {
                    room: d.room,
                    member: d.account.id,
                    turn: d.turn.id,
                    remote_id,
                })
            }
            Err(e) => {
                next.transition(d.account.id, d.message.id, Delivery::Unknown)?;
                if !stopped {
                    room_at_mut(&mut next, d.room)?.fail(d.turn.id, true)?;
                }
                self.save(&next)?;
                *state = next;
                Err(e)
            }
        }
    }
}

/// A same-member exact remote ID may be observed by the read watcher before
/// the POST ACK. Preserve the local journal UUID, absorb only a compatible
/// new user echo; never resolve by text/time alone.
fn check_echo(next: &mut Snapshot, d: &DotRoomDispatch, remote: &str) -> Result<()> {
    let c = next
        .conversations
        .get_mut(&d.account.id)
        .ok_or(Error::Conflict)?;
    let mut duplicates = c
        .messages
        .iter()
        .enumerate()
        .filter(|(_, m)| m.remote_id.as_deref() == Some(remote));
    let Some((i, echo)) = duplicates.next() else {
        return Ok(());
    };
    if duplicates.next().is_some()
        || echo.id == d.message.id
        || echo.role != Role::User
        || echo.delivery != Delivery::Accepted
        || echo.member.is_some()
        || echo.text != d.message.text
        || echo.image.is_some()
        || echo.dot_file_upload.is_some()
        || echo.dot_image_approval.is_some()
        || echo.dot_reply_send.is_some()
        || !echo.dot_attachments.is_empty()
    {
        return Err(Error::Protocol);
    }
    let created_at_ms = echo.created_at_ms;
    c.messages.remove(i);
    if created_at_ms != 0 {
        let row = c
            .messages
            .iter_mut()
            .find(|m| m.id == d.message.id)
            .ok_or(Error::Conflict)?;
        row.created_at_ms = created_at_ms;
    }
    Ok(())
}

#[cfg(test)]
#[path = "room_dot_dispatch_tests.rs"]
mod tests;
