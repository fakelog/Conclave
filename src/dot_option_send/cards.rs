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
    let available = journal.len() < super::MAX_OPTION_ATTEMPTS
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
