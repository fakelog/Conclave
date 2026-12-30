//! Read-only current group prompt and verified dispatch checklist, inspired
//! by BotArk RoomGoalStrip. No inferred task execution, remote automation,
//! generated handoff text, or retained member history is a goal input.
use crate::{
    Delivery, Error, Id, Message, Result, Role, Snapshot,
    artifact_gallery::GroupReplyScope,
    group_dispatch_checklist::{DispatchChecklist, DispatchState},
};

const MAX_GOAL_PREVIEW: usize = 160;

#[derive(Clone, PartialEq, Eq)]
enum Goal {
    User {
        id: Id,
        digest: [u8; 32],
        preview: String,
        references: usize,
    },
    Handoff,
    Unavailable,
}

#[derive(Clone, PartialEq, Eq)]
pub struct GoalDispatchRow {
    turn: Id,
    assignee: String,
    state: DispatchState,
}
impl GoalDispatchRow {
    pub fn turn(&self) -> Id {
        self.turn
    }
    pub fn assignee(&self) -> &str {
        &self.assignee
    }
    pub fn state(&self) -> DispatchState {
        self.state
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct GroupGoalStrip {
    room: Id,
    scope: GroupReplyScope,
    goal: Goal,
    rows: Vec<GoalDispatchRow>,
    queued: usize,
    active: bool,
    paused: bool,
    hidden: usize,
}

fn plain_local_prompt(data: &Snapshot, room: &crate::Room, row: &Message) -> bool {
    !row.id.is_nil()
        && row.role == Role::User
        && row.member.is_none()
        && row.delivery == Delivery::Accepted
        && row.remote_id.is_none()
        && !row.final_deliverable
        && row.image.is_none()
        && row.dot_image_approval.is_none()
        && row.dot_attachments.is_empty()
        && row.dot_observation.is_none()
        && row.dot_file_upload.is_none()
        && row.dot_reply_send.is_none()
        && row.outbox_reviewed_at_ms.is_none()
        && !room.projection_provenance.contains_key(&row.id)
        && !row.text.trim().is_empty()
        && data.dot_group_message_deleted_at(room.id, row.id).is_none()
        && room.messages.iter().filter(|m| m.id == row.id).count() == 1
}

fn bounded_preview(text: &str) -> String {
    // No control/bidi formatting or multiline chrome injection. Keep one
    // bounded display line; this is never an outbound prompt or export.
    let mut result = String::new();
    let mut count = 0;
    let mut space = false;
    for c in text.chars() {
        if c.is_whitespace() || c.is_control() {
            space = !result.is_empty();
            continue;
        }
        if matches!(c, '\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        {
            continue;
        }
        let needed = usize::from(space) + 1;
        if count + needed > MAX_GOAL_PREVIEW {
            result.push('…');
            break;
        }
        if space {
            result.push(' ');
        }
        result.push(c);
        count += needed;
        space = false;
    }
    result
}

impl GroupGoalStrip {
    pub fn capture(data: &Snapshot, room_id: Id) -> Result<Option<Self>> {
        let mut matching = data.rooms.iter().filter(|r| r.id == room_id);
        let room = matching.next().ok_or(Error::NotFound)?;
        if matching.next().is_some() {
            return Err(Error::Conflict);
        }
        if room.members.is_empty() || room.messages.is_empty() {
            return Ok(None);
        }
        let scope = GroupReplyScope::capture(data, room_id).ok_or(Error::Conflict)?;
        let checklist = DispatchChecklist::capture(data, room_id)?;
        // Find the latest locally visible user row. Do not fall back to an
        // earlier ordinary prompt when the latest is an unavailable/handoff
        // row: that would falsely label a previous task as current.
        let goal = if let Some(row) = room
            .messages
            .iter()
            .rev()
            .find(|m| m.role == Role::User && m.member.is_none())
        {
            if room
                .forward_provenance
                .iter()
                .any(|p| p.user_message == row.id)
            {
                // Forward prompt contains captured assistant text, potentially
                // since deleted. Never expose that duplicate here.
                Goal::Handoff
            } else if plain_local_prompt(data, room, row) {
                // The exact local row's varying fields are ID, time and
                // literal text; plain_local_prompt checks all other fields.
                let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
                hash.update(row.id.as_bytes());
                hash.update(&row.created_at_ms.to_le_bytes());
                hash.update(row.text.as_bytes());
                let digest = hash
                    .finish()
                    .as_ref()
                    .try_into()
                    .map_err(|_| Error::Local)?;
                // A reviewed reference row has an exact presentation separate
                // from its canonical dispatch body. Never infer it from markers.
                let (mut preview, references) = room.reference_presentation(row).map_or_else(
                    || (bounded_preview(&row.text), 0),
                    |presentation| {
                        (
                            bounded_preview(presentation.caption),
                            presentation.references.len(),
                        )
                    },
                );
                if preview.is_empty() && references != 0 {
                    preview = "Reference submission".into();
                }
                if preview.is_empty() {
                    Goal::Unavailable
                } else {
                    Goal::User {
                        id: row.id,
                        digest,
                        preview,
                        references,
                    }
                }
            } else {
                Goal::Unavailable
            }
        } else if checklist.rows().is_empty() {
            return Ok(None);
        } else {
            Goal::Unavailable
        };
        Ok(Some(Self {
            room: room_id,
            scope,
            goal,
            // Deliberately omit all per-turn prompt text. It can contain
            // reviewed handoff context; the user-visible group prompt is
            // shown only through the independently verified Goal above.
            rows: checklist
                .rows()
                .iter()
                .map(|r| GoalDispatchRow {
                    turn: r.turn(),
                    assignee: r.assignee().to_owned(),
                    state: r.state(),
                })
                .collect(),
            queued: room.queue.len(),
            active: room.active.is_some(),
            paused: room.paused.is_some(),
            hidden: checklist.hidden(),
        }))
    }
    pub fn room(&self) -> Id {
        self.room
    }
    pub fn prompt(&self) -> &str {
        match &self.goal {
            Goal::User { preview, .. } => preview,
            Goal::Handoff => "Reviewed handoff (prompt omitted)",
            Goal::Unavailable => "Current group prompt unavailable",
        }
    }
    pub fn reference_count(&self) -> usize {
        match self.goal {
            Goal::User { references, .. } => references,
            _ => 0,
        }
    }
    pub fn message(&self) -> Option<Id> {
        match self.goal {
            Goal::User { id, .. } => Some(id),
            _ => None,
        }
    }
    pub fn queued(&self) -> usize {
        self.queued
    }
    pub fn active(&self) -> bool {
        self.active
    }
    pub fn paused(&self) -> bool {
        self.paused
    }
    pub fn rows(&self) -> &[GoalDispatchRow] {
        &self.rows
    }
    pub fn hidden(&self) -> usize {
        self.hidden
    }
    pub fn current(&self, data: &Snapshot) -> bool {
        Self::capture(data, self.room).is_ok_and(|now| now.as_ref() == Some(self))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Account, Provider, RoomMode, Store, room_forward::ForwardDraft};
    use std::collections::BTreeSet;

    fn fixture() -> (Snapshot, Id, Id, Id) {
        let mut state = Snapshot::default();
        let mut ids = Vec::new();
        for name in ["Alpha", "Beta"] {
            let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("profile-{name}"));
            a.remote_room = Some(format!("room-{name}"));
            ids.push(a.id);
            state.add_account(a).unwrap();
        }
        let (a, b) = (ids[0], ids[1]);
        state
            .append(
                a,
                Message::new(
                    Role::Assistant,
                    "PRIVATE RETAINED SENTINEL".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        let group = state
            .create_owned_room("Fixture", vec![a, b], RoomMode::Manual)
            .unwrap();
        (state, group, a, b)
    }

    fn reviewed_goal_fixture(caption: &str) -> (tempfile::TempDir, Snapshot, Id, Id, String) {
        use crate::group_text_reference::{
            OutboundReferenceInput, OutboundReferenceReview, PreparedReferences, Selection,
        };
        let (mut state, group, a, b) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let paths = [dir.path().join("one.txt"), dir.path().join("two.txt")];
        std::fs::write(&paths[0], "HIDDEN REFERENCE BODY Ω").unwrap();
        std::fs::write(&paths[1], "SECOND REFERENCE BODY").unwrap();
        let mut credentials = crate::Credentials::default();
        credentials.set(a, "synthetic-alpha".into()).unwrap();
        credentials.set(b, "synthetic-beta".into()).unwrap();
        let prepared = PreparedReferences::open_picker_selection(
            &state,
            group,
            &[
                Selection::new(&paths[0], "one.txt", "text/plain"),
                Selection::new(&paths[1], "two.txt", "text/plain"),
            ],
            &paths,
            0,
            true,
        )
        .unwrap();
        let ids = [prepared.added()[0].id(), prepared.added()[1].id()];
        let input = OutboundReferenceInput {
            caption,
            targets: &[b, a],
            explicit_selected_target: true,
            reference_ids: &ids,
            credentials: &credentials,
            busy: &BTreeSet::new(),
        };
        let review = OutboundReferenceReview::prepare(&state, &prepared, &input).unwrap();
        let body = review.body().to_owned();
        let id = review.id();
        let candidate = review.confirm(id, &state, &prepared, &input, true).unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store
            .enqueue_group_text_reference(&mut state, candidate, &prepared, &input)
            .unwrap();
        (dir, state, group, a, body)
    }

    #[test]
    fn group_goal_reviewed_reference_caption_count_and_exact_canonical_pin() {
        let (dir, state, group, a, body) = reviewed_goal_fixture("  Current task Ω  ");
        let bytes = std::fs::read(dir.path().join("workspace.json")).unwrap();
        let baseline = serde_json::to_vec(&state).unwrap();
        let row = state.rooms[0].messages.last().unwrap();
        let strip = GroupGoalStrip::capture(&state, group).unwrap().unwrap();
        assert_eq!(strip.prompt(), "Current task Ω");
        assert_eq!(strip.reference_count(), 2);
        assert_eq!(strip.message(), Some(row.id));
        assert_eq!(strip.queued(), 2);
        assert_eq!(row.text, body);
        assert!(state.rooms[0].queue.iter().all(|turn| turn.prompt == body));
        let persisted: Snapshot = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(persisted.rooms[0].queue, state.rooms[0].queue);
        assert_eq!(persisted.rooms[0].messages, state.rooms[0].messages);
        assert!(strip.current(&state));
        assert_eq!(serde_json::to_vec(&state).unwrap(), baseline);
        assert_eq!(
            std::fs::read(dir.path().join("workspace.json")).unwrap(),
            bytes
        );

        // Exact full body and presentation count are pinned. Invalid detached
        // metadata and untagged literal lookalikes do not create disclosure.
        let mut invalid = state.clone();
        invalid.rooms[0].messages.last_mut().unwrap().text.push('!');
        let invalid_row = invalid.rooms[0].messages.last().unwrap();
        assert!(
            invalid.rooms[0]
                .reference_presentation(invalid_row)
                .is_none()
        );
        assert!(!strip.current(&invalid));
        let invalid_strip = GroupGoalStrip::capture(&invalid, group).unwrap().unwrap();
        assert_eq!(invalid_strip.reference_count(), 0);
        assert_eq!(invalid_strip.prompt(), bounded_preview(&invalid_row.text));

        // Simulate a different still-valid reviewed presentation with the
        // same visible caption and count but a changed hidden reference.
        let mut changed = invalid;
        let changed_text = changed.rooms[0].messages.last().unwrap().text.clone();
        let metadata = changed.rooms[0]
            .reference_presentations
            .get_mut(&row.id)
            .unwrap();
        let mut json = serde_json::to_value(&*metadata).unwrap();
        let hex = ring::digest::digest(&ring::digest::SHA256, changed_text.as_bytes())
            .as_ref()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        json["body_sha256"] = hex.into();
        json["references"]
            .as_array_mut()
            .unwrap()
            .last_mut()
            .unwrap()["content_end"] = changed_text.len().into();
        *metadata = serde_json::from_value(json).unwrap();
        let new = GroupGoalStrip::capture(&changed, group).unwrap().unwrap();
        assert_eq!(new.prompt(), strip.prompt());
        assert_eq!(new.reference_count(), strip.reference_count());
        assert!(!strip.current(&changed));

        let mut untagged = state.clone();
        untagged.rooms[0].reference_presentations.clear();
        let absent = GroupGoalStrip::capture(&untagged, group).unwrap().unwrap();
        assert_eq!(absent.reference_count(), 0);
        assert_eq!(absent.prompt(), bounded_preview(&body));
        assert!(!strip.current(&untagged));

        untagged.rooms[0].stop();
        untagged.rooms[0].submit(body.clone(), &[a]).unwrap();
        let ordinary = GroupGoalStrip::capture(&untagged, group).unwrap().unwrap();
        assert_eq!(ordinary.reference_count(), 0);
        assert_eq!(ordinary.prompt(), bounded_preview(&body));
        assert_ne!(ordinary.message(), strip.message());
    }

    #[test]
    fn group_goal_reference_caption_sanitized_to_empty_stays_neutral() {
        let (_dir, state, group, _, _) = reviewed_goal_fixture("\u{200e}");
        let strip = GroupGoalStrip::capture(&state, group).unwrap().unwrap();
        assert_eq!(strip.prompt(), "Reference submission");
        assert_eq!(strip.reference_count(), 2);
        assert_eq!(
            strip.message(),
            state.rooms[0].messages.last().map(|row| row.id)
        );
    }

    #[test]
    fn current_group_prompt_exact_fifo_and_no_private_or_inferred_task() {
        let (mut state, group, a, b) = fixture();
        assert!(GroupGoalStrip::capture(&state, group).unwrap().is_none());
        state.rooms[0]
            .submit("Current public task Ω".into(), &[b, a])
            .unwrap();
        let baseline = serde_json::to_vec(&state).unwrap();
        let strip = GroupGoalStrip::capture(&state, group).unwrap().unwrap();
        assert_eq!(strip.prompt(), "Current public task Ω");
        assert_eq!(strip.message(), Some(state.rooms[0].messages[0].id));
        assert_eq!(strip.queued(), 2);
        assert!(!strip.active());
        assert_eq!(
            strip
                .rows()
                .iter()
                .map(|r| (r.assignee(), r.state()))
                .collect::<Vec<_>>(),
            vec![
                ("Beta", DispatchState::Queued),
                ("Alpha", DispatchState::Queued)
            ]
        );
        assert!(!strip.prompt().contains("PRIVATE"));
        assert_eq!(serde_json::to_vec(&state).unwrap(), baseline);
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(&state).unwrap();
        let dispatch = store
            .claim_dot_room_turn(&mut state, group, true)
            .unwrap()
            .unwrap();
        let active = GroupGoalStrip::capture(&state, group).unwrap().unwrap();
        assert!(!strip.current(&state));
        assert!(active.active());
        assert_eq!(active.queued(), 1);
        assert_eq!(active.rows()[0].turn(), dispatch.turn());
        assert_eq!(active.rows()[0].state(), DispatchState::SendingClaim);
        assert_eq!(active.rows()[1].state(), DispatchState::Queued);
        assert_eq!(active.prompt(), strip.prompt());
        // Changes outside the visible prompt prefix are still stale for
        // a painted exact jump; no content equality heuristic.
        state.rooms[0].messages[0].text.push_str(" changed");
        assert!(!active.current(&state));
        // Test intentionally never invokes dispatch.send().
    }

    #[test]
    fn reviewed_handoff_and_unverified_latest_user_never_expose_duplicate_prompt() {
        let (mut state, group, a, b) = fixture();
        let mut canonical = Message::new(
            Role::Assistant,
            "HANDOFF SOURCE SENTINEL".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        canonical.remote_id = Some("observed-assistant".into());
        state.append(a, canonical.clone()).unwrap();
        let mut projected = canonical;
        projected.id = Id::new_v4();
        projected.member = Some(a);
        let source = projected.id;
        state.rooms[0].messages.push(projected);
        assert!(GroupGoalStrip::capture(&state, group).unwrap().is_none());
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(&state).unwrap();
        let draft = ForwardDraft::prepare(&state, group, source, b).unwrap();
        let _ = store
            .queue_group_forward(&mut state, draft, true, &BTreeSet::new())
            .unwrap();
        let strip = GroupGoalStrip::capture(&state, group).unwrap().unwrap();
        assert_eq!(strip.prompt(), "Reviewed handoff (prompt omitted)");
        assert!(strip.message().is_none());
        assert_eq!(strip.queued(), 1);
        assert_eq!(strip.rows()[0].assignee(), "Beta");
        // The real latest row is not a proven local human prompt. Do not
        // infer origin from its text or expose a previous prompt instead.
        let mut foreign = Message::new(
            Role::User,
            "UNVERIFIED USER SENTINEL".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        foreign.remote_id = Some("foreign".into());
        state.rooms[0].messages.push(foreign);
        let unavailable = GroupGoalStrip::capture(&state, group).unwrap().unwrap();
        assert_eq!(unavailable.prompt(), "Current group prompt unavailable");
        assert!(unavailable.message().is_none());
        assert!(!strip.current(&state));
    }

    #[test]
    fn bounded_preview_and_group_claim_or_owner_conflict_fail_closed() {
        let (mut state, group, a, b) = fixture();
        let text = format!("{}\nTAIL SENTINEL", "Ω".repeat(MAX_GOAL_PREVIEW));
        state.rooms[0].submit(text, &[b, a]).unwrap();
        let strip = GroupGoalStrip::capture(&state, group).unwrap().unwrap();
        assert_eq!(strip.prompt().chars().count(), MAX_GOAL_PREVIEW + 1);
        assert!(!strip.prompt().contains("TAIL"));
        let mut forged = state.clone();
        forged.rooms[0].next_turn().unwrap();
        assert!(GroupGoalStrip::capture(&forged, group).is_err());
        let mut alias = state.account(a).unwrap().clone();
        alias.id = Id::new_v4();
        state.accounts.push(alias);
        assert!(GroupGoalStrip::capture(&state, group).is_err());
    }
}
