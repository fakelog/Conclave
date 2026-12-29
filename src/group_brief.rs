//! Explicit local collaboration brief. Never read private history or route
//! the generated aliases as send recipients.
use crate::{Error, Id, MAX_TEXT, Result, Snapshot, group_address};
use std::fmt::Write as _;

pub fn prepare_group_brief(data: &Snapshot, group: Id) -> Result<String> {
    let room = data
        .rooms
        .iter()
        .find(|r| r.id == group)
        .ok_or(Error::NotFound)?;
    if room.members.len() < 2 || room.members.len() > 32 {
        return Err(Error::Invalid(
            "collaboration brief requires two or more members",
        ));
    }
    let mut text = String::from(
        "Collaboration brief\nParticipant aliases (for replies, not delivery addresses):\n",
    );
    for member in &room.members {
        let account = data
            .active_account(*member, crate::active_route::RouteUse::Group(group))?
            .account();
        let alias = group_address::group_alias(&account.name);
        let mention = format!("@{alias}");
        if alias.is_empty()
            || alias.chars().any(char::is_whitespace)
            || group_address::group_user_targets(data, group, &mention)? != vec![*member]
        {
            return Err(Error::Invalid("unique exact group aliases required"));
        }
        writeln!(&mut text, "- alias={mention}").map_err(|_| Error::Local)?;
    }
    text.push_str("\nWork together on the task below. If another participant's input is needed, write the at-sign plus their exact listed alias as a standalone word in your reply, without the alias= prefix, and explain what you need. The user reviews handoffs; do not assume peers have seen your answer.\n\nTask:\n");
    if text.len() > MAX_TEXT {
        return Err(Error::Limit);
    }
    if !group_address::group_mentioned_targets(data, group, &text)?.is_empty() {
        return Err(Error::Conflict);
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Account, Delivery, Message, Provider, Role, RoomMode};
    fn add(data: &mut Snapshot, name: &str) -> Id {
        let mut account =
            Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        let id = account.id;
        account.remote_profile = Some(format!("private-profile-{id}"));
        account.remote_room = Some(format!("private-room-{id}"));
        data.add_account(account).unwrap();
        id
    }
    #[test]
    fn brief_uses_only_exact_aliases_and_never_becomes_a_delivery_address() {
        let mut data = Snapshot::default();
        let a = add(&mut data, "Alpha Team");
        let b = add(&mut data, "Beta");
        data.append(
            a,
            Message::new(
                Role::Assistant,
                "PRIVATE HISTORY SENTINEL".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
        let group = data
            .create_owned_room("Private group title", vec![a, b], RoomMode::Manual)
            .unwrap();
        let before = serde_json::to_vec(&data).unwrap();
        let text = prepare_group_brief(&data, group).unwrap();
        assert!(
            text.contains("alias=@Alpha_Team\n")
                && text.contains("alias=@Beta\n")
                && text.ends_with("Task:\n")
        );
        assert!(text.contains("as a standalone word in your reply, without the alias= prefix"));
        assert!(
            group_address::group_mentioned_targets(&data, group, &text)
                .unwrap()
                .is_empty()
        );
        assert!(group_address::group_user_targets(&data, group, &text).is_err());
        for forbidden in [
            a.to_string(),
            b.to_string(),
            group.to_string(),
            "private-profile-".into(),
            "private-room-".into(),
            "Private group title".into(),
            "PRIVATE HISTORY SENTINEL".into(),
        ] {
            assert!(!text.contains(&forbidden));
        }
        assert_eq!(serde_json::to_vec(&data).unwrap(), before);
        assert!(data.rooms[0].queue.is_empty() && data.rooms[0].active.is_none());
    }
    #[test]
    fn ambiguous_or_empty_alias_and_single_member_fail_closed() {
        let mut data = Snapshot::default();
        let a = add(&mut data, "Same Bot");
        let b = add(&mut data, "Same_Bot");
        let group = data
            .create_owned_room("Synthetic", vec![a, b], RoomMode::Manual)
            .unwrap();
        assert!(prepare_group_brief(&data, group).is_err());
        data.remove_owned_member(group, b).unwrap();
        assert!(prepare_group_brief(&data, group).is_err());
        let c = add(&mut data, ".");
        data.add_owned_member(group, c).unwrap();
        assert!(prepare_group_brief(&data, group).is_err());
    }
}
