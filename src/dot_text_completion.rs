//! Exact local completion of one plain Direct Dot text attempt (ordinary
//! or previously claimed local unsent). No
//! transport, fallback, retry or fabricated assistant reply.
use crate::{
    Credentials, Delivery, Error, Id, MAX_TEXT, Message, Provider, Result, Role, SendOutcome,
    Snapshot, Store,
    active_route::{RouteUse, WorkerRoutePin},
};
use std::{
    collections::BTreeMap,
    sync::{Arc, atomic::AtomicBool},
};

pub(crate) fn plain_text_sending(message: &Message) -> bool {
    !message.id.is_nil()
        && message.role == Role::User
        && message.delivery == Delivery::Sending
        && message.member.is_none()
        && message.remote_id.is_none()
        && message.image.is_none()
        && message.dot_image_approval.is_none()
        && message.dot_file_upload.is_none()
        && message.dot_reply_send.is_none()
        && message.dot_observation.is_none()
        && message.outbox_reviewed_at_ms.is_none()
        && !message.final_deliverable
        && message.dot_attachments.is_empty()
        && !message.text.trim().is_empty()
        && message.text.len() <= MAX_TEXT
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DotTextCompletionReport {
    pub delivery: Delivery,
    /// Present only after the exact current challenge and its durable local
    /// transaction, including pausing the affected account's future slots.
    pub challenge_account: Option<Id>,
}

impl Snapshot {
    fn exact_dot_text_claim(&self, pin: &WorkerRoutePin, expected: &Message) -> bool {
        let account = pin.account();
        account.provider == Provider::Dot
            && plain_text_sending(expected)
            // Scheduled runs, queue entries, and noncanonical or duplicate
            // local UUIDs must never be mistaken for this completed claim.
            && !self.schedules.iter().any(|job| job.history.iter().any(|run| run.id == expected.id))
            && !self.dot_unsent.items().iter().any(|item| item.id() == expected.id)
            && self.conversations.get(&account.id).is_some_and(|conversation| {
                conversation.account == account.id
                    && conversation.messages.iter().filter(|row| row.id == expected.id)
                        .eq(std::iter::once(expected))
            })
            && !self.conversations.iter().filter(|(id, _)| **id != account.id)
                .flat_map(|(_, conversation)| &conversation.messages)
                .chain(self.saved_sessions.values().flat_map(|conversation| &conversation.messages))
                .chain(self.rooms.iter().flat_map(|room| &room.messages))
                .any(|row| row.id == expected.id)
    }

    fn current_dot_text_route(
        &self,
        credentials: &Credentials,
        pin: &WorkerRoutePin,
        lease: Option<&Arc<AtomicBool>>,
    ) -> bool {
        credentials.contains(pin.account().id)
            && self
                .active_account_for(pin.account(), RouteUse::Direct)
                .is_ok()
            && pin
                .require_current_callback(self, credentials, lease)
                .is_ok()
    }

    /// Ephemeral exact callback evidence for the UI to prevent automatic
    /// admission immediately, even if the subsequent durable completion
    /// fails. This does not prove that delivery or pausing persisted.
    pub fn current_dot_text_challenge_account(
        &self,
        credentials: &Credentials,
        pin: &WorkerRoutePin,
        lease: Option<&Arc<AtomicBool>>,
        expected: &Message,
        result: &Result<SendOutcome>,
    ) -> Option<Id> {
        (matches!(result, Err(Error::DotChallenge))
            && self.exact_dot_text_claim(pin, expected)
            && self.current_dot_text_route(credentials, pin, lease))
        .then_some(pin.account().id)
    }
}

impl Store {
    /// The caller captured pin and its lease before the original durable
    /// ordinary text or reviewed-unsent claim and transport. A stale result
    /// may only retire that exact
    /// original Sending row Unknown, never update a changed row/route or
    /// remove a replacement lease. The queue is never changed or resurrected.
    /// Every non-correlated result is Unknown.
    pub fn finish_dot_text_message(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        leases: &mut BTreeMap<Id, Arc<AtomicBool>>,
        pin: &WorkerRoutePin,
        expected: &Message,
        result: Result<SendOutcome>,
    ) -> Result<DotTextCompletionReport> {
        self.finish_dot_text_message_ref(state, credentials, leases, pin, expected, &result)
    }

    /// Borrow the actual transport result so synchronous CLI callers can
    /// preserve their original typed error after durable completion.
    pub fn finish_dot_text_message_ref(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        leases: &mut BTreeMap<Id, Arc<AtomicBool>>,
        pin: &WorkerRoutePin,
        expected: &Message,
        result: &Result<SendOutcome>,
    ) -> Result<DotTextCompletionReport> {
        if !state.exact_dot_text_claim(pin, expected) {
            return Err(Error::Conflict);
        }
        let account = pin.account();
        let id = account.id;
        let owns = pin.owns_lease(leases.get(&id));
        let current = state.current_dot_text_route(credentials, pin, leases.get(&id));
        let challenge = current && matches!(result, Err(Error::DotChallenge));
        let remote = match result {
            Ok(SendOutcome::Accepted {
                remote_id: Some(remote),
            }) if current
                && crate::dot::valid_id(remote)
                && state.dot_message_deleted_at(id, remote).is_none()
                && !state
                    .messages(id)
                    .iter()
                    .any(|row| row.remote_id.as_deref() == Some(remote.as_str())) =>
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
        next.transition(id, expected.id, delivery)?;
        if let Some(remote) = remote {
            next.conversations
                .get_mut(&id)
                .and_then(|c| c.messages.iter_mut().find(|row| row.id == expected.id))
                .ok_or(Error::Conflict)?
                .remote_id = Some(remote.clone());
        }
        if challenge {
            next.pause_enabled_dot_schedules(account);
        }
        self.save_dot_text_completion_exact(state, &next)?;
        *state = next;
        if owns {
            leases.remove(&id);
        }
        Ok(DotTextCompletionReport {
            delivery,
            challenge_account: challenge.then_some(id),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Account,
        schedule::{Outcome, Run, Schedule},
    };

    struct Fixture {
        _dir: tempfile::TempDir,
        store: Store,
        state: Snapshot,
        creds: Credentials,
        a: Id,
        b: Id,
        sid: Id,
        other: Id,
    }

    impl Fixture {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let store = Store::new(dir.path().join("workspace.json"))
                .lock()
                .unwrap();
            let dot = |name: &str, room: &str| {
                let mut a =
                    Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
                a.remote_profile = Some("fixture-profile".into());
                a.remote_room = Some(room.into());
                a
            };
            // Distinct local UUIDs can share a profile: a challenge must
            // not automatically pause the other account.
            let a = dot("First", "fixture-room-a");
            let b = dot("Alias", "fixture-room-b");
            let mut state = Snapshot::default();
            let mut creds = Credentials::default();
            for account in [&a, &b] {
                state.add_account(account.clone()).unwrap();
                creds
                    .set(account.id, "synthetic-only-token".into())
                    .unwrap();
            }
            let sid = state
                .add_schedule(
                    Schedule::new(a.clone(), "first", "first prompt", 0, 1, Some(10)).unwrap(),
                )
                .unwrap();
            let other = state
                .add_schedule(
                    Schedule::new(b.clone(), "other", "other prompt", 0, 1, Some(10)).unwrap(),
                )
                .unwrap();
            store.save(&state).unwrap();
            Self {
                _dir: dir,
                store,
                state,
                creds,
                a: a.id,
                b: b.id,
                sid,
                other,
            }
        }

        fn start(&mut self) -> (WorkerRoutePin, Message, BTreeMap<Id, Arc<AtomicBool>>) {
            // Exact pin and credential precede the actual local claim.
            let pin = WorkerRoutePin::capture(&self.state, &self.creds, self.a, RouteUse::Direct)
                .unwrap();
            assert!(pin.credential(&self.state, &self.creds).unwrap().is_some());
            let message = Message::new(
                Role::User,
                "literal direct text".into(),
                None,
                Delivery::Sending,
            )
            .unwrap();
            self.store
                .claim_dot_text_message(&mut self.state, self.a, message.clone())
                .unwrap();
            let leases = BTreeMap::from([(self.a, pin.cancellation())]);
            (pin, message, leases)
        }

        fn scheduled(&self, id: Id) -> &Schedule {
            self.state.schedules.iter().find(|s| s.id == id).unwrap()
        }
    }

    #[test]
    fn exact_challenge_unknown_pauses_future_not_pending_same_account_or_alias() {
        let mut f = Fixture::new();
        let (pin, expected, mut leases) = f.start();
        let other = f.scheduled(f.other).clone();
        // A synthetic retained in-flight sibling proves a pause is not
        // cancellation or a fabricated outcome for *any* other run.
        // No second dispatch is admitted or executed.
        let sibling =
            Message::new(Role::User, "first prompt".into(), None, Delivery::Sending).unwrap();
        let job = f
            .state
            .schedules
            .iter_mut()
            .find(|s| s.id == f.sid)
            .unwrap();
        job.history.push(Run {
            id: sibling.id,
            slot_ms: 60_000,
            decision_at_ms: Some(60_000),
            finished_ms: None,
            outcome: Outcome::Claimed,
            manual: false,
            archived_rule: None,
        });
        job.next_at_ms = Some(660_000);
        f.state.append(f.a, sibling.clone()).unwrap();
        f.store.save(&f.state).unwrap();
        let sibling_history = f.scheduled(f.sid).history.clone();
        let error = Err(Error::DotChallenge);
        assert_eq!(
            f.state.current_dot_text_challenge_account(
                &f.creds,
                &pin,
                leases.get(&f.a),
                &expected,
                &error
            ),
            Some(f.a)
        );
        let report = f
            .store
            .finish_dot_text_message(&mut f.state, &f.creds, &mut leases, &pin, &expected, error)
            .unwrap();
        assert_eq!(
            report,
            DotTextCompletionReport {
                delivery: Delivery::Unknown,
                challenge_account: Some(f.a)
            }
        );
        assert!(leases.is_empty());
        assert_eq!(f.state.messages(f.a)[1], sibling);
        assert_eq!(f.scheduled(f.sid).history, sibling_history);
        assert!(f.scheduled(f.sid).next_at_ms.is_none());
        assert_eq!(f.scheduled(f.other), &other);
        assert_eq!(f.state.messages(f.a)[0].id, expected.id);
        assert_eq!(f.state.messages(f.a)[0].delivery, Delivery::Unknown);
        assert!(f.state.messages(f.a)[0].remote_id.is_none());
        let durable: Snapshot =
            serde_json::from_slice(&std::fs::read(f.store.path()).unwrap()).unwrap();
        assert_eq!(durable.messages(f.a), f.state.messages(f.a));
        assert_eq!(durable.schedules, f.state.schedules);
    }

    #[test]
    fn only_exact_current_unique_nontombstoned_remote_ack_is_accepted() {
        for scenario in 0..7 {
            let mut f = Fixture::new();
            match scenario {
                3 => {
                    let mut old =
                        Message::new(Role::User, "old row".into(), None, Delivery::Accepted)
                            .unwrap();
                    old.remote_id = Some("existing-ack".into());
                    f.state.append(f.a, old).unwrap();
                }
                4 => {
                    let a = f.state.account(f.a).unwrap().clone();
                    let deleted=crate::dot_tombstone::RemoteTombstone::from_wire(&a,&serde_json::json!({"id":"deleted-ack","room_id":"fixture-room-a","deleted_at":"2026-01-01T00:00:00Z"})).unwrap().unwrap();
                    f.state.dot_tombstones.insert(&a, deleted).unwrap();
                }
                _ => {}
            }
            f.store.save(&f.state).unwrap();
            let (pin, expected, mut leases) = f.start();
            let schedule = f.scheduled(f.sid).clone();
            let result = match scenario {
                0 => Ok(SendOutcome::Accepted {
                    remote_id: Some("unique-ack".into()),
                }),
                1 => Ok(SendOutcome::Accepted { remote_id: None }),
                2 => Ok(SendOutcome::Accepted {
                    remote_id: Some("bad/id".into()),
                }),
                3 => Ok(SendOutcome::Accepted {
                    remote_id: Some("existing-ack".into()),
                }),
                4 => Ok(SendOutcome::Accepted {
                    remote_id: Some("deleted-ack".into()),
                }),
                5 => Ok(SendOutcome::Reply("must not fabricate".into())),
                _ => Err(Error::Http(403)),
            };
            assert_eq!(
                f.state.current_dot_text_challenge_account(
                    &f.creds,
                    &pin,
                    leases.get(&f.a),
                    &expected,
                    &result
                ),
                None
            );
            let before = f.state.messages(f.a).len();
            let report = f
                .store
                .finish_dot_text_message(
                    &mut f.state,
                    &f.creds,
                    &mut leases,
                    &pin,
                    &expected,
                    result,
                )
                .unwrap();
            assert_eq!(report.challenge_account, None);
            assert_eq!(
                report.delivery,
                if scenario == 0 {
                    Delivery::Accepted
                } else {
                    Delivery::Unknown
                }
            );
            let row = f
                .state
                .messages(f.a)
                .iter()
                .find(|r| r.id == expected.id)
                .unwrap();
            assert_eq!(
                row.remote_id.as_deref(),
                (scenario == 0).then_some("unique-ack")
            );
            assert_eq!(f.state.messages(f.a).len(), before);
            assert_eq!(f.scheduled(f.sid), &schedule);
            assert!(leases.is_empty());
        }
    }

    #[test]
    fn stale_original_only_unknown_never_retire_replacement_or_pause_new_route() {
        for scenario in 0..5 {
            let mut f = Fixture::new();
            let (pin, expected, mut leases) = f.start();
            let replacement = Arc::new(AtomicBool::new(false));
            match scenario {
                0 => {
                    f.creds.set(f.a, "changed".into()).unwrap();
                    f.creds.set(f.a, "synthetic-only-token".into()).unwrap();
                }
                1 => {
                    f.state.account_mut(f.a).unwrap().remote_room = Some("changed-room".into());
                    f.store.save(&f.state).unwrap();
                }
                2 => {
                    leases.insert(f.a, replacement.clone());
                }
                3 => {
                    leases.remove(&f.a);
                }
                _ => pin
                    .cancellation()
                    .store(true, std::sync::atomic::Ordering::Release),
            }
            let result = if scenario % 2 == 0 {
                Err(Error::DotChallenge)
            } else {
                Ok(SendOutcome::Accepted {
                    remote_id: Some("stale-ack".into()),
                })
            };
            assert_eq!(
                f.state.current_dot_text_challenge_account(
                    &f.creds,
                    &pin,
                    leases.get(&f.a),
                    &expected,
                    &result
                ),
                None
            );
            let schedules = f.state.schedules.clone();
            let report = f
                .store
                .finish_dot_text_message(
                    &mut f.state,
                    &f.creds,
                    &mut leases,
                    &pin,
                    &expected,
                    result,
                )
                .unwrap();
            assert_eq!(
                report,
                DotTextCompletionReport {
                    delivery: Delivery::Unknown,
                    challenge_account: None
                }
            );
            assert_eq!(f.state.schedules, schedules);
            assert!(f.state.messages(f.a)[0].remote_id.is_none());
            if scenario == 2 {
                assert!(Arc::ptr_eq(leases.get(&f.a).unwrap(), &replacement));
            } else {
                assert!(leases.is_empty());
            }
        }
    }

    #[test]
    fn forged_changed_duplicate_and_scheduled_rows_do_not_complete_or_release() {
        let mut f = Fixture::new();
        let (pin, expected, mut leases) = f.start();
        let before = std::fs::read(f.store.path()).unwrap();
        let own = pin.cancellation();
        for scenario in 0..4 {
            let mut malformed = f.state.clone();
            let mut claimed = expected.clone();
            match scenario {
                0 => claimed.text = "forged".into(),
                1 => malformed
                    .conversations
                    .get_mut(&f.a)
                    .unwrap()
                    .messages
                    .push(expected.clone()),
                2 => malformed.conversations.get_mut(&f.a).unwrap().account = f.b,
                _ => malformed.append(f.b, expected.clone()).map(|_| ()).unwrap(),
            }
            let snapshot = serde_json::to_vec(&malformed).unwrap();
            let result = Err(Error::DotChallenge);
            assert_eq!(
                malformed.current_dot_text_challenge_account(
                    &f.creds,
                    &pin,
                    leases.get(&f.a),
                    &claimed,
                    &result
                ),
                None
            );
            assert!(
                f.store
                    .finish_dot_text_message(
                        &mut malformed,
                        &f.creds,
                        &mut leases,
                        &pin,
                        &claimed,
                        result
                    )
                    .is_err()
            );
            assert_eq!(serde_json::to_vec(&malformed).unwrap(), snapshot);
            assert_eq!(std::fs::read(f.store.path()).unwrap(), before);
            assert!(Arc::ptr_eq(leases.get(&f.a).unwrap(), &own));
        }
        let mut f = Fixture::new();
        let pin = WorkerRoutePin::capture(&f.state, &f.creds, f.a, RouteUse::Direct).unwrap();
        let dispatch = f
            .store
            .claim_due(&mut f.state, f.sid, 60_000, false, true)
            .unwrap()
            .unwrap();
        let mut leases = BTreeMap::from([(f.a, pin.cancellation())]);
        let before = std::fs::read(f.store.path()).unwrap();
        assert!(
            f.store
                .finish_dot_text_message(
                    &mut f.state,
                    &f.creds,
                    &mut leases,
                    &pin,
                    &dispatch.message,
                    Err(Error::DotChallenge)
                )
                .is_err()
        );
        assert_eq!(std::fs::read(f.store.path()).unwrap(), before);
        assert!(leases.contains_key(&f.a));
    }

    #[test]
    fn exact_prior_cas_failure_leaves_original_sending_and_lease_for_recovery() {
        let mut f = Fixture::new();
        let (pin, expected, mut leases) = f.start();
        let mut newer = f.state.clone();
        newer.account_mut(f.b).unwrap().name = "newer".into();
        f.store.save(&newer).unwrap();
        let durable = std::fs::read(f.store.path()).unwrap();
        let state = serde_json::to_vec(&f.state).unwrap();
        let error = Err(Error::DotChallenge);
        assert_eq!(
            f.state.current_dot_text_challenge_account(
                &f.creds,
                &pin,
                leases.get(&f.a),
                &expected,
                &error
            ),
            Some(f.a)
        );
        assert!(
            f.store
                .finish_dot_text_message(
                    &mut f.state,
                    &f.creds,
                    &mut leases,
                    &pin,
                    &expected,
                    error
                )
                .is_err()
        );
        assert_eq!(std::fs::read(f.store.path()).unwrap(), durable);
        assert_eq!(serde_json::to_vec(&f.state).unwrap(), state);
        assert!(Arc::ptr_eq(leases.get(&f.a).unwrap(), &pin.cancellation()));
    }

    #[test]
    fn shared_unsent_completion_never_resurrects_consumed_queue() {
        for stale in [false, true] {
            let mut f = Fixture::new();
            let id = f
                .store
                .enqueue_dot_unsent(&mut f.state, f.a, &f.creds, "queued literal".into())
                .unwrap();
            let next = f
                .store
                .enqueue_dot_unsent(&mut f.state, f.a, &f.creds, "next retained".into())
                .unwrap();
            let pin = WorkerRoutePin::capture(&f.state, &f.creds, f.a, RouteUse::Direct).unwrap();
            let review = f.state.preview_dot_unsent(f.a, &f.creds).unwrap();
            let claim = f
                .store
                .claim_dot_unsent(
                    &mut f.state,
                    &f.creds,
                    &review,
                    review.approval_sha256(),
                    false,
                )
                .unwrap();
            assert_eq!(claim.message().id, id);
            assert_eq!(claim.target(), pin.account());
            assert!(claim.matches_credential(&f.creds));
            let queue = f.state.dot_unsent.clone();
            assert_eq!(queue.items()[0].id(), next);
            let mut leases = BTreeMap::from([(f.a, pin.cancellation())]);
            if stale {
                f.creds.set(f.a, "new-generation".into()).unwrap();
            }
            let report = f
                .store
                .finish_dot_text_message(
                    &mut f.state,
                    &f.creds,
                    &mut leases,
                    &pin,
                    claim.message(),
                    Err(Error::DotChallenge),
                )
                .unwrap();
            assert_eq!(report.challenge_account, (!stale).then_some(f.a));
            assert_eq!(report.delivery, Delivery::Unknown);
            assert_eq!(f.state.dot_unsent, queue);
            assert_eq!(f.state.messages(f.a)[0].id, id);
            assert_eq!(f.state.messages(f.a)[0].delivery, Delivery::Unknown);
            assert!(leases.is_empty());
            let before = std::fs::read(f.store.path()).unwrap();
            assert!(
                f.store
                    .finish_dot_text_message(
                        &mut f.state,
                        &f.creds,
                        &mut leases,
                        &pin,
                        claim.message(),
                        Err(Error::DotChallenge)
                    )
                    .is_err()
            );
            assert_eq!(std::fs::read(f.store.path()).unwrap(), before);
        }
    }
}
