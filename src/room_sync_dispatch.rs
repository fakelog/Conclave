//! Durable claim and exact completion for synchronous group providers.
//! Async Dot dispatch has its own journal; this path refuses async targets.
use crate::{
    Account, Adapter, Delivery, Error, Id, MemberEpoch, Message, Result, Role, Room, RoomTurn,
    SendOutcome, Snapshot, Store,
};
use std::sync::atomic::AtomicBool;

pub struct SyncRoomDispatch {
    room: Id,
    account: Account,
    turn: RoomTurn,
    epoch: MemberEpoch,
    message: Message,
}
pub struct SyncRoomCompletion {
    dispatch: SyncRoomDispatch,
    result: Result<SendOutcome>,
}
impl SyncRoomDispatch {
    pub fn send(self, secret: Option<&str>, cancel: &AtomicBool) -> SyncRoomCompletion {
        let result = Adapter::for_account(&self.account).and_then(|adapter| {
            adapter.send(
                &self.account,
                secret,
                std::slice::from_ref(&self.message),
                self.turn.id,
                cancel,
            )
        });
        SyncRoomCompletion {
            dispatch: self,
            result,
        }
    }
}
fn room(s: &Snapshot, id: Id) -> Result<&Room> {
    s.rooms.iter().find(|r| r.id == id).ok_or(Error::NotFound)
}
fn room_mut(s: &mut Snapshot, id: Id) -> Result<&mut Room> {
    s.rooms
        .iter_mut()
        .find(|r| r.id == id)
        .ok_or(Error::NotFound)
}
fn same_turn(a: &RoomTurn, b: &RoomTurn) -> bool {
    a.id == b.id
        && a.member == b.member
        && a.prompt == b.prompt
        && a.depth == b.depth
        && a.invoked_by == b.invoked_by
}
fn ambiguous(e: &Error) -> bool {
    matches!(
        e,
        Error::Transport
            | Error::Cancelled
            | Error::Protocol
            | Error::Limit
            | Error::Http(500..=599)
    )
}
impl Store {
    /// The caller holds exclusive active group/member worker leases. Return
    /// a single-use capability only after the exact active claim persists.
    pub fn claim_sync_room_turn(
        &self,
        state: &mut Snapshot,
        id: Id,
    ) -> Result<Option<SyncRoomDispatch>> {
        let r = room(state, id)?;
        if r.paused.is_some() || r.active.is_some() || r.queue.is_empty() {
            return Ok(None);
        }
        let front = r.queue.front().ok_or(Error::Conflict)?.clone();
        crate::room_forward::require_undeleted_forward(state, r, front.id)?;
        let account = state
            .active_account(front.member, crate::active_route::RouteUse::Group(id))?
            .account()
            .clone();
        if !account.provider.supported() || account.provider.asynchronous() {
            return Err(Error::Unsupported);
        }
        let epoch = r.member_epoch(front.member)?;
        let mut next = state.clone();
        let Some(turn) = room_mut(&mut next, id)?.next_turn()? else {
            self.save(&next)?;
            *state = next;
            return Ok(None);
        };
        if !same_turn(&front, &turn) {
            return Err(Error::Conflict);
        }
        let mut message = Message::new(Role::User, turn.prompt.clone(), None, Delivery::Pending)?;
        message.id = turn.id;
        self.save(&next)?;
        *state = next;
        Ok(Some(SyncRoomDispatch {
            room: id,
            account,
            turn,
            epoch,
            message,
        }))
    }

    /// Commit a correlated reply or durable unknown/failed terminal state
    /// before allowing another queued turn. Never apply a stale callback
    /// to changed account, membership epoch or active turn. A stopped
    /// group rejects a late reply even if its transport succeeded.
    pub fn finish_sync_room_dispatch(
        &self,
        state: &mut Snapshot,
        completion: SyncRoomCompletion,
    ) -> Result<String> {
        let SyncRoomCompletion {
            dispatch: d,
            result,
        } = completion;
        state.active_account_for(&d.account, crate::active_route::RouteUse::Group(d.room))?;
        let r = room(state, d.room)?;
        if r.member_epoch(d.account.id)? != d.epoch
            || r.active.as_ref().is_none_or(|t| !same_turn(t, &d.turn))
        {
            return Err(Error::Conflict);
        }
        let mut next = state.clone();
        match result {
            Ok(SendOutcome::Reply(text)) => {
                // Only synchronous targets with unambiguous group ownership
                // can be autonomously relayed. Dot observation/ACK does not
                // establish relay capability.
                let manual_forward = r.forward_provenance.iter().any(|p| p.turn == d.turn.id);
                let relay = if manual_forward {
                    Ok(Vec::new())
                } else {
                    crate::group_address::group_relay_targets(state, d.room, &text)
                };
                let relay_blocked = relay.is_err();
                let targets = relay.unwrap_or_default();
                if let Err(error) = room_mut(&mut next, d.room)?.finish(d.turn.id, text, &targets) {
                    let mut failed = state.clone();
                    room_mut(&mut failed, d.room)?.fail(d.turn.id, true)?;
                    self.save(&failed)?;
                    *state = failed;
                    return Err(error);
                }
                self.save(&next)?;
                *state = next;
                Ok(if manual_forward {
                    format!(
                        "{} (explicit one-target forward; no automatic relay)",
                        d.account.name
                    )
                } else if relay_blocked {
                    format!(
                        "{} (invalid, ambiguous or unsupported @relay; skipped)",
                        d.account.name
                    )
                } else {
                    d.account.name
                })
            }
            other => {
                let err = match other {
                    Ok(_) => Error::Protocol,
                    Err(e) => e,
                };
                room_mut(&mut next, d.room)?.fail(d.turn.id, ambiguous(&err))?;
                self.save(&next)?;
                *state = next;
                Err(err)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Provider, RoomMode};
    fn fixture() -> (tempfile::TempDir, Store, Snapshot, Id, Id) {
        let d = tempfile::tempdir().unwrap();
        let store = Store::new(d.path().join("workspace.json")).lock().unwrap();
        let mut s = Snapshot::default();
        let a = Account::new(
            "fixture",
            Provider::OpenAiCompatible,
            "http://127.0.0.1:1/v1",
            "model",
        )
        .unwrap();
        let mid = a.id;
        s.add_account(a).unwrap();
        let rid = s
            .create_owned_room("group", vec![mid], RoomMode::Autonomous)
            .unwrap();
        room_mut(&mut s, rid)
            .unwrap()
            .submit("test".into(), &[mid])
            .unwrap();
        store.save(&s).unwrap();
        (d, store, s, rid, mid)
    }
    #[test]
    fn claim_persisted_before_provider_and_completion_persisted() {
        let (_d, store, mut s, rid, member) = fixture();
        let dispatch = store.claim_sync_room_turn(&mut s, rid).unwrap().unwrap();
        let persisted: Snapshot =
            serde_json::from_slice(&std::fs::read(store.path()).unwrap()).unwrap();
        assert_eq!(
            room(&persisted, rid).unwrap().active.as_ref().unwrap().id,
            dispatch.turn.id
        );
        assert_eq!(dispatch.message.id, dispatch.turn.id);
        assert_eq!(dispatch.message.text, "test");
        assert!(store.claim_sync_room_turn(&mut s, rid).unwrap().is_none());
        let completion = SyncRoomCompletion {
            dispatch,
            result: Ok(SendOutcome::Reply("reply".into())),
        };
        store.finish_sync_room_dispatch(&mut s, completion).unwrap();
        let loaded = store.load().unwrap();
        let r = room(&loaded, rid).unwrap();
        assert!(r.active.is_none());
        assert_eq!(r.messages.last().unwrap().member, Some(member));
        assert_eq!(r.messages.last().unwrap().text, "reply");
    }
    #[test]
    fn claim_save_failure_does_not_mutate_queued_state() {
        let (_d, store, mut s, rid, _) = fixture();
        let initial = serde_json::to_vec(&s).unwrap();
        // Atomic save cannot replace a directory. Own fixture path only.
        std::fs::remove_file(store.path()).unwrap();
        std::fs::create_dir(store.path()).unwrap();
        assert!(store.claim_sync_room_turn(&mut s, rid).is_err());
        assert_eq!(serde_json::to_vec(&s).unwrap(), initial);
        assert!(room(&s, rid).unwrap().active.is_none());
        assert_eq!(room(&s, rid).unwrap().queue.len(), 1);
    }
    #[test]
    fn stale_completion_after_stop_and_changed_epoch_is_rejected() {
        let (_d, store, mut s, rid, member) = fixture();
        let dispatch = store.claim_sync_room_turn(&mut s, rid).unwrap().unwrap();
        room_mut(&mut s, rid).unwrap().stop();
        let stopped = serde_json::to_vec(&s).unwrap();
        assert!(
            store
                .finish_sync_room_dispatch(
                    &mut s,
                    SyncRoomCompletion {
                        dispatch,
                        result: Ok(SendOutcome::Reply("late".into()))
                    }
                )
                .is_err()
        );
        assert_eq!(serde_json::to_vec(&s).unwrap(), stopped);
        room_mut(&mut s, rid)
            .unwrap()
            .submit("fresh".into(), &[member])
            .unwrap();
        let dispatch = store.claim_sync_room_turn(&mut s, rid).unwrap().unwrap();
        room_mut(&mut s, rid)
            .unwrap()
            .member_epochs
            .get_mut(&member)
            .unwrap()
            .id = Id::new_v4();
        let changed = serde_json::to_vec(&s).unwrap();
        assert!(
            store
                .finish_sync_room_dispatch(
                    &mut s,
                    SyncRoomCompletion {
                        dispatch,
                        result: Ok(SendOutcome::Reply("late".into()))
                    }
                )
                .is_err()
        );
        assert_eq!(serde_json::to_vec(&s).unwrap(), changed);
    }
    #[test]
    fn completion_save_failure_does_not_advance_active_turn() {
        let (_d, store, mut s, rid, _) = fixture();
        let dispatch = store.claim_sync_room_turn(&mut s, rid).unwrap().unwrap();
        let initial = serde_json::to_vec(&s).unwrap();
        std::fs::remove_file(store.path()).unwrap();
        std::fs::create_dir(store.path()).unwrap();
        assert!(
            store
                .finish_sync_room_dispatch(
                    &mut s,
                    SyncRoomCompletion {
                        dispatch,
                        result: Ok(SendOutcome::Reply("reply".into())),
                    }
                )
                .is_err()
        );
        assert_eq!(serde_json::to_vec(&s).unwrap(), initial);
        assert!(room(&s, rid).unwrap().active.is_some());
        assert!(store.claim_sync_room_turn(&mut s, rid).unwrap().is_none());
    }
    #[test]
    fn synchronous_reply_does_not_schedule_unsupported_async_dot_relay() {
        let (_d, store, mut s, rid, _) = fixture();
        let mut dot = Account::new(
            "Dot_fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        dot.remote_profile = Some("dot-fixture".into());
        dot.remote_room = Some("room-fixture".into());
        let did = dot.id;
        s.add_account(dot).unwrap();
        let r = room_mut(&mut s, rid).unwrap();
        r.members.push(did);
        r.reconcile_member_epochs(crate::now_ms());
        let dispatch = store.claim_sync_room_turn(&mut s, rid).unwrap().unwrap();
        store
            .finish_sync_room_dispatch(
                &mut s,
                SyncRoomCompletion {
                    dispatch,
                    result: Ok(SendOutcome::Reply("@Dot_fixture next".into())),
                },
            )
            .unwrap();
        assert!(room(&s, rid).unwrap().queue.is_empty());
    }
    #[test]
    fn explicitly_forwarded_turn_never_autonomously_relays_its_reply() {
        let (_d, store, mut s, rid, author) = fixture();
        room_mut(&mut s, rid).unwrap().stop();
        let mut ids = vec![];
        for name in ["receiver", "third"] {
            let a = Account::new(
                name,
                Provider::OpenAiCompatible,
                "http://127.0.0.1:1/v1",
                "fixture",
            )
            .unwrap();
            ids.push(a.id);
            s.add_account(a).unwrap();
            s.add_owned_member(rid, *ids.last().unwrap()).unwrap();
        }
        let source = Message::new(
            Role::Assistant,
            "explicit contribution".into(),
            Some(author),
            Delivery::Accepted,
        )
        .unwrap();
        let source_id = source.id;
        room_mut(&mut s, rid).unwrap().messages.push(source);
        let draft = crate::room_forward::ForwardDraft::prepare(&s, rid, source_id, ids[0]).unwrap();
        let forward = store
            .queue_group_forward(&mut s, draft, true, &std::collections::BTreeSet::new())
            .unwrap();
        let dispatch = store.claim_sync_room_turn(&mut s, rid).unwrap().unwrap();
        assert_eq!(dispatch.turn.id, forward.turn);
        store
            .finish_sync_room_dispatch(
                &mut s,
                SyncRoomCompletion {
                    dispatch,
                    result: Ok(SendOutcome::Reply("@third send more".into())),
                },
            )
            .unwrap();
        let r = room(&s, rid).unwrap();
        assert!(r.queue.is_empty());
        assert_eq!(r.messages.last().unwrap().text, "@third send more");
        assert_eq!(r.forward_provenance.len(), 1);
    }
    #[test]
    fn unknown_delivery_pauses_without_fabricating_reply() {
        let (_d, store, mut s, rid, _) = fixture();
        let dispatch = store.claim_sync_room_turn(&mut s, rid).unwrap().unwrap();
        assert!(
            store
                .finish_sync_room_dispatch(
                    &mut s,
                    SyncRoomCompletion {
                        dispatch,
                        result: Err(Error::Http(503))
                    }
                )
                .is_err()
        );
        let persisted = store.load().unwrap();
        let r = room(&persisted, rid).unwrap();
        assert!(r.active.is_none());
        assert_eq!(r.paused, Some(crate::room::PauseReason::DeliveryUnknown));
        assert_eq!(r.messages.len(), 1);
    }
}
