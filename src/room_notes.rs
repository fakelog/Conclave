//! Local pinned group notes, adapted from BotArk RoomMemorySection.
//! Deliberately not model-generated memory, transcript folding or outbound
//! context. Stored notes are never automatically included in messages, exports
//! or prompts; a separate explicit manual review may copy a note into one prompt.
use crate::{Account, Error, Id, MemberEpoch, Result, Snapshot, Store, active_route::RouteUse};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Upstream textarea limit is 800 UTF-16 code units (not UTF-8 bytes).
pub const MAX_NOTE_UNITS: usize = 800;
const MAX_ROOM_NOTES: usize = 512;

fn normalized_note(raw: &str) -> Result<&str> {
    if raw.len() > MAX_NOTE_UNITS * 3 || raw.encode_utf16().count() > MAX_NOTE_UNITS {
        return Err(Error::Limit);
    }
    let text = raw.trim();
    if text.is_empty()
        || raw
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(Error::Invalid(
            "nonempty local group note (800 UTF-16 units)",
        ));
    }
    Ok(text)
}

/// A removed note retains only its opaque revision to prevent an old
/// "create" review being reused after create→remove returns to absence.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RoomNoteRecord {
    room: Id,
    revision: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text: Option<String>,
}
impl std::fmt::Debug for RoomNoteRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoomNoteRecord")
            .field("room", &self.room)
            .field("revision", &self.revision)
            .field("has_text", &self.text.is_some())
            .finish()
    }
}
pub(crate) fn validate_records(records: &[RoomNoteRecord], rooms: &BTreeSet<Id>) -> Result<()> {
    if records.len() > MAX_ROOM_NOTES {
        return Err(Error::Limit);
    }
    let mut seen = BTreeSet::new();
    let mut revisions = BTreeSet::new();
    for record in records {
        if record.room.is_nil()
            || record.revision.is_nil()
            || !rooms.contains(&record.room)
            || !seen.insert(record.room)
            || !revisions.insert(record.revision)
        {
            return Err(Error::Conflict);
        }
        if let Some(text) = record.text.as_deref()
            && normalized_note(text)? != text
        {
            return Err(Error::Conflict);
        }
    }
    Ok(())
}
impl Snapshot {
    fn room_note_record(&self, room: Id) -> Result<Option<&RoomNoteRecord>> {
        if room.is_nil() {
            return Err(Error::Invalid("group note ID"));
        }
        let mut rooms = self.rooms.iter().filter(|r| r.id == room);
        if rooms.next().is_none() {
            return Err(Error::NotFound);
        }
        if rooms.next().is_some() {
            return Err(Error::Conflict);
        }
        let mut records = self.room_notes.iter().filter(|r| r.room == room);
        let record = records.next();
        if records.next().is_some() {
            return Err(Error::Conflict);
        }
        Ok(record)
    }

    /// Includes a revision-only record left after a note is removed. An
    /// empty-room removal must not silently dispose of this history.
    pub(crate) fn has_room_note_record(&self, room: Id) -> Result<bool> {
        Ok(self.room_note_record(room)?.is_some())
    }

    /// Local display only, including archived groups. No provider memory.
    pub fn room_note(&self, room: Id) -> Result<Option<&str>> {
        Ok(self.room_note_record(room)?.and_then(|r| r.text.as_deref()))
    }
}

/// Captures the exact painted group identity, name, ordered member account
/// records and continuous membership epochs, plus previous note revision.
/// Busy work does not block display-only notes: no route, queue, credentials,
/// transcript or schedule changes, and no note is automatically sent with a turn.
#[derive(Clone, PartialEq, Eq)]
pub struct RoomNoteScope {
    room: Id,
    name: String,
    members: Vec<(Account, MemberEpoch)>,
    prior: Option<RoomNoteRecord>,
}
impl RoomNoteScope {
    pub fn capture(state: &Snapshot, room: Id) -> Result<Self> {
        let prior = state.room_note_record(room)?.cloned();
        let group = state
            .rooms
            .iter()
            .find(|r| r.id == room)
            .ok_or(Error::NotFound)?;
        let members = group
            .members
            .iter()
            .map(|&member| {
                let account = state
                    .active_account(member, RouteUse::Group(room))?
                    .account();
                Ok((account.clone(), group.member_epoch(member)?))
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            room,
            name: group.name.clone(),
            members,
            prior,
        })
    }
    pub fn room(&self) -> Id {
        self.room
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn text(&self) -> Option<&str> {
        self.prior.as_ref().and_then(|r| r.text.as_deref())
    }
    pub fn matches(&self, state: &Snapshot) -> bool {
        Self::capture(state, self.room).is_ok_and(|current| current == *self)
    }
}

/// Explicit create/update (Some text) or removal (None). Empty text is not
/// implicit deletion. Every successful review has its own opaque UUID.
#[derive(Clone, PartialEq, Eq)]
pub struct RoomNoteReview {
    id: Id,
    scope: RoomNoteScope,
    desired: Option<String>,
}
impl RoomNoteReview {
    pub fn prepare(state: &Snapshot, scope: &RoomNoteScope, desired: Option<&str>) -> Result<Self> {
        if !scope.matches(state) {
            return Err(Error::Conflict);
        }
        let desired = desired.map(normalized_note).transpose()?.map(str::to_owned);
        if desired.as_deref() == scope.text() {
            return Err(Error::Invalid("unchanged local group note"));
        }
        Ok(Self {
            id: Id::new_v4(),
            scope: scope.clone(),
            desired,
        })
    }
    pub fn id(&self) -> Id {
        self.id
    }
    pub fn room(&self) -> Id {
        self.scope.room()
    }
    pub fn name(&self) -> &str {
        self.scope.name()
    }
    pub fn previous(&self) -> Option<&str> {
        self.scope.text()
    }
    pub fn desired(&self) -> Option<&str> {
        self.desired.as_deref()
    }
    fn apply(&self, state: &mut Snapshot) -> Result<()> {
        if !self.scope.matches(state) {
            return Err(Error::Conflict);
        }
        if self.desired.as_deref() == self.scope.text() {
            return Err(Error::Conflict);
        }
        let record = RoomNoteRecord {
            room: self.room(),
            revision: self.id,
            text: self.desired.clone(),
        };
        if let Some(existing) = state.room_notes.iter_mut().find(|r| r.room == record.room) {
            *existing = record;
        } else {
            if state.room_notes.len() >= MAX_ROOM_NOTES {
                return Err(Error::Limit);
            }
            state.room_notes.push(record);
        }
        Ok(())
    }
}
impl Store {
    pub fn save_room_note(&self, state: &mut Snapshot, review: &RoomNoteReview) -> Result<()> {
        let mut next = state.clone();
        review.apply(&mut next)?;
        self.save(&next)?;
        *state = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Delivery, Message, Provider, Role, RoomMode};
    fn fixture() -> (Snapshot, Id, Id, Id, Id) {
        let mut s = Snapshot::default();
        let a = Account::new("A", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        let b = Account::new("B", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        let (a_id, b_id) = (a.id, b.id);
        s.add_account(a).unwrap();
        s.add_account(b).unwrap();
        let one = s
            .create_owned_room("Same name", vec![a_id], RoomMode::Manual)
            .unwrap();
        let two = s
            .create_owned_room("Same name", vec![b_id], RoomMode::Manual)
            .unwrap();
        (s, one, two, a_id, b_id)
    }
    fn open(s: &Snapshot) -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(s).unwrap();
        (dir, store)
    }
    fn json(s: &Snapshot) -> serde_json::Value {
        serde_json::to_value(s).unwrap()
    }
    #[test]
    fn local_note_create_edit_remove_revision_archive_and_rollback() {
        let (mut s, one, two, a, _) = fixture();
        s.append(
            a,
            Message::new(
                Role::Assistant,
                "private history".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
        s.rooms[0].messages.push(
            Message::new(
                Role::Assistant,
                "public history".into(),
                Some(a),
                Delivery::Accepted,
            )
            .unwrap(),
        );
        s.set_room_pinned(one, false, true).unwrap();
        let legacy = json(&s);
        assert!(legacy.get("room_notes").is_none());
        let restored: Snapshot = serde_json::from_value(legacy.clone()).unwrap();
        assert_eq!(restored.room_note(one).unwrap(), None);
        assert_eq!(restored.room_note(two).unwrap(), None);
        let (dir, store) = open(&s);
        let old_scope = RoomNoteScope::capture(&s, one).unwrap();
        let stale_create = RoomNoteReview::prepare(&s, &old_scope, Some("old request")).unwrap();
        let create =
            RoomNoteReview::prepare(&s, &old_scope, Some("  local notes\nsecond line  ")).unwrap();
        assert_ne!(stale_create.id(), create.id());
        assert!(
            Store::new(dir.path().join("unlocked.json"))
                .save_room_note(&mut s, &create)
                .is_err()
        );
        assert_eq!(json(&s), legacy);
        store.save_room_note(&mut s, &create).unwrap();
        assert_eq!(s.room_note(one).unwrap(), Some("local notes\nsecond line"));
        assert_eq!(s.room_note(two).unwrap(), None);
        let mut compare = json(&s);
        compare.as_object_mut().unwrap().remove("room_notes");
        assert_eq!(compare, legacy);
        assert_eq!(
            store.load().unwrap().room_note(one).unwrap(),
            s.room_note(one).unwrap()
        );
        let edit = RoomNoteReview::prepare(
            &s,
            &RoomNoteScope::capture(&s, one).unwrap(),
            Some("revised"),
        )
        .unwrap();
        store.save_room_note(&mut s, &edit).unwrap();
        assert!(store.save_room_note(&mut s, &create).is_err());
        s.remove_owned_member(one, a).unwrap();
        store.save(&s).unwrap();
        assert_eq!(s.room_note(one).unwrap(), Some("revised"));
        assert!(s.is_room_pinned(one));
        assert!(s.require_direct_owner(a).is_ok());
        let remove =
            RoomNoteReview::prepare(&s, &RoomNoteScope::capture(&s, one).unwrap(), None).unwrap();
        store.save_room_note(&mut s, &remove).unwrap();
        assert_eq!(s.room_note(one).unwrap(), None);
        assert!(
            !json(&s)["room_notes"][0]
                .as_object()
                .unwrap()
                .contains_key("text")
        );
        assert!(store.save_room_note(&mut s, &stale_create).is_err());
        assert_eq!(store.load().unwrap().room_note(one).unwrap(), None);
        // ABA on same exact name/roster, with no membership mutation.
        let scope = RoomNoteScope::capture(&s, two).unwrap();
        let old = RoomNoteReview::prepare(&s, &scope, Some("old")).unwrap();
        let fresh = RoomNoteReview::prepare(&s, &scope, Some("fresh")).unwrap();
        store.save_room_note(&mut s, &fresh).unwrap();
        let remove =
            RoomNoteReview::prepare(&s, &RoomNoteScope::capture(&s, two).unwrap(), None).unwrap();
        store.save_room_note(&mut s, &remove).unwrap();
        assert!(store.save_room_note(&mut s, &old).is_err());
    }
    #[test]
    fn exact_scope_stale_name_epoch_and_validation_fail_closed() {
        let (s, one, two, a, _) = fixture();
        let scope = RoomNoteScope::capture(&s, one).unwrap();
        for raw in ["", "   ", "bad\0text", "\u{0001}", "\u{0085}"] {
            assert!(RoomNoteReview::prepare(&s, &scope, Some(raw)).is_err());
        }
        let allowed = "😀".repeat(400);
        assert!(RoomNoteReview::prepare(&s, &scope, Some(&allowed)).is_ok());
        assert!(RoomNoteReview::prepare(&s, &scope, Some(&(allowed + "a"))).is_err());
        assert!(RoomNoteReview::prepare(&s, &scope, None).is_err());
        assert!(RoomNoteScope::capture(&s, Id::new_v4()).is_err());
        let review = RoomNoteReview::prepare(&s, &scope, Some("note")).unwrap();
        let mut changed = s.clone();
        changed.rooms[0].name = "Changed".into();
        let (_dir, store) = open(&changed);
        let before = json(&changed);
        assert!(store.save_room_note(&mut changed, &review).is_err());
        assert_eq!(json(&changed), before);
        let mut changed = s.clone();
        changed.remove_owned_member(one, a).unwrap();
        changed.add_owned_member(one, a).unwrap();
        let (_dir, store) = open(&changed);
        assert!(store.save_room_note(&mut changed, &review).is_err());
        let mut changed = s.clone();
        changed.rooms.push(changed.rooms[0].clone());
        assert!(RoomNoteScope::capture(&changed, one).is_err());
        let mut changed = s.clone();
        changed.room_notes.push(RoomNoteRecord {
            room: two,
            revision: Id::new_v4(),
            text: Some("note".into()),
        });
        changed.room_notes.push(changed.room_notes[0].clone());
        assert!(changed.validate().is_err());
        changed.room_notes.pop();
        changed.room_notes[0].room = Id::new_v4();
        assert!(changed.validate().is_err());
    }
    #[test]
    fn note_during_queued_work_does_not_change_prompt_route_or_claim() {
        let (mut s, one, _, a, _) = fixture();
        s.rooms[0]
            .submit("original queued prompt".into(), &[a])
            .unwrap();
        let (_dir, store) = open(&s);
        let before = json(&s);
        let review = RoomNoteReview::prepare(
            &s,
            &RoomNoteScope::capture(&s, one).unwrap(),
            Some("not outbound context"),
        )
        .unwrap();
        store.save_room_note(&mut s, &review).unwrap();
        let mut compare = json(&s);
        compare.as_object_mut().unwrap().remove("room_notes");
        assert_eq!(compare, before);
        assert_eq!(s.rooms[0].queue[0].prompt, "original queued prompt");
        assert!(s.require_group_owner(one, a).is_ok());
    }
}
