//! Bounded passive observation of native Dot question options. Independently
//! inspected wire facts: beeper/chatgpt-dots a0b5a40f, pkg/chatgpt/interactions.go
//! OptionPicker; pkg/connector/confirmations.go option status. No answer path,
//! response payload, schema, tool command, or authority is retained.
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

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

/// Resolve the passive card afresh from the exact active Direct owner and
/// its currently retained unique row. No lookup in groups/saved sessions,
/// never expose a legacy guessed actor/date or a remotely deleted row.
pub fn current_direct_picker(
    state: &crate::Snapshot,
    account: crate::Id,
    row: crate::Id,
) -> Option<&PassiveOptionPicker> {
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
    let all = &conversation.messages;
    let mut exact = all.iter().filter(|message| message.id == row);
    let message = exact.next()?;
    if exact.next().is_some()
        || message.role != crate::Role::Assistant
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
    if all
        .iter()
        .filter(|m| m.remote_id.as_deref() == Some(remote))
        .count()
        != 1
        || state.dot_message_deleted_at(account, remote).is_some()
    {
        return None;
    }
    crate::dot_observation::verified_created_at_ns(message, room)?;
    Some(picker)
}
