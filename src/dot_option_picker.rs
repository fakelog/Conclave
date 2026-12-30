//! Bounded passive observation of native Dot question options. Independently
//! inspected wire facts: beeper/chatgpt-dots a0b5a40f, pkg/chatgpt/interactions.go
//! OptionPicker; pkg/connector/confirmations.go option status. No answer path,
//! response payload, schema, tool command, or authority is retained.
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const OPTION_PICKER_NOTICE: &str = "[Option picker observed]";
pub(crate) const OPTION_PICKER_CLEARED_NOTICE: &str = "[Option picker no longer observed]";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ObservedSelection {
    /// No selection was included on this observed card. A separate reply
    /// may already exist; this is not an assertion that an answer is due.
    NoSelectionObserved,
    Answered {
        index: u8,
    },
    Closed,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum PassiveOptionPicker {
    Cleared,
    Unsupported,
    Observed {
        labels: Vec<String>,
        selection: ObservedSelection,
    },
}
impl PassiveOptionPicker {
    pub fn validate(&self) -> Result<()> {
        if let Self::Observed { labels, selection } = self {
            // The native strings double as choice values. Keep only the
            // narrow passive label profile already used by elicitation;
            // never retain a partial list or any unknown fields.
            if !crate::dot_elicitation::labels_safe(labels)
                || labels.iter().any(|label| label.contains('\n'))
                || matches!(selection, ObservedSelection::Answered { index } if usize::from(*index) >= labels.len())
            {
                return Err(Error::Protocol);
            }
        }
        Ok(())
    }
    pub fn display_lines(&self) -> Vec<String> {
        if self.validate().is_err() {
            return Vec::new();
        }
        match self {
            Self::Cleared => Vec::new(),
            Self::Unsupported => {
                vec!["Option picker unavailable or ambiguous (not interactive)".into()]
            }
            Self::Observed { labels, selection } => {
                let status = match selection {
                    ObservedSelection::NoSelectionObserved => {
                        "No selection observed on this card".into()
                    }
                    ObservedSelection::Answered { index } => {
                        format!("Observed answer: option {}", usize::from(*index) + 1)
                    }
                    ObservedSelection::Closed => "Observed closed question".into(),
                };
                let mut lines = vec!["Observed option picker (read-only)".into(), status];
                lines.extend(
                    labels
                        .iter()
                        .enumerate()
                        .map(|(i, label)| format!("Option {}: {label}", i + 1)),
                );
                lines
            }
        }
    }
}

fn observe(raw: &Value) -> Option<PassiveOptionPicker> {
    let object = raw.as_object()?;
    if object
        .keys()
        .any(|key| !matches!(key.as_str(), "options" | "selected"))
    {
        return None;
    }
    let items = object.get("options")?.as_array()?;
    // Bound before copying. The shared literal-label validator additionally
    // checks total per-label size, uniqueness and unsafe token/markup forms.
    if items.is_empty() || items.len() > crate::dot_elicitation::MAX_CHOICES {
        return None;
    }
    let labels = items
        .iter()
        .map(|v| {
            v.as_str()
                .filter(|s| s.len() <= crate::dot_elicitation::MAX_LABEL)
                .map(str::to_owned)
        })
        .collect::<Option<Vec<_>>>()?;
    let selection = match object.get("selected") {
        None | Some(Value::Null) => ObservedSelection::NoSelectionObserved,
        Some(v) => match v.as_i64()? {
            -1 => ObservedSelection::Closed,
            n if n >= 0 && n < labels.len() as i64 => ObservedSelection::Answered {
                index: u8::try_from(n).ok()?,
            },
            _ => return None,
        },
    };
    let observation = PassiveOptionPicker::Observed { labels, selection };
    observation.validate().ok()?;
    Some(observation)
}
/// Caller must prove the exact assistant actor. Only the documented native
/// metadata key is inspected; absence is omission, explicit null is clear.
pub(crate) fn parse(v: &Value) -> Option<PassiveOptionPicker> {
    let raw = v
        .get("message_metadata")?
        .as_object()?
        .get("option_picker")?;
    if raw.is_null() {
        Some(PassiveOptionPicker::Cleared)
    } else {
        Some(observe(raw).unwrap_or(PassiveOptionPicker::Unsupported))
    }
}

/// With no strictly newer edit revision, never turn a terminal observation
/// into an open-looking card, mix differing option definitions, or revive a
/// cleared/unsupported card. Explicit null/malformed values hide all labels.
/// The result describes observed metadata only, not present answerability.
pub(crate) fn merge(
    prior: Option<&PassiveOptionPicker>,
    incoming: Option<&PassiveOptionPicker>,
    old_revision: Option<u64>,
    new_revision: Option<u64>,
) -> Option<PassiveOptionPicker> {
    use ObservedSelection::NoSelectionObserved;
    use PassiveOptionPicker::{Cleared, Observed, Unsupported};
    let Some(new) = incoming else {
        return prior.cloned();
    };
    let Some(old) = prior else {
        return Some(new.clone());
    };
    if matches!((old_revision,new_revision),(Some(old),Some(new)) if new<old) {
        return Some(old.clone());
    }
    if old == new
        || matches!(new, Cleared | Unsupported)
        || matches!((old_revision,new_revision),(Some(old),Some(new)) if new>old)
    {
        return Some(new.clone());
    }
    match (old, new) {
        (Cleared | Unsupported, _) => Some(old.clone()),
        (
            Observed {
                labels: old_labels,
                selection: old_status,
            },
            Observed {
                labels: new_labels,
                selection: new_status,
            },
        ) if old_labels == new_labels => match (old_status, new_status) {
            (NoSelectionObserved, _) => Some(new.clone()),
            (_, NoSelectionObserved) => Some(old.clone()),
            _ => Some(Unsupported),
        },
        _ => Some(Unsupported),
    }
}

fn direct_picker_scope(
    state: &crate::Snapshot,
    account: crate::Id,
) -> Option<(&str, &[crate::Message])> {
    let active = state
        .active_account(account, crate::active_route::RouteUse::Direct)
        .ok()?;
    let owner = active.account();
    if owner.provider != crate::Provider::Dot
        || owner
            .remote_profile
            .as_deref()
            .is_none_or(|p| !crate::dot::valid_id(p))
    {
        return None;
    }
    let room = owner
        .remote_room
        .as_deref()
        .filter(|room| crate::dot::valid_id(room))?;
    let conversation = state.conversations.get(&account)?;
    if conversation.account != account {
        return None;
    }
    Some((room, &conversation.messages))
}

fn picker_row<'a>(
    room: &str,
    message: &'a crate::Message,
) -> Option<(&'a str, &'a PassiveOptionPicker)> {
    if message.role != crate::Role::Assistant
        || message.member.is_some()
        || message.delivery != crate::Delivery::Accepted
    {
        return None;
    }
    let metadata = message.dot_observation.as_ref()?;
    let picker = metadata.option_picker.as_ref()?;
    if metadata.option_picker_only
        || matches!(picker, PassiveOptionPicker::Cleared)
        || metadata.validate().is_err()
    {
        return None;
    }
    let remote = message
        .remote_id
        .as_deref()
        .filter(|r| crate::dot::valid_id(r))?;
    crate::dot_observation::verified_created_at_ns(message, room)?;
    Some((remote, picker))
}

fn single_picker<'a>(
    state: &crate::Snapshot,
    account: crate::Id,
    room: &str,
    all: &'a [crate::Message],
    row: crate::Id,
) -> Option<&'a PassiveOptionPicker> {
    let mut exact = all.iter().filter(|message| message.id == row);
    let message = exact.next()?;
    if exact.next().is_some() {
        return None;
    }
    let (remote, picker) = picker_row(room, message)?;
    if all
        .iter()
        .filter(|m| m.remote_id.as_deref() == Some(remote))
        .count()
        != 1
        || state.dot_message_deleted_at(account, remote).is_some()
    {
        return None;
    }
    Some(picker)
}

/// Resolve the passive card afresh from the exact active Direct owner and
/// its currently retained unique row. No lookup in groups/saved sessions,
/// never expose a legacy guessed actor/date or a remotely deleted row.
pub fn current_direct_picker(
    state: &crate::Snapshot,
    account: crate::Id,
    row: crate::Id,
) -> Option<&PassiveOptionPicker> {
    let (room, all) = direct_picker_scope(state, account)?;
    single_picker(state, account, room, all, row)
}

/// Display-only eligibility projection for the same immutable Direct
/// transcript as current_direct_picker. It copies no labels and confers no
/// authority. Rebuild from the raw current Snapshot, not projected rows:
/// even an ineligible or masked duplicate invalidates the matching card.
pub fn current_direct_picker_ids(
    state: &crate::Snapshot,
    account: crate::Id,
) -> BTreeSet<crate::Id> {
    let Some((room, all)) = direct_picker_scope(state, account) else {
        return BTreeSet::new();
    };
    let mut candidates = all.iter().filter(|message| {
        message
            .dot_observation
            .as_ref()
            .is_some_and(|metadata| metadata.option_picker.is_some())
    });
    let Some(first) = candidates.next() else {
        return BTreeSet::new();
    };
    if candidates.next().is_none() {
        return single_picker(state, account, room, all, first.id)
            .map(|_| first.id)
            .into_iter()
            .collect();
    }

    // Count every retained row, not just eligible ones. An unrelated
    // duplicate does not invalidate other cards; a matching duplicate does.
    let mut local = BTreeMap::new();
    let mut remote = BTreeMap::new();
    for message in all {
        let count = local.entry(message.id).or_insert(0u8);
        *count = (*count + 1).min(2);
        if let Some(id) = message.remote_id.as_deref() {
            let count = remote.entry(id).or_insert(0u8);
            *count = (*count + 1).min(2);
        }
    }
    let deleted = state.dot_direct_deletion_index(account);
    all.iter()
        .filter_map(|message| {
            if local.get(&message.id) != Some(&1) {
                return None;
            }
            let (id, _) = picker_row(room, message)?;
            (remote.get(id) == Some(&1) && !deleted.contains(id)).then_some(message.id)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dot_observation::DotObservationMetadata;
    use serde_json::json;
    fn wire(picker: Value) -> Value {
        json!({"message_metadata":{"option_picker":picker}})
    }
    fn card(selection: ObservedSelection) -> PassiveOptionPicker {
        PassiveOptionPicker::Observed {
            labels: vec!["First option".into(), "Second option".into()],
            selection,
        }
    }
    #[test]
    fn native_picker_exact_field_and_tri_state_bounds() {
        use ObservedSelection::*;
        use PassiveOptionPicker::*;
        assert_eq!(parse(&json!({})), None);
        assert_eq!(
            parse(&json!({"metadata":{"option_picker":{"options":["First option"]}}})),
            None
        );
        assert_eq!(parse(&json!({"message_metadata":{"other":1}})), None);
        assert_eq!(parse(&wire(Value::Null)), Some(Cleared));
        for (selected, expected) in [
            (Value::Null, NoSelectionObserved),
            (json!(0), Answered { index: 0 }),
            (json!(1), Answered { index: 1 }),
            (json!(-1), Closed),
        ] {
            assert_eq!(
                parse(&wire(
                    json!({"options":["First option","Second option"],"selected":selected})
                )),
                Some(card(expected))
            );
        }
        assert_eq!(
            parse(&wire(json!({"options":["First option","Second option"]}))),
            Some(card(NoSelectionObserved))
        );
        for value in [json!(true), json!(-2), json!(2), json!(0.5), json!("1")] {
            assert_eq!(
                parse(&wire(
                    json!({"options":["First option","Second option"],"selected":value})
                )),
                Some(Unsupported)
            );
        }
        for raw in [
            json!({"selection":0}),
            json!({"options":["Safe"],"action":"NEVER_RETAIN_ACTION"}),
            json!({"options":["Safe","safe"]}),
            json!({"options":["https://invalid.invalid/secret"]}),
            json!({"options":["Safe\nInjected"]}),
            json!({"options":["\u{202e}unsafe"]}),
            json!({"options":[" "]}),
            json!({"options":[]}),
            json!({"options":["x".repeat(129)]}),
            json!({"options":["a","b","c","d","e","f","g","h","i"]}),
        ] {
            let state = parse(&wire(raw)).unwrap();
            assert_eq!(state, Unsupported);
            assert!(
                !serde_json::to_string(&state)
                    .unwrap()
                    .contains("NEVER_RETAIN")
            );
        }
        assert!(
            card(NoSelectionObserved)
                .display_lines()
                .iter()
                .any(|s| s == "No selection observed on this card")
        );
    }
    #[test]
    fn ambiguous_order_does_not_revive_labels_or_regress_terminal_observation() {
        use ObservedSelection::*;
        use PassiveOptionPicker::*;
        let open = card(NoSelectionObserved);
        let selected = card(Answered { index: 0 });
        let other = card(Answered { index: 1 });
        assert_eq!(merge(Some(&open), None, Some(5), None), Some(open.clone()));
        assert_eq!(
            merge(Some(&selected), Some(&open), Some(5), Some(4)),
            Some(selected.clone())
        );
        assert_eq!(
            merge(Some(&selected), Some(&open), Some(5), None),
            Some(selected.clone())
        );
        assert_eq!(
            merge(Some(&open), Some(&selected), Some(5), Some(5)),
            Some(selected.clone())
        );
        assert_eq!(
            merge(Some(&selected), Some(&other), Some(5), Some(5)),
            Some(Unsupported)
        );
        assert_eq!(
            merge(Some(&selected), Some(&other), Some(5), Some(6)),
            Some(other.clone())
        );
        let changed = Observed {
            labels: vec!["Different".into()],
            selection: NoSelectionObserved,
        };
        assert_eq!(
            merge(Some(&open), Some(&changed), None, Some(5)),
            Some(Unsupported)
        );
        assert_eq!(
            merge(Some(&selected), Some(&Cleared), Some(5), None),
            Some(Cleared)
        );
        assert_eq!(
            merge(Some(&Cleared), Some(&open), Some(5), Some(5)),
            Some(Cleared)
        );
        assert_eq!(
            merge(Some(&Cleared), Some(&open), Some(5), Some(6)),
            Some(open)
        );
    }
    fn stamped_message() -> crate::Message {
        let mut message = crate::Message::new(
            crate::Role::Assistant,
            "Question".into(),
            None,
            crate::Delivery::Accepted,
        )
        .unwrap();
        message.remote_id = Some("fixture-option-row".into());
        message.created_at_ms = 1000;
        crate::dot_observation::record_verified_created_at(
            &mut message,
            "fixture-room",
            1_000_000_000,
        )
        .unwrap();
        message
    }
    #[test]
    fn elicitation_precedence_clears_sparse_picker_without_revival() {
        let mut before = stamped_message().dot_observation.unwrap();
        before.turn_metadata_observed = true;
        before.updated_at_ns = Some(4);
        before
            .observe_option_picker(Some(card(ObservedSelection::NoSelectionObserved)))
            .unwrap();
        let elicitation = DotObservationMetadata {
            elicitation: Some(crate::dot_elicitation::PassiveElicitation::Unsupported),
            updated_at_ns: Some(5),
            ..Default::default()
        };
        let hidden = before.merged_with(&elicitation);
        assert_eq!(hidden.option_picker, Some(PassiveOptionPicker::Cleared));
        assert!(hidden.validate().is_ok());
        let cleared = DotObservationMetadata {
            elicitation: Some(crate::dot_elicitation::PassiveElicitation::Cleared),
            updated_at_ns: Some(6),
            ..Default::default()
        };
        assert_eq!(
            hidden.merged_with(&cleared).option_picker,
            Some(PassiveOptionPicker::Cleared)
        );
        let mut simultaneous = stamped_message().dot_observation.unwrap();
        simultaneous.elicitation = elicitation.elicitation.clone();
        simultaneous
            .observe_option_picker(Some(card(ObservedSelection::NoSelectionObserved)))
            .unwrap();
        assert_eq!(
            simultaneous.option_picker,
            Some(PassiveOptionPicker::Cleared)
        );
    }
    #[test]
    fn default_legacy_schema_and_strict_persisted_role_validation() {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct LegacyObservation {
            #[serde(rename = "turn_metadata_observed")]
            _observed: bool,
            #[serde(rename = "turn_trigger")]
            _turn: Option<String>,
            #[serde(rename = "thread_turn_id")]
            _thread: Option<String>,
            #[serde(rename = "unsupported_widget_entries")]
            _widgets: Option<u8>,
            #[serde(rename = "verified_created_at")]
            _creation: Option<Value>,
        }
        let old = DotObservationMetadata {
            turn_metadata_observed: true,
            ..Default::default()
        };
        let serialized = serde_json::to_value(&old).unwrap();
        assert!(serialized.get("option_picker").is_none());
        assert!(serde_json::from_value::<LegacyObservation>(serialized.clone()).is_ok());
        assert_eq!(
            serde_json::from_value::<DotObservationMetadata>(serialized).unwrap(),
            old
        );
        let mut unstamped = old.clone();
        assert!(
            unstamped
                .observe_option_picker(Some(card(ObservedSelection::Closed)))
                .is_err()
        );
        let mut message = stamped_message();
        let mut new = message.dot_observation.take().unwrap();
        new.turn_metadata_observed = true;
        // The old reader understands the verified date itself, but not the
        // new nonempty picker field (including an explicit clear marker).
        assert!(
            serde_json::from_value::<LegacyObservation>(serde_json::to_value(&new).unwrap())
                .is_ok()
        );
        new.observe_option_picker(Some(card(ObservedSelection::Answered { index: 1 })))
            .unwrap();
        let serialized = serde_json::to_value(&new).unwrap();
        assert!(serde_json::from_value::<LegacyObservation>(serialized.clone()).is_err());
        assert_eq!(
            serde_json::from_value::<DotObservationMetadata>(serialized).unwrap(),
            new
        );
        assert!(serde_json::from_value::<PassiveOptionPicker>(json!({"state":"observed","labels":["Safe"],"selection":{"kind":"closed"},"raw":"secret"})).is_err());
        assert!(
            card(ObservedSelection::Answered { index: 2 })
                .validate()
                .is_err()
        );
        message.dot_observation = Some(new);
        assert!(crate::model::validate_messages(&[message.clone()], &Default::default()).is_ok());
        message.role = crate::Role::User;
        assert!(crate::model::validate_messages(&[message], &Default::default()).is_err());
    }
}
