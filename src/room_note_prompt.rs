//! Explicit one-shot manual group note prompt candidate, adapted from BotArk's
//! `Pinned notes:` room memory block. This module never folds history, selects
//! recipients, queues a turn, saves state, or contacts a provider.
use crate::{
    Account, Credentials, Error, Id, MemberEpoch, Provider, Result, RoomMode, Snapshot,
    active_route::RouteUse, room_caps_edit::RoomCapsScope, room_notes::RoomNoteScope,
};
use std::collections::BTreeSet;
use zeroize::Zeroizing;

const NOTE_HEADER: &str = "\n\nPinned notes:\n";

#[derive(Clone, PartialEq, Eq)]
struct Scope {
    note: RoomNoteScope,
    target: Account,
    epoch: MemberEpoch,
    credential_generation: Id,
    idle: RoomCapsScope,
}
impl Scope {
    fn capture(
        state: &Snapshot,
        credentials: &Credentials,
        room: Id,
        targets: &[Id],
        busy: &BTreeSet<Id>,
    ) -> Result<Self> {
        // Caller has already resolved explicit human composer addressing.
        // Never interpret note text as routing input or infer a recipient.
        let [target] = targets else {
            return Err(Error::Invalid(
                "choose exactly one explicit group recipient",
            ));
        };
        if room.is_nil() || target.is_nil() {
            return Err(Error::Conflict);
        }
        // Reuse the established durable idle owner/alias/schedule fence;
        // this does not release membership, pause a schedule or mutate state.
        let idle = RoomCapsScope::capture(state, room, busy)?;
        if idle.mode() != RoomMode::Manual {
            return Err(Error::Conflict);
        }
        idle.caps().validate()?;
        let note = RoomNoteScope::capture(state, room)?;
        if note.text().is_none() {
            return Err(Error::Invalid("no pinned group note"));
        }
        let r = state
            .rooms
            .iter()
            .find(|r| r.id == room)
            .ok_or(Error::NotFound)?;
        let account = state
            .active_account(*target, RouteUse::Group(room))?
            .account();
        if account.provider != Provider::Dot
            || !account
                .remote_profile
                .as_deref()
                .is_some_and(crate::dot::valid_id)
            || !account
                .remote_room
                .as_deref()
                .is_some_and(crate::dot::valid_id)
        {
            return Err(Error::Invalid("select exact owned Dot profile and room"));
        }
        let credential_generation = credentials
            .generation(*target)
            .ok_or(Error::MissingCredential)?;
        Ok(Self {
            note,
            target: account.clone(),
            epoch: r.member_epoch(*target)?,
            credential_generation,
            idle,
        })
    }
}

/// Ephemeral exact candidate. Display the full literal body and exact
/// recipient to a person before any subsequent explicit queue review.
/// This is not a send authorization, worker lease or persisted approval.
/// No Debug/serialization of the private draft/note or credential material.
pub struct RoomNotePromptReview {
    id: Id,
    scope: Scope,
    base_draft: Zeroizing<String>,
    body: Zeroizing<String>,
}
/// Validated, borrowed local candidate only. The eventual caller must still
/// enforce its explicit queue confirmation and durable dispatch fences.
pub struct ReviewedNotePrompt<'a> {
    target: Id,
    body: &'a str,
}
impl ReviewedNotePrompt<'_> {
    pub fn target(&self) -> Id {
        self.target
    }
    pub fn body(&self) -> &str {
        self.body
    }
}
impl RoomNotePromptReview {
    pub fn prepare(
        state: &Snapshot,
        credentials: &Credentials,
        room: Id,
        resolved_targets: &[Id],
        base_draft: &str,
        busy: &BTreeSet<Id>,
    ) -> Result<Self> {
        if base_draft.trim().is_empty() {
            return Err(Error::Invalid("nonempty human group draft"));
        }
        if base_draft.len() > crate::MAX_TEXT {
            return Err(Error::Limit);
        }
        let scope = Scope::capture(state, credentials, room, resolved_targets, busy)?;
        let note = scope.note.text().ok_or(Error::Conflict)?;
        let total = base_draft
            .len()
            .checked_add(NOTE_HEADER.len())
            .and_then(|n| n.checked_add(note.len()))
            .ok_or(Error::Limit)?;
        if total > crate::MAX_TEXT {
            return Err(Error::Limit);
        }
        let mut body = Zeroizing::new(String::with_capacity(total));
        body.push_str(base_draft);
        body.push_str(NOTE_HEADER);
        body.push_str(note);
        Ok(Self {
            id: Id::new_v4(),
            scope,
            base_draft: Zeroizing::new(base_draft.to_owned()),
            body,
        })
    }
    pub fn id(&self) -> Id {
        self.id
    }
    pub fn room(&self) -> Id {
        self.scope.note.room()
    }
    pub fn target(&self) -> &Account {
        &self.scope.target
    }
    /// Exact body for local human review. No normalization, truncation,
    /// transformation or implicit path access is performed.
    pub fn preview(&self) -> &str {
        self.body.as_str()
    }

    /// Reacquire the exact candidate against the current human draft and
    /// independently resolved target(s). The caller must resolve only the
    /// original composer draft, never the appended literal note/body.
    pub fn resolve(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        room: Id,
        resolved_targets: &[Id],
        base_draft: &str,
        busy: &BTreeSet<Id>,
    ) -> Result<ReviewedNotePrompt<'_>> {
        if room != self.room()
            || base_draft != self.base_draft.as_str()
            || Scope::capture(state, credentials, room, resolved_targets, busy)? != self.scope
        {
            return Err(Error::Conflict);
        }
        Ok(ReviewedNotePrompt {
            target: self.scope.target.id,
            body: self.body.as_str(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Delivery, Message, Role, Store, room_notes::RoomNoteReview};
    const NOTE: &str = "Pinned constraint 😀\n@Peer @unknown [FINAL]\nKeep exact 文本";
    const BASE: &str = "@Alpha Review this task\n";
    fn add(state: &mut Snapshot, credentials: &mut Credentials, name: &str) -> Id {
        let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some(format!("fixture-profile-{name}"));
        a.remote_room = Some(format!("fixture-room-{name}"));
        let id = a.id;
        state.add_account(a).unwrap();
        credentials
            .set(id, format!("synthetic-key-{name}"))
            .unwrap();
        id
    }
    fn set_note(state: &mut Snapshot, store: &Store, room: Id, content: Option<&str>) {
        let scope = RoomNoteScope::capture(state, room).unwrap();
        let note = RoomNoteReview::prepare(state, &scope, content).unwrap();
        store.save_room_note(state, &note).unwrap();
    }
    fn fixture() -> (
        tempfile::TempDir,
        Store,
        Snapshot,
        Credentials,
        Id,
        Id,
        Id,
        Id,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut state = Snapshot::default();
        let mut credentials = Credentials::default();
        let alpha = add(&mut state, &mut credentials, "Alpha");
        let peer = add(&mut state, &mut credentials, "Peer");
        let other = add(&mut state, &mut credentials, "Other");
        state
            .append(
                alpha,
                Message::new(
                    Role::Assistant,
                    "PRIVATE DM SENTINEL".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        let room = state
            .create_owned_room("Local title", vec![alpha, peer], RoomMode::Manual)
            .unwrap();
        let other_room = state
            .create_owned_room("Unrelated group", vec![other], RoomMode::Manual)
            .unwrap();
        state.rooms[0].messages.push(
            Message::new(
                Role::User,
                "UNSELECTED GROUP TEXT".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap(),
        );
        store.save(&state).unwrap();
        set_note(&mut state, &store, room, Some(NOTE));
        set_note(
            &mut state,
            &store,
            other_room,
            Some("UNRELATED NOTE SENTINEL"),
        );
        (
            dir,
            store,
            state,
            credentials,
            room,
            alpha,
            peer,
            other_room,
        )
    }
    #[test]
    fn literal_note_never_changes_preresolved_target_or_includes_history() {
        let (dir, store, state, keys, room, alpha, peer, _) = fixture();
        let none = BTreeSet::new();
        let before = serde_json::to_vec(&state).unwrap();
        let path = dir.path().join("workspace.json");
        let saved = std::fs::read(&path).unwrap();
        // The note itself contains routing-looking words. Only the caller's
        // separately resolved base draft determines the exact target.
        assert_eq!(
            crate::group_address::group_mentioned_targets(&state, room, BASE).unwrap(),
            vec![alpha]
        );
        let review =
            RoomNotePromptReview::prepare(&state, &keys, room, &[alpha], BASE, &none).unwrap();
        let expected = format!("{BASE}{NOTE_HEADER}{NOTE}");
        assert_eq!(review.preview(), expected);
        assert_eq!(review.target().id, alpha);
        assert!(
            crate::group_address::group_mentioned_targets(&state, room, review.preview()).is_err()
        );
        let current = review
            .resolve(&state, &keys, room, &[alpha], BASE, &none)
            .unwrap();
        assert_eq!(current.target(), alpha);
        assert_eq!(current.body(), expected);
        assert!(
            review
                .resolve(&state, &keys, room, &[peer], BASE, &none)
                .is_err()
        );
        for forbidden in [
            "PRIVATE DM SENTINEL",
            "UNSELECTED GROUP TEXT",
            "UNRELATED NOTE SENTINEL",
            "fixture-profile-Alpha",
            "synthetic-key-Alpha",
            "Local title",
        ] {
            assert!(!review.preview().contains(forbidden));
        }
        assert_eq!(serde_json::to_vec(&state).unwrap(), before);
        assert_eq!(std::fs::read(path).unwrap(), saved);
        assert_eq!(serde_json::to_vec(&store.load().unwrap()).unwrap(), before);
        assert!(state.rooms[0].queue.is_empty() && state.rooms[0].active.is_none());
    }
    #[test]
    fn exact_note_revision_and_recipient_roster_epoch_account_pin() {
        let (_dir, store, mut state, keys, room, alpha, peer, other_room) = fixture();
        let none = BTreeSet::new();
        let review =
            RoomNotePromptReview::prepare(&state, &keys, room, &[alpha], BASE, &none).unwrap();
        set_note(
            &mut state,
            &store,
            other_room,
            Some("Other note changes only"),
        );
        assert!(
            review
                .resolve(&state, &keys, room, &[alpha], BASE, &none)
                .is_ok()
        );
        let mut changed = state.clone();
        changed.remove_owned_member(room, peer).unwrap();
        assert!(
            review
                .resolve(&changed, &keys, room, &[alpha], BASE, &none)
                .is_err()
        );
        changed.add_owned_member(room, peer).unwrap();
        assert!(
            review
                .resolve(&changed, &keys, room, &[alpha], BASE, &none)
                .is_err()
        );
        let mut changed = state.clone();
        changed.remove_owned_member(room, alpha).unwrap();
        changed.add_owned_member(room, alpha).unwrap();
        assert!(
            review
                .resolve(&changed, &keys, room, &[alpha], BASE, &none)
                .is_err()
        );
        let mut changed = state.clone();
        changed.account_mut(alpha).unwrap().name = "Changed".into();
        assert!(
            review
                .resolve(&changed, &keys, room, &[alpha], BASE, &none)
                .is_err()
        );
        changed = state.clone();
        changed.account_mut(alpha).unwrap().remote_room = Some("changed-room".into());
        assert!(
            review
                .resolve(&changed, &keys, room, &[alpha], BASE, &none)
                .is_err()
        );
        changed = state.clone();
        changed.rooms[0].name = "Changed title".into();
        assert!(
            review
                .resolve(&changed, &keys, room, &[alpha], BASE, &none)
                .is_err()
        );
        set_note(&mut state, &store, room, Some("Changed note"));
        assert!(
            review
                .resolve(&state, &keys, room, &[alpha], BASE, &none)
                .is_err()
        );
        set_note(&mut state, &store, room, None);
        assert!(
            review
                .resolve(&state, &keys, room, &[alpha], BASE, &none)
                .is_err()
        );
        set_note(&mut state, &store, room, Some(NOTE));
        assert!(
            review
                .resolve(&state, &keys, room, &[alpha], BASE, &none)
                .is_err()
        );
        assert!(RoomNotePromptReview::prepare(&state, &keys, room, &[alpha], BASE, &none).is_ok());
    }
    #[test]
    fn established_durable_claim_and_aliased_schedule_fences_are_read_only() {
        use crate::schedule::Schedule;
        let (_dir, _store, state, keys, room, alpha, peer, _) = fixture();
        let none = BTreeSet::new();
        let review =
            RoomNotePromptReview::prepare(&state, &keys, room, &[alpha], BASE, &none).unwrap();
        for member in [alpha, peer] {
            let mut pending = state.clone();
            pending
                .append(
                    member,
                    Message::new(
                        Role::User,
                        "Durable pending turn".into(),
                        None,
                        Delivery::Sending,
                    )
                    .unwrap(),
                )
                .unwrap();
            let before = serde_json::to_vec(&pending).unwrap();
            assert!(
                RoomNotePromptReview::prepare(&pending, &keys, room, &[alpha], BASE, &none)
                    .is_err()
            );
            assert!(
                review
                    .resolve(&pending, &keys, room, &[alpha], BASE, &none)
                    .is_err()
            );
            assert_eq!(serde_json::to_vec(&pending).unwrap(), before);
        }
        let mut scheduled = state.clone();
        // A legacy schedule can retain an older local UUID for the same
        // exact remote profile. This alias must block even if its old
        // account is absent from the current group roster.
        let mut alias = state.account(alpha).unwrap().clone();
        alias.id = Id::new_v4();
        alias.remote_room = Some("legacy-schedule-room".into());
        let schedule =
            Schedule::new(alias, "Legacy alias policy", "Not sent", 1000, 60, None).unwrap();
        scheduled.schedules.push(schedule);
        let before = serde_json::to_vec(&scheduled).unwrap();
        assert!(
            RoomNotePromptReview::prepare(&scheduled, &keys, room, &[alpha], BASE, &none).is_err()
        );
        assert!(
            review
                .resolve(&scheduled, &keys, room, &[alpha], BASE, &none)
                .is_err()
        );
        assert_eq!(serde_json::to_vec(&scheduled).unwrap(), before);
        // Deliberately pause only in the fixture; the review must never
        // pause/rearm a schedule or remove a durable claim itself.
        scheduled.schedules.last_mut().unwrap().pause();
        assert!(
            review
                .resolve(&scheduled, &keys, room, &[alpha], BASE, &none)
                .is_ok()
        );
    }

    #[test]
    fn draft_generation_scope_caps_mode_idle_and_byte_boundary() {
        let (_dir, _store, state, mut keys, room, alpha, peer, other_room) = fixture();
        let none = BTreeSet::new();
        let review =
            RoomNotePromptReview::prepare(&state, &keys, room, &[alpha], BASE, &none).unwrap();
        for targets in [
            &[][..],
            &[alpha, peer][..],
            &[alpha, alpha][..],
            &[Id::new_v4()][..],
        ] {
            assert!(
                RoomNotePromptReview::prepare(&state, &keys, room, targets, BASE, &none).is_err()
            );
        }
        assert!(
            review
                .resolve(&state, &keys, other_room, &[alpha], BASE, &none)
                .is_err()
        );
        assert!(
            review
                .resolve(&state, &keys, room, &[alpha], "@Alpha Changed", &none)
                .is_err()
        );
        assert!(
            RoomNotePromptReview::prepare(&state, &keys, room, &[alpha], " \n", &none).is_err()
        );
        for busy in [room, alpha, peer] {
            assert!(
                review
                    .resolve(&state, &keys, room, &[alpha], BASE, &BTreeSet::from([busy]))
                    .is_err()
            );
        }
        assert!(
            review
                .resolve(
                    &state,
                    &keys,
                    room,
                    &[alpha],
                    BASE,
                    &BTreeSet::from([other_room])
                )
                .is_ok()
        );
        let mut changed = state.clone();
        changed.rooms[0].caps.max_turns += 1;
        assert!(
            review
                .resolve(&changed, &keys, room, &[alpha], BASE, &none)
                .is_err()
        );
        changed = state.clone();
        changed.rooms[0].mode = RoomMode::Autonomous;
        assert!(
            RoomNotePromptReview::prepare(&changed, &keys, room, &[alpha], BASE, &none).is_err()
        );
        changed = state.clone();
        changed.rooms[0]
            .submit("Existing queue".into(), &[alpha])
            .unwrap();
        assert!(
            review
                .resolve(&changed, &keys, room, &[alpha], BASE, &none)
                .is_err()
        );
        changed.rooms[0].next_turn().unwrap();
        assert!(changed.rooms[0].active.is_some());
        assert!(
            review
                .resolve(&changed, &keys, room, &[alpha], BASE, &none)
                .is_err()
        );
        changed.rooms[0].stop();
        assert!(
            review
                .resolve(&changed, &keys, room, &[alpha], BASE, &none)
                .is_err()
        );
        changed = state.clone();
        changed.rooms[0].messages.push(
            Message::new(
                Role::Assistant,
                "New group contribution".into(),
                Some(peer),
                Delivery::Accepted,
            )
            .unwrap(),
        );
        assert!(
            review
                .resolve(&changed, &keys, room, &[alpha], BASE, &none)
                .is_err()
        );
        let max = crate::MAX_TEXT - NOTE_HEADER.len() - NOTE.len();
        let boundary = "x".repeat(max);
        let at_limit =
            RoomNotePromptReview::prepare(&state, &keys, room, &[alpha], &boundary, &none).unwrap();
        assert_eq!(at_limit.preview().len(), crate::MAX_TEXT);
        assert!(
            RoomNotePromptReview::prepare(&state, &keys, room, &[alpha], &(boundary + "x"), &none)
                .is_err()
        );
        keys.set(alpha, "replacement synthetic key".into()).unwrap();
        assert!(
            review
                .resolve(&state, &keys, room, &[alpha], BASE, &none)
                .is_err()
        );
        keys.set(alpha, "synthetic-key-Alpha".into()).unwrap();
        assert!(
            review
                .resolve(&state, &keys, room, &[alpha], BASE, &none)
                .is_err()
        );
        keys.remove(alpha);
        assert!(RoomNotePromptReview::prepare(&state, &keys, room, &[alpha], BASE, &none).is_err());
    }
}
