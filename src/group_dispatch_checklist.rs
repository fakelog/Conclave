//! Read-only, bounded local group dispatch checklist. Queue/claim evidence is
//! not an assistant reply, a final answer, or proof of provider execution.
use crate::{Delivery, Error, Id, Provider, Result, Role, Snapshot};
use std::collections::BTreeSet;

const MAX_VISIBLE: usize = 8;
const MAX_PREVIEW_CHARS: usize = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DispatchState {
    Queued,
    SendingClaim,
}
impl DispatchState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Queued => "Queued",
            Self::SendingClaim => "Sending (claimed)",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct DispatchRow {
    turn: Id,
    assignee: String,
    preview: String,
    state: DispatchState,
}
impl DispatchRow {
    pub fn turn(&self) -> Id {
        self.turn
    }
    pub fn assignee(&self) -> &str {
        &self.assignee
    }
    pub fn preview(&self) -> &str {
        &self.preview
    }
    pub fn state(&self) -> DispatchState {
        self.state
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct DispatchChecklist {
    rows: Vec<DispatchRow>,
    hidden: usize,
}
impl DispatchChecklist {
    pub fn rows(&self) -> &[DispatchRow] {
        &self.rows
    }
    pub fn hidden(&self) -> usize {
        self.hidden
    }

    /// The group owns each row. Reject malformed/ambiguous queues rather than
    /// displaying stale recipients or treating any canonical history as a task.
    pub fn capture(data: &Snapshot, group: Id) -> Result<Self> {
        let mut matching = data.rooms.iter().filter(|r| r.id == group);
        let room = matching.next().ok_or(Error::NotFound)?;
        if matching.next().is_some() {
            return Err(Error::Conflict);
        }
        for member in &room.members {
            data.require_group_owner(group, *member)?;
            room.member_epoch(*member)?;
        }
        let mut seen = BTreeSet::new();
        let total = usize::from(room.active.is_some()) + room.queue.len();
        let mut rows = Vec::with_capacity(total.min(MAX_VISIBLE));
        for (index, turn) in room.active.iter().chain(room.queue.iter()).enumerate() {
            if turn.id.is_nil() || !seen.insert(turn.id) {
                return Err(Error::Conflict);
            }
            let account =
                data.active_account(turn.member, crate::active_route::RouteUse::Group(group))?;
            room.member_epoch(turn.member)?;
            let active = room.active.as_ref().is_some_and(|t| t.id == turn.id);
            if active {
                // Dot has a second durable, exact Sending user row. Inspect
                // only its identity/claim metadata; never use its text as
                // the display source or copy the private member timeline.
                if account.account().provider == Provider::Dot {
                    let mut claims = data
                        .messages(turn.member)
                        .iter()
                        .filter(|m| m.id == turn.id);
                    let claim = claims.next().ok_or(Error::Conflict)?;
                    if claims.next().is_some()
                        || claim.role != Role::User
                        || claim.member != Some(turn.member)
                        || claim.delivery != Delivery::Sending
                        || claim.text != turn.prompt
                        || claim.remote_id.is_some()
                    {
                        return Err(Error::Conflict);
                    }
                } else if !account.account().provider.supported()
                    || account.account().provider.asynchronous()
                {
                    return Err(Error::Conflict);
                }
            }
            if index < MAX_VISIBLE {
                rows.push(DispatchRow {
                    turn: turn.id,
                    assignee: account.account().name.clone(),
                    preview: preview(&turn.prompt),
                    state: if active {
                        DispatchState::SendingClaim
                    } else {
                        DispatchState::Queued
                    },
                });
            }
        }
        Ok(Self {
            rows,
            hidden: total.saturating_sub(MAX_VISIBLE),
        })
    }
}

fn preview(text: &str) -> String {
    // Bounded Unicode scalar preview, not an export of the full text.
    let mut chars = text.chars();
    let mut result = (&mut chars)
        .take(MAX_PREVIEW_CHARS)
        .map(|c| {
            if c.is_control() || c.is_whitespace() {
                ' '
            } else {
                c
            }
        })
        .collect::<String>();
    if chars.next().is_some() {
        result.push('…');
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Account, Message, RoomMode, Store};

    fn add(data: &mut Snapshot, name: &str) -> Id {
        let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some(format!("fixture-profile-{}", a.id));
        a.remote_room = Some(format!("fixture-room-{}", a.id));
        let id = a.id;
        data.add_account(a).unwrap();
        id
    }

    #[test]
    fn exact_fifo_claim_and_no_private_history_or_inferred_reply() {
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::new(tmp.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut s = Snapshot::default();
        let a = add(&mut s, "Alpha");
        let b = add(&mut s, "Beta");
        s.append(
            a,
            Message::new(
                Role::Assistant,
                "PRIVATE RETAINED HISTORY SENTINEL".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
        let group = s
            .create_owned_room("Synthetic", vec![a, b], RoomMode::Manual)
            .unwrap();
        s.rooms[0]
            .submit("Shared local task Ω".into(), &[b, a])
            .unwrap();
        store.save(&s).unwrap();
        let original = std::fs::read(store.path()).unwrap();
        let checklist = DispatchChecklist::capture(&s, group).unwrap();
        assert_eq!(
            checklist
                .rows()
                .iter()
                .map(|r| (r.assignee(), r.state()))
                .collect::<Vec<_>>(),
            vec![
                ("Beta", DispatchState::Queued),
                ("Alpha", DispatchState::Queued)
            ]
        );
        assert!(
            checklist
                .rows()
                .iter()
                .all(|r| r.preview() == "Shared local task Ω")
        );
        assert_eq!(std::fs::read(store.path()).unwrap(), original);
        // Merely moving a Dot queue head is not sufficient evidence of a claim.
        let mut inconsistent = s.clone();
        inconsistent.rooms[0].next_turn().unwrap();
        assert!(DispatchChecklist::capture(&inconsistent, group).is_err());
        let dispatch = store
            .claim_dot_room_turn(&mut s, group, true)
            .unwrap()
            .unwrap();
        let before = serde_json::to_vec(&s).unwrap();
        let checklist = DispatchChecklist::capture(&s, group).unwrap();
        assert_eq!(checklist.rows()[0].turn(), dispatch.turn());
        assert_eq!(checklist.rows()[0].state(), DispatchState::SendingClaim);
        assert_eq!(checklist.rows()[1].state(), DispatchState::Queued);
        assert!(
            checklist
                .rows()
                .iter()
                .all(|r| r.preview() == "Shared local task Ω")
        );
        let text = format!("{checklist:?}");
        assert!(!text.contains("PRIVATE RETAINED HISTORY SENTINEL"));
        assert_eq!(serde_json::to_vec(&s).unwrap(), before);
        // No send call is made. Exact claim remains in local state.
        assert_eq!(s.rooms[0].queue.len(), 1);
    }

    #[test]
    fn bounded_preview_and_exact_owner_conflict_fail_closed() {
        let mut s = Snapshot::default();
        let ids = (0..10)
            .map(|i| add(&mut s, &format!("Bot {i}")))
            .collect::<Vec<_>>();
        let group = s
            .create_owned_room("Synthetic", ids.clone(), RoomMode::Manual)
            .unwrap();
        let prompt = format!("{}\nPRIVATE TAIL", "Ω".repeat(MAX_PREVIEW_CHARS));
        s.rooms[0].submit(prompt, &ids).unwrap();
        let rows = DispatchChecklist::capture(&s, group).unwrap();
        assert_eq!(rows.rows().len(), MAX_VISIBLE);
        assert_eq!(rows.hidden(), 2);
        assert_eq!(
            rows.rows()[0].preview().chars().count(),
            MAX_PREVIEW_CHARS + 1
        );
        assert!(rows.rows()[0].preview().ends_with('…'));
        assert!(!rows.rows()[0].preview().contains("PRIVATE TAIL"));
        let mut conflict = s.clone();
        conflict
            .rooms
            .push(crate::Room::new("Conflicting group", vec![ids[0]], RoomMode::Manual).unwrap());
        assert!(DispatchChecklist::capture(&conflict, group).is_err());
        s.rooms[0].stop();
        assert!(
            DispatchChecklist::capture(&s, group)
                .unwrap()
                .rows()
                .is_empty()
        );
    }
}
