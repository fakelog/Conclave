//! Strict group addressing. Never guess a recipient from an unmatched or
//! ambiguous mention, nor silently route an unaddressed multi-member draft.
use crate::{Error, Id, Result, Snapshot};
use std::collections::BTreeSet;

const TRAILING: &[char] = &[',', '.', ':', ';', '!', '?', ')', ']', '}', '>', '"', '\''];
const LEADING: &[char] = &['(', '[', '{', '<', '"', '\''];

pub fn group_alias(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_whitespace() { '_' } else { c })
        .collect::<String>()
        .trim_end_matches(TRAILING)
        .to_owned()
}

fn resolve_explicit(state: &Snapshot, room: Id, text: &str) -> Result<Vec<Id>> {
    let r = state
        .rooms
        .iter()
        .find(|r| r.id == room)
        .ok_or(Error::NotFound)?;
    let mut seen = BTreeSet::new();
    let mut selected = Vec::new();
    for raw in text.split_whitespace() {
        let Some(alias) = raw.trim_start_matches(LEADING).strip_prefix('@') else {
            continue;
        };
        let alias = alias.trim_end_matches(TRAILING);
        if alias.is_empty() {
            return Err(Error::Invalid("empty group @recipient"));
        }
        let mut candidates = r.members.iter().copied().filter(|member| {
            state
                .account(*member)
                .is_ok_and(|a| group_alias(&a.name) == alias)
        });
        let Some(member) = candidates.next() else {
            return Err(Error::Invalid("unknown group @recipient"));
        };
        if candidates.next().is_some() {
            return Err(Error::Invalid("ambiguous group @recipient"));
        }
        state.require_group_owner(room, member)?;
        if seen.insert(member) {
            selected.push(member);
        }
    }
    Ok(selected)
}

/// Explicit, exact mentions only; no sole-member fallback or dispatch.
pub fn group_mentioned_targets(state: &Snapshot, room: Id, text: &str) -> Result<Vec<Id>> {
    resolve_explicit(state, room, text)
}

/// A sole member is the only safe implicit destination and the UI names it
/// explicitly. In a multi-member group require one or more valid @aliases.
pub fn group_user_targets(state: &Snapshot, room: Id, text: &str) -> Result<Vec<Id>> {
    let targets = resolve_explicit(state, room, text)?;
    if !targets.is_empty() {
        return Ok(targets);
    }
    let r = state
        .rooms
        .iter()
        .find(|r| r.id == room)
        .ok_or(Error::NotFound)?;
    let [member] = r.members.as_slice() else {
        return Err(Error::Invalid("choose explicit group @recipients"));
    };
    state.require_group_owner(room, *member)?;
    Ok(vec![*member])
}

/// Autonomous relays never use implicit destinations and all mentioned
/// targets must be supported synchronous group members. Any invalid or
/// ambiguous explicit mention blocks the entire outgoing relay selection.
pub fn group_relay_targets(state: &Snapshot, room: Id, text: &str) -> Result<Vec<Id>> {
    let targets = resolve_explicit(state, room, text)?;
    for id in &targets {
        let a = state.account(*id)?;
        if !a.provider.supported() || a.provider.asynchronous() {
            return Err(Error::Unsupported);
        }
    }
    Ok(targets)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Account, Provider, RoomMode};
    fn add(s: &mut Snapshot, name: &str) -> Id {
        let a = Account::new(
            name,
            Provider::OpenAiCompatible,
            "http://127.0.0.1:1/v1",
            "fixture",
        )
        .unwrap();
        let id = a.id;
        s.add_account(a).unwrap();
        id
    }
    #[test]
    fn direct_group_requires_explicit_unambiguous_addresses() {
        let mut s = Snapshot::default();
        let a = add(&mut s, "Agent One");
        let b = add(&mut s, "Agent Two");
        let group = s
            .create_owned_room("group", vec![a, b], RoomMode::Manual)
            .unwrap();
        let before = serde_json::to_vec(&s).unwrap();
        for input in [
            "private draft",
            "@Aget_One typo",
            "@Agent_One and @missing",
            "@",
            "(@wrong)",
        ] {
            assert!(group_user_targets(&s, group, input).is_err(), "{input}");
            assert_eq!(serde_json::to_vec(&s).unwrap(), before);
            assert!(s.rooms[0].messages.is_empty());
            assert!(s.rooms[0].queue.is_empty());
        }
        assert_eq!(
            group_user_targets(&s, group, "(@Agent_One), @Agent_One").unwrap(),
            vec![a]
        );
        let both = group_user_targets(&s, group, "@Agent_Two @Agent_One").unwrap();
        assert_eq!(both, vec![b, a]);
        assert_eq!(
            group_user_targets(&s, group, "@Agent_One @Agent_Two @Agent_One").unwrap(),
            vec![a, b]
        );
        assert_eq!(
            group_relay_targets(&s, group, "@Agent_Two @Agent_One @Agent_Two").unwrap(),
            vec![b, a]
        );
    }
    #[test]
    fn alias_collisions_and_partial_relay_sets_fail_closed() {
        let mut s = Snapshot::default();
        let a = add(&mut s, "Same Bot");
        let b = add(&mut s, "Same_Bot");
        let c = add(&mut s, "Unique");
        let group = s
            .create_owned_room("group", vec![a, b, c], RoomMode::Autonomous)
            .unwrap();
        assert!(group_user_targets(&s, group, "@Same_Bot").is_err());
        assert!(group_user_targets(&s, group, "@Unique @Same_Bot").is_err());
        assert!(group_mentioned_targets(&s, group, "@Unique @Same_Bot").is_err());
        assert!(group_mentioned_targets(&s, group, "@Unique @missing").is_err());
        assert_eq!(
            group_mentioned_targets(&s, group, "@Unique @Unique").unwrap(),
            vec![c]
        );
        assert!(group_relay_targets(&s, group, "@Unique @unknown").is_err());
        assert!(group_relay_targets(&s, group, "@Same_Bot").is_err());
        assert_eq!(
            group_relay_targets(&s, group, "no address").unwrap(),
            Vec::<Id>::new()
        );
        assert_eq!(group_user_targets(&s, group, "@Unique").unwrap(), vec![c]);
    }
    #[test]
    fn sole_visible_member_can_default_but_never_on_a_misspelled_mention() {
        let mut s = Snapshot::default();
        let a = add(&mut s, "Solo");
        let group = s
            .create_owned_room("group", vec![a], RoomMode::Manual)
            .unwrap();
        assert_eq!(group_user_targets(&s, group, "hello").unwrap(), vec![a]);
        assert!(group_user_targets(&s, group, "@Slo hello").is_err());
        assert!(group_user_targets(&s, group, "\"@Slo\" hello").is_err());
        assert!(group_relay_targets(&s, group, "hello").unwrap().is_empty());
        assert!(
            group_mentioned_targets(&s, group, "user@Solo.example")
                .unwrap()
                .is_empty()
        );
    }
}
