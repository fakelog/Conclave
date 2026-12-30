//! Pure, ephemeral Direct option-card display projection. No credential
//! lookup, local claim, transport or remote outcome inference.
use super::{OptionSendState, Record, identities, option_inspect_candidate};
use crate::{
    Account, Id, Message, Snapshot,
    dot_option_picker::current_direct_picker_ids,
    room_dispatch_fence::{dot_alias, require_direct_write_idle},
};
use std::collections::{BTreeMap, BTreeSet};

/// Only a UI affordance or the existing *local* reservation state. Neither
/// establishes that the provider accepted an option or answered a question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionSendCardState {
    Available,
    Recorded(OptionSendState),
}

pub struct DirectOptionCards {
    picker_ids: BTreeSet<Id>,
    send_states: BTreeMap<Id, OptionSendCardState>,
}
impl DirectOptionCards {
    pub fn into_parts(self) -> (BTreeSet<Id>, BTreeMap<Id, OptionSendCardState>) {
        (self.picker_ids, self.send_states)
    }
}

/// Shared local row predicate for the choice review and its display-only
/// affordance. Exact provenance, uniqueness, active owner, route/credential
/// and the durable Store transaction remain separate gates.
pub(super) fn candidate(account: &Account, message: &Message) -> bool {
    option_inspect_candidate(account, message)
        && message
            .dot_observation
            .as_ref()
            .is_some_and(|o| o.unsupported_widget_entries.is_none_or(|count| count == 0))
}

#[derive(Clone, Copy, Default)]
enum Match<'a> {
    #[default]
    None,
    One(&'a Record),
    Ambiguous,
}
impl<'a> Match<'a> {
    fn observe(&mut self, record: &'a Record) {
        *self = match *self {
            Self::None => Self::One(record),
            Self::One(_) | Self::Ambiguous => Self::Ambiguous,
        };
    }
    fn status(self, other: Self) -> Option<OptionSendState> {
        match (self, other) {
            (Self::None, Self::None) => None,
            (Self::One(r), Self::None) | (Self::None, Self::One(r)) => Some(r.state),
            (Self::One(a), Self::One(b)) if std::ptr::eq(a, b) => Some(a.state),
            _ => Some(OptionSendState::Unknown),
        }
    }
}
fn card_state(
    account: &Account,
    row: &Message,
    recorded: Option<OptionSendState>,
    available: bool,
) -> Option<OptionSendCardState> {
    if let Some(state) = recorded {
        Some(OptionSendCardState::Recorded(state))
    } else if available && candidate(account, row) {
        Some(OptionSendCardState::Available)
    } else {
        None
    }
}

/// Compute both picker eligibility and selection affordance from one
/// immutable raw Snapshot. Include historical local reservations even
/// when the current card has an observed selection/closure; an observed
/// selection never clears the reservation or proves who sent it.
pub fn direct_option_cards(state: &Snapshot, account: Id) -> DirectOptionCards {
    let picker_ids = current_direct_picker_ids(state, account);
    let mut send_states = BTreeMap::new();
    if picker_ids.is_empty() {
        return DirectOptionCards {
            picker_ids,
            send_states,
        };
    }
    let Ok(owner) = state.account(account) else {
        return DirectOptionCards {
            picker_ids,
            send_states,
        };
    };
    let journal = &state.option_send_journal;
    let available = cfg!(target_os = "linux")
        && journal.len() < super::MAX_OPTION_ATTEMPTS
        && require_direct_write_idle(state, account).is_ok()
        && !state.accounts.iter().any(|other| dot_alias(owner, other));
    let rows = state
        .messages(account)
        .iter()
        .filter(|row| picker_ids.contains(&row.id));

    if journal.is_empty() || picker_ids.len() == 1 {
        // No hashing for empty journal; preserve sparse one-card scan.
        for row in rows {
            let recorded = if journal.is_empty() {
                None
            } else {
                journal.recorded_state(owner, row)
            };
            if let Some(status) = card_state(owner, row, recorded, available) {
                send_states.insert(row.id, status);
            }
        }
        return DirectOptionCards {
            picker_ids,
            send_states,
        };
    }

    // Index only candidate identities. Scan every historical reservation
    // exactly once; matching ambiguous/duplicate keys fail to Unknown just
    // as the singleton would. Borrow entries, never labels or row bodies.
    let keys: Vec<_> = rows
        .filter_map(|row| {
            identities(owner, row)
                .ok()
                .map(|(room, profile)| (row, room, profile))
        })
        .collect();
    let mut room_matches: BTreeMap<_, Match<'_>> = keys
        .iter()
        .map(|(_, room, _)| (room.as_str(), Match::None))
        .collect();
    let mut profile_matches: BTreeMap<_, Match<'_>> = keys
        .iter()
        .map(|(_, _, profile)| (profile.as_str(), Match::None))
        .collect();
    for record in &journal.records {
        if let Some(found) = room_matches.get_mut(record.room_question.as_str()) {
            found.observe(record);
        }
        if let Some(found) = profile_matches.get_mut(record.profile_question.as_str()) {
            found.observe(record);
        }
    }
    for (row, room, profile) in &keys {
        let recorded = room_matches
            .get(room.as_str())
            .copied()
            .unwrap_or_default()
            .status(
                profile_matches
                    .get(profile.as_str())
                    .copied()
                    .unwrap_or_default(),
            );
        if let Some(status) = card_state(owner, row, recorded, available) {
            send_states.insert(row.id, status);
        }
    }
    DirectOptionCards {
        picker_ids,
        send_states,
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use crate::{
        Credentials, Delivery, Provider, Role, Store,
        dot_option_inspect::OptionInspectReview,
        dot_option_picker::{ObservedSelection, PassiveOptionPicker, current_direct_picker},
        dot_option_send::OptionSendReview,
    };
    use serde_json::json;

    fn fixture(count: usize, cards: usize) -> (Snapshot, Credentials, Account) {
        let mut account =
            Account::new("Fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        account.remote_profile = Some("fixture-profile".into());
        account.remote_room = Some("fixture-room".into());
        account.dot_account_id = Some("fixture-option-workspace".into());
        let proof = crate::dot_room_proof::live_fixture(&account);
        let mut state = Snapshot::default();
        state.add_account(account.clone()).unwrap();
        for i in 0..count {
            let mut raw = json!({
                "id":format!("question-{i}"), "room_id":"fixture-room",
                "account_id":"fixture-option-workspace","account_user_id":"fixture-dot-member",
                "created_at":"2026-01-01T00:00:00.000000001Z",
                "content":{"text":"Choose a shade"}
            });
            if i < cards {
                raw["message_metadata"] =
                    json!({"option_picker":{"options":["Blue","Green"],"selected":null}});
            }
            let m = crate::dot::verified_live_message(&proof, &raw).unwrap();
            state.append(account.id, m).unwrap();
        }
        let mut credentials = Credentials::default();
        credentials
            .set(account.id, "synthetic-option-inspect-token".into())
            .unwrap();
        (state, credentials, account)
    }

    fn compare(
        state: &Snapshot,
        creds: &Credentials,
        account: Id,
    ) -> (BTreeSet<Id>, BTreeMap<Id, OptionSendCardState>) {
        let mut ids = BTreeSet::new();
        let mut states = BTreeMap::new();
        if let Ok(owner) = state.account(account) {
            for row in state.messages(account) {
                if current_direct_picker(state, account, row.id).is_none() {
                    continue;
                }
                ids.insert(row.id);
                // Independent singleton oracle uses actual existing review
                // eligibility with synthetic valid credentials.
                if let Some(recorded) = state.option_send_journal.recorded_state(owner, row) {
                    states.insert(row.id, OptionSendCardState::Recorded(recorded));
                } else if OptionSendReview::prepare(state, creds, account, row.id, 0).is_ok() {
                    states.insert(row.id, OptionSendCardState::Available);
                }
            }
        }
        let actual = direct_option_cards(state, account).into_parts();
        assert_eq!(actual.0, ids);
        assert_eq!(actual.1, states);
        actual
    }

    #[test]
    fn combined_sparse_dense_exact_picker_and_available_projection() {
        for (rows, cards) in [(0, 0), (16, 0), (64, 1), (64, 2), (128, 16), (128, 128)] {
            let (state, creds, account) = fixture(rows, cards);
            let before = serde_json::to_vec(&state).unwrap();
            let (ids, states) = compare(&state, &creds, account.id);
            assert_eq!(ids.len(), cards);
            assert_eq!(states.len(), cards);
            assert!(
                states
                    .values()
                    .all(|s| *s == OptionSendCardState::Available)
            );
            assert_eq!(serde_json::to_vec(&state).unwrap(), before);
            // The projection deliberately does not inspect session credentials:
            // an absent credential only disables actual review/GUI admission.
            assert_eq!(
                direct_option_cards(&state, account.id).into_parts(),
                (ids, states)
            );
            assert!(
                direct_option_cards(&state, Id::new_v4())
                    .into_parts()
                    .0
                    .is_empty()
            );
        }
    }

    #[test]
    fn mixed_local_eligibility_never_widens_existing_picker_or_review() {
        let (mut state, creds, account) = fixture(64, 32);
        let rows = &mut state.conversations.get_mut(&account.id).unwrap().messages;
        let ids: Vec<_> = rows.iter().map(|r| r.id).collect();
        rows[0]
            .dot_observation
            .as_mut()
            .unwrap()
            .unsupported_widget_entries = Some(1);
        rows[1].dot_observation.as_mut().unwrap().option_picker =
            Some(PassiveOptionPicker::Unsupported);
        rows[2].dot_observation.as_mut().unwrap().option_picker =
            Some(PassiveOptionPicker::Observed {
                labels: vec!["Blue".into(), "Green".into()],
                selection: ObservedSelection::Closed,
            });
        rows[3].dot_observation.as_mut().unwrap().option_picker =
            Some(PassiveOptionPicker::Observed {
                labels: vec!["Blue".into(), "Green".into()],
                selection: ObservedSelection::Answered { index: 1 },
            });
        rows[4].dot_observation.as_mut().unwrap().option_picker_only = true;
        rows[5].created_at_ms += 1;
        rows[6].role = Role::User;
        rows[7].delivery = Delivery::Unknown;
        rows[32].id = ids[8];
        rows[33].remote_id = rows[9].remote_id.clone();
        let (pickers, states) = compare(&state, &creds, account.id);
        for id in ids.iter().take(4) {
            assert!(pickers.contains(id));
            assert!(!states.contains_key(id));
        }
        for id in ids.iter().take(10).skip(4) {
            assert!(!pickers.contains(id));
        }
        assert_eq!(states.get(&ids[10]), Some(&OptionSendCardState::Available));

        let mut alias = account.clone();
        alias.id = Id::new_v4();
        state.accounts.push(alias);
        assert!(compare(&state, &creds, account.id).1.is_empty());
        let (mut state, creds, account) = fixture(4, 4);
        state.account_mut(account.id).unwrap().dot_account_id = None;
        let (ids, states) = compare(&state, &creds, account.id);
        assert_eq!(ids.len(), 4);
        assert!(states.is_empty());
        state
            .create_owned_room("Fixture group", vec![account.id], crate::RoomMode::Manual)
            .unwrap();
        assert!(compare(&state, &creds, account.id).0.is_empty());
    }

    fn no_selection_fixture(
        account: &Account,
        row: &Message,
        creds: &Credentials,
    ) -> crate::dot_option_inspect::QuestionObservation {
        use std::{
            io::{BufRead, BufReader, Write},
            net::TcpListener,
            sync::atomic::AtomicBool,
            time::{Duration, Instant},
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let root = url::Url::parse(&format!(
            "http://{}/backend-api",
            listener.local_addr().unwrap()
        ))
        .unwrap();
        let card = json!({"id":"question-0","room_id":"fixture-room",
            "account_id":"fixture-option-workspace","account_user_id":"fixture-dot-member",
            "created_at":"2026-01-01T00:00:00.000000001Z","content":{"text":"Choose a shade"},
            "message_metadata":{"option_picker":{"options":["Blue","Green"],"selected":null}}
        });
        let steps = [
            (
                "/backend-api/tbo/fixture-profile",
                json!({"id":"fixture-profile","display_name":"Fixture","messaging_room_id":"fixture-room","status":"active"}),
            ),
            (
                "/backend-api/messaging/rooms/fixture-room",
                json!({"id":"fixture-room","type":"DM","app_source":"chatgpt:messaging","aeon_id":"fixture-profile","members":[{"account_user_id":"fixture-dot-member","aeon_id":"fixture-profile"},{"account_user_id":"fixture-human"}]}),
            ),
            (
                "/backend-api/messaging/rooms/fixture-room/messages?limit=32&around=question-0",
                json!({"items":[card.clone()]}),
            ),
            (
                "/backend-api/messaging/rooms/fixture-room/messages?limit=32&reply_root_message_id=question-0",
                json!({"items":[],"prev_cursor":null}),
            ),
            (
                "/backend-api/messaging/rooms/fixture-room/messages?limit=32&around=question-0",
                json!({"items":[card]}),
            ),
        ];
        let server = std::thread::spawn(move || {
            for (path, body) in steps {
                let deadline = Instant::now() + Duration::from_secs(10);
                let mut stream = loop {
                    match listener.accept() {
                        Ok((stream, _)) => break stream,
                        Err(e)
                            if e.kind() == std::io::ErrorKind::WouldBlock
                                && Instant::now() < deadline =>
                        {
                            std::thread::sleep(Duration::from_millis(2))
                        }
                        Err(e) => panic!("missing loopback inspection: {e}"),
                    }
                };
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut reader = BufReader::new(&mut stream);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                assert_eq!(line.trim(), format!("GET {path} HTTP/1.1"));
                loop {
                    line.clear();
                    assert!(reader.read_line(&mut line).unwrap() > 0);
                    if line == "\r\n" {
                        break;
                    }
                }
                let bytes = serde_json::to_vec(&body).unwrap();
                write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",bytes.len()).unwrap();
                stream.write_all(&bytes).unwrap();
            }
            std::thread::sleep(Duration::from_millis(60));
            assert!(listener.accept().is_err());
        });
        let secret = creds.get(account.id).unwrap();
        let adapter = crate::Adapter::for_account(account).unwrap();
        let result = crate::dot::read_option_question_fixture(
            &adapter,
            account,
            &secret,
            row,
            &AtomicBool::new(false),
            &|| Ok(()),
            root,
        )
        .unwrap();
        server.join().unwrap();
        result
    }

    #[test]
    fn durable_attempt_remains_recorded_after_restart_read_review_and_passive_selection() {
        let (mut state, creds, account) = fixture(4, 4);
        let first = state.messages(account.id)[0].id;
        let second = state.messages(account.id)[1].id;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let review = OptionSendReview::prepare(&state, &creds, account.id, first, 1).unwrap();
        let nonce = review.id();
        let claim = store
            .claim_option_selection(&mut state, &creds, review, nonce, true, &BTreeSet::new())
            .unwrap();
        let (_, states) = compare(&state, &creds, account.id);
        assert_eq!(
            states,
            BTreeMap::from([(
                first,
                OptionSendCardState::Recorded(OptionSendState::Claimed)
            )])
        );
        drop(claim);
        drop(store);
        let store = Store::new(path).lock().unwrap();
        let mut state = store.load().unwrap();
        store.save(&state).unwrap();
        let (_, states) = compare(&state, &creds, account.id);
        assert_eq!(
            states.get(&first),
            Some(&OptionSendCardState::Recorded(OptionSendState::Unknown))
        );
        assert_eq!(states.get(&second), Some(&OptionSendCardState::Available));

        // Preparing/confirming a read-only inspection remains allowed;
        // its typed observation is ephemeral and has no journal mutation.
        // No transport is invoked by preparation itself.
        let before = serde_json::to_vec(&state.option_send_journal).unwrap();
        let inspect = OptionInspectReview::prepare(&state, &creds, account.id, first).unwrap();
        let nonce = inspect.id();
        let worker = inspect
            .confirm(&state, &creds, nonce, true)
            .unwrap()
            .into_worker(&state, &creds)
            .unwrap();
        drop(worker);
        // Exercise the exact existing verified parser on an isolated
        // synthetic loopback read returning no observed selection.
        let observed = no_selection_fixture(&account, &state.messages(account.id)[0], &creds);
        assert_eq!(
            observed,
            crate::dot_option_inspect::QuestionObservation::NoSelectionObservedInCheckedReplies
        );
        assert_eq!(
            serde_json::to_vec(&state.option_send_journal).unwrap(),
            before
        );

        for selection in [
            ObservedSelection::NoSelectionObserved,
            ObservedSelection::Answered { index: 1 },
            ObservedSelection::Closed,
        ] {
            let row = &mut state.conversations.get_mut(&account.id).unwrap().messages[0];
            row.dot_observation.as_mut().unwrap().option_picker =
                Some(PassiveOptionPicker::Observed {
                    labels: vec!["Blue".into(), "Green".into()],
                    selection,
                });
            let (ids, states) = compare(&state, &creds, account.id);
            assert!(ids.contains(&first));
            assert_eq!(
                states.get(&first),
                Some(&OptionSendCardState::Recorded(OptionSendState::Unknown))
            );
            assert!(OptionSendReview::prepare(&state, &creds, account.id, first, 0).is_err());
            store.save(&state).unwrap();
            assert_eq!(
                serde_json::to_vec(&state.option_send_journal).unwrap(),
                before
            );
        }
    }

    #[test]
    fn digest_ambiguity_and_unrelated_malformed_records_match_singleton() {
        let (mut state, creds, account) = fixture(8, 8);
        let first = state.messages(account.id)[0].id;
        let second = state.messages(account.id)[1].id;
        let mut prior =
            super::super::Record::capture(&state, &account, first, 0, Id::new_v4(), 1).unwrap();
        prior.state = OptionSendState::Unknown;
        let mut same = prior.clone();
        // Deliberately malformed duplicate of matching room identity only;
        // the exact singleton considers multiple hits ambiguous Unknown.
        same.request = Id::new_v4();
        same.profile_question = "f".repeat(64);
        state.option_send_journal.records.push(same);
        prior.state = OptionSendState::Claimed;
        state.option_send_journal.records.push(prior);
        let mut unrelated =
            super::super::Record::capture(&state, &account, second, 0, Id::new_v4(), 1).unwrap();
        unrelated.room_question = "invalid".into();
        unrelated.profile_question = "other-invalid".into();
        unrelated.state = OptionSendState::Unknown;
        state.option_send_journal.records.push(unrelated);
        let (_, states) = compare(&state, &creds, account.id);
        assert_eq!(
            states.get(&first),
            Some(&OptionSendCardState::Recorded(OptionSendState::Unknown))
        );
        assert!(!states.contains_key(&second)); // malformed active record still blocks local write access
        // Same record matching both digests must not be counted twice.
        state.option_send_journal.records.remove(0);
        let (_, states) = compare(&state, &creds, account.id);
        assert_eq!(
            states.get(&first),
            Some(&OptionSendCardState::Recorded(OptionSendState::Claimed))
        );
        // Also exercise the one-card singleton path with a duplicate
        // historical identity and distant ordinary retained rows.
        let mut duplicate = state.option_send_journal.records[0].clone();
        duplicate.request = Id::new_v4();
        duplicate.state = OptionSendState::Unknown;
        state.option_send_journal.records.push(duplicate);
        for row in state
            .conversations
            .get_mut(&account.id)
            .unwrap()
            .messages
            .iter_mut()
            .skip(1)
        {
            row.dot_observation.as_mut().unwrap().option_picker = None;
        }
        let (ids, states) = compare(&state, &creds, account.id);
        assert_eq!(ids, BTreeSet::from([first]));
        assert_eq!(
            states.get(&first),
            Some(&OptionSendCardState::Recorded(OptionSendState::Unknown))
        );
    }
}
