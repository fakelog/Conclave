//! Narrow local deletion of an archived group with no retained records.
//! Adapted from BotArk's explicit room deletion action, but intentionally
//! excludes transcript clearing, membership release, and workspace disposal.
//! No provider operation, file deletion, history pruning or cascade.
use crate::{
    Error, Id, Result, RoomMode, Snapshot, Store,
    room::{PauseReason, RelayCaps},
};
use std::collections::BTreeSet;

/// All counts are exactly zero for an eligible removal. Kept for explicit
/// review display, not inferred from a name or from the active selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmptyRoomRemovalSummary {
    pub room: Id,
    pub name: String,
    pub mode: RoomMode,
    pub caps: RelayCaps,
    pub archived: bool,
    pub pinned: bool,
    pub members: usize,
    pub messages: usize,
    pub forward_records: usize,
    pub projection_records: usize,
    pub pending_turns: usize,
    pub note_records: usize,
}

/// One exact, session-only review. Caller includes all room leases even
/// during cancellation, and all current/kept/restored drafts, including
/// quarantined ones, in the protected room sets at prepare and confirm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchivedEmptyRoomRemovalReview {
    id: Id,
    summary: EmptyRoomRemovalSummary,
}
impl ArchivedEmptyRoomRemovalReview {
    pub fn id(&self) -> Id {
        self.id
    }
    pub fn summary(&self) -> &EmptyRoomRemovalSummary {
        &self.summary
    }

    fn capture(
        state: &Snapshot,
        id: Id,
        busy_rooms: &BTreeSet<Id>,
        draft_rooms: &BTreeSet<Id>,
    ) -> Result<EmptyRoomRemovalSummary> {
        if id.is_nil() || busy_rooms.contains(&id) || draft_rooms.contains(&id) {
            return Err(Error::Conflict);
        }
        let mut rooms = state.rooms.iter().filter(|r| r.id == id);
        let room = rooms.next().ok_or(Error::NotFound)?;
        if rooms.next().is_some()
            || room.paused != Some(PauseReason::Stopped)
            || !room.members.is_empty()
            || !room.member_epochs.is_empty()
            || !room.member_deliveries.is_empty()
            || !room.messages.is_empty()
            || !room.forward_provenance.is_empty()
            || !room.projection_provenance.is_empty()
            || !room.reference_presentations.is_empty()
            || !room.queue.is_empty()
            || room.active.is_some()
            || room.turns != 0
            || room.max_depth != 0
            || !room.visits.is_empty()
        {
            return Err(Error::Invalid(
                "group must be archived with no retained local records",
            ));
        }
        if state.is_room_pinned(id) {
            return Err(Error::Invalid("unpin the group first"));
        }
        if state.has_room_note_record(id)? {
            return Err(Error::Invalid("group has a local note record"));
        }
        if state.slack.bindings.iter().any(|b| b.room == id)
            || state.slack.inbox.iter().any(|m| m.room == id)
        {
            return Err(Error::Invalid("group has local bridge records"));
        }
        Ok(EmptyRoomRemovalSummary {
            room: id,
            name: room.name.clone(),
            mode: room.mode,
            caps: room.caps,
            archived: true,
            pinned: false,
            members: 0,
            messages: 0,
            forward_records: 0,
            projection_records: 0,
            pending_turns: 0,
            note_records: 0,
        })
    }

    /// Cheap display-only availability. This is not a review or authority
    /// to remove. Full original and successor validation is mandatory on
    /// the actual prepare/confirm path, never during UI rendering.
    pub fn availability(
        state: &Snapshot,
        id: Id,
        busy_rooms: &BTreeSet<Id>,
        draft_rooms: &BTreeSet<Id>,
    ) -> Result<()> {
        Self::capture(state, id, busy_rooms, draft_rooms).map(|_| ())
    }

    pub fn prepare(
        state: &Snapshot,
        id: Id,
        busy_rooms: &BTreeSet<Id>,
        draft_rooms: &BTreeSet<Id>,
    ) -> Result<Self> {
        // Validate all current durable references, including group pending
        // owner/member epochs. Never repair a malformed snapshot to enable
        // deletion, regardless of local availability presentation.
        state.validate()?;
        let summary = Self::capture(state, id, busy_rooms, draft_rooms)?;
        Ok(Self {
            id: Id::new_v4(),
            summary,
        })
    }

    pub fn current(
        &self,
        state: &Snapshot,
        busy_rooms: &BTreeSet<Id>,
        draft_rooms: &BTreeSet<Id>,
    ) -> bool {
        state.validate().is_ok() && self.display_current(state, busy_rooms, draft_rooms)
    }

    /// A cheap presentation check for the already-open review. The actual
    /// confirmation still invokes current() with full model validation.
    pub fn display_current(
        &self,
        state: &Snapshot,
        busy_rooms: &BTreeSet<Id>,
        draft_rooms: &BTreeSet<Id>,
    ) -> bool {
        Self::capture(state, self.summary.room, busy_rooms, draft_rooms)
            .is_ok_and(|current| current == self.summary)
    }
}
impl Store {
    /// Explicit approval removes exactly one eligible local record in a
    /// single durable Store commit. No pruning or repair of other references.
    pub fn confirm_empty_room_removal(
        &self,
        state: &mut Snapshot,
        review: &ArchivedEmptyRoomRemovalReview,
        busy_rooms: &BTreeSet<Id>,
        draft_rooms: &BTreeSet<Id>,
        approved: bool,
    ) -> Result<()> {
        if !approved || !review.current(state, busy_rooms, draft_rooms) {
            return Err(Error::Conflict);
        }
        let mut next = state.clone();
        let index = next
            .rooms
            .iter()
            .position(|r| r.id == review.summary.room)
            .ok_or(Error::NotFound)?;
        next.rooms.remove(index);
        // Store validates both model and strict persisted projection content.
        // Validate the successor without reconciling any references.
        next.validate()?;
        self.save(&next)?;
        *state = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Account, Delivery, Message, Provider, Role,
        room_notes::{RoomNoteReview, RoomNoteScope},
    };
    use serde_json::Value;
    fn fixture() -> (Snapshot, Id, Id, Id) {
        let mut state = Snapshot::default();
        let a = Account::new(
            "Former member",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let b = Account::new(
            "Other member",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let a_id = a.id;
        let b_id = b.id;
        state.add_account(a).unwrap();
        state.add_account(b).unwrap();
        state
            .append(
                a_id,
                Message::new(
                    Role::Assistant,
                    "Independent direct history".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        let target = state
            .create_owned_room("Same name", vec![a_id], RoomMode::Manual)
            .unwrap();
        let other = state
            .create_owned_room("Same name", vec![b_id], RoomMode::Manual)
            .unwrap();
        state.set_room_pinned(other, false, true).unwrap();
        state.remove_owned_member(target, a_id).unwrap();
        (state, target, other, a_id)
    }
    fn roomless(state: &Snapshot, target: Id) -> Value {
        let mut v = serde_json::to_value(state).unwrap();
        v["rooms"]
            .as_array_mut()
            .unwrap()
            .retain(|r| r["id"] != serde_json::json!(target));
        v
    }
    #[test]
    fn exact_zero_record_delete_preserves_everything_else() {
        let (mut state, target, other, a) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let none = BTreeSet::new();
        store.save(&state).unwrap();
        let before = roomless(&state, target);
        let review = ArchivedEmptyRoomRemovalReview::prepare(&state, target, &none, &none).unwrap();
        let summary = review.summary();
        assert_eq!(summary.room, target);
        assert!(summary.archived && !summary.pinned);
        assert_eq!(
            (
                summary.members,
                summary.messages,
                summary.forward_records,
                summary.projection_records,
                summary.pending_turns,
                summary.note_records
            ),
            (0, 0, 0, 0, 0, 0)
        );
        let bytes = std::fs::read(&path).unwrap();
        assert!(
            store
                .confirm_empty_room_removal(&mut state, &review, &none, &none, false)
                .is_err()
        );
        assert!(
            store
                .confirm_empty_room_removal(
                    &mut state,
                    &review,
                    &BTreeSet::from([target]),
                    &none,
                    true
                )
                .is_err()
        );
        assert!(
            store
                .confirm_empty_room_removal(
                    &mut state,
                    &review,
                    &none,
                    &BTreeSet::from([target]),
                    true
                )
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        // Unrelated group and busy/draft scope are not touched.
        store
            .confirm_empty_room_removal(
                &mut state,
                &review,
                &BTreeSet::from([other]),
                &BTreeSet::from([other]),
                true,
            )
            .unwrap();
        assert_eq!(serde_json::to_value(&state).unwrap(), before);
        assert_eq!(serde_json::to_value(store.load().unwrap()).unwrap(), before);
        assert!(state.require_direct_owner(a).is_ok());
        assert_eq!(state.messages(a)[0].text, "Independent direct history");
        assert!(state.is_room_pinned(other));
        assert!(
            store
                .confirm_empty_room_removal(&mut state, &review, &none, &none, true)
                .is_err()
        );
    }
    #[test]
    fn active_used_pinned_and_changed_record_are_rejected() {
        let (mut state, target, other, _) = fixture();
        let none = BTreeSet::new();
        assert!(ArchivedEmptyRoomRemovalReview::prepare(&state, other, &none, &none).is_err());
        let review = ArchivedEmptyRoomRemovalReview::prepare(&state, target, &none, &none).unwrap();
        state.set_room_pinned(target, false, true).unwrap();
        assert!(!review.current(&state, &none, &none));
        assert!(ArchivedEmptyRoomRemovalReview::prepare(&state, target, &none, &none).is_err());
        state.set_room_pinned(target, true, false).unwrap();
        let index = state.rooms.iter().position(|r| r.id == target).unwrap();
        state.rooms[index].name = "Changed name".into();
        assert!(!review.current(&state, &none, &none));
        state.rooms[index].turns = 1;
        assert!(ArchivedEmptyRoomRemovalReview::prepare(&state, target, &none, &none).is_err());
        state.rooms[index].turns = 0;
        state.rooms[index].max_depth = 1;
        assert!(ArchivedEmptyRoomRemovalReview::prepare(&state, target, &none, &none).is_err());
        state.rooms[index].max_depth = 0;
        state.rooms[index].messages.push(
            Message::new(
                Role::User,
                "Only local group record".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap(),
        );
        state.validate().unwrap();
        assert!(ArchivedEmptyRoomRemovalReview::prepare(&state, target, &none, &none).is_err());
    }
    #[test]
    fn notes_even_revision_only_and_durable_bridge_references_are_rejected() {
        let (mut state, target, other, _) = fixture();
        let none = BTreeSet::new();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        store.save(&state).unwrap();
        let original =
            ArchivedEmptyRoomRemovalReview::prepare(&state, target, &none, &none).unwrap();
        let scope = RoomNoteScope::capture(&state, target).unwrap();
        let note = RoomNoteReview::prepare(&state, &scope, Some("Local note")).unwrap();
        store.save_room_note(&mut state, &note).unwrap();
        assert!(ArchivedEmptyRoomRemovalReview::prepare(&state, target, &none, &none).is_err());
        let scope = RoomNoteScope::capture(&state, target).unwrap();
        let note = RoomNoteReview::prepare(&state, &scope, None).unwrap();
        store.save_room_note(&mut state, &note).unwrap();
        assert_eq!(state.room_note(target).unwrap(), None);
        let bytes = std::fs::read(&path).unwrap();
        assert!(
            store
                .confirm_empty_room_removal(&mut state, &original, &none, &none, true)
                .is_err()
        );
        assert!(ArchivedEmptyRoomRemovalReview::prepare(&state, target, &none, &none).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        let (mut state, target, _, _) = fixture();
        state
            .slack
            .attach_identity(crate::slack::Identity {
                team: "T123".into(),
                bot_user: "U123".into(),
            })
            .unwrap();
        state.slack_bind(target, "C123", None).unwrap();
        state.validate().unwrap();
        assert!(ArchivedEmptyRoomRemovalReview::prepare(&state, target, &none, &none).is_err());
        // Earlier saved other room not removed or modified by rejection.
        assert!(store.load().unwrap().is_room_pinned(other));
    }
}
