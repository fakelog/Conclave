//! Private per-bot local notes, adapted from BotArk InfoPanel's private notes.
//! They are local workspace metadata, separate from Account (route identity),
//! transcript, remote memory, group projections, and prompt context.
use crate::{Account, Error, Id, Provider, Result, Snapshot, Store};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const MAX_ACCOUNT_NOTE_UNITS: usize = 4000;
const MAX_ACCOUNT_NOTES: usize = 512;

fn validate_text(text: &str) -> Result<()> {
    if text.len() > MAX_ACCOUNT_NOTE_UNITS * 3
        || text.encode_utf16().count() > MAX_ACCOUNT_NOTE_UNITS
    {
        return Err(Error::Limit);
    }
    if text.trim().is_empty()
        || text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(Error::Invalid("nonempty private account note"));
    }
    Ok(())
}

/// Revision-only tombstones fence stale create reviews after explicit
/// create→remove. Text is intentionally excluded from Debug output.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AccountNoteRecord {
    account: Id,
    revision: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text: Option<String>,
}
impl std::fmt::Debug for AccountNoteRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccountNoteRecord")
            .field("account", &self.account)
            .field("revision", &self.revision)
            .field("has_text", &self.text.is_some())
            .finish()
    }
}

pub(crate) fn validate_records(records: &[AccountNoteRecord], accounts: &[Account]) -> Result<()> {
    if records.len() > MAX_ACCOUNT_NOTES {
        return Err(Error::Limit);
    }
    let mut seen = BTreeSet::new();
    let mut revisions = BTreeSet::new();
    for record in records {
        if record.account.is_nil()
            || record.revision.is_nil()
            || !accounts
                .iter()
                .any(|a| a.id == record.account && a.provider == Provider::Dot)
            || !seen.insert(record.account)
            || !revisions.insert(record.revision)
        {
            return Err(Error::Conflict);
        }
        if let Some(text) = record.text.as_deref() {
            validate_text(text)?;
        }
    }
    Ok(())
}

impl Snapshot {
    fn account_note_record(&self, account: Id) -> Result<Option<&AccountNoteRecord>> {
        let mut accounts = self.accounts.iter().filter(|a| a.id == account);
        let a = accounts.next().ok_or(Error::NotFound)?;
        if account.is_nil() || a.provider != Provider::Dot || accounts.next().is_some() {
            return Err(Error::Conflict);
        }
        let mut records = self.account_notes.iter().filter(|r| r.account == account);
        let record = records.next();
        if records.next().is_some() {
            return Err(Error::Conflict);
        }
        Ok(record)
    }

    /// Direct owner only. A group cannot read the notes of its members.
    pub fn account_note(&self, account: Id) -> Result<Option<&str>> {
        self.require_direct_owner(account)?;
        Ok(self
            .account_note_record(account)?
            .and_then(|r| r.text.as_deref()))
    }

    /// Account removal must not silently destroy a private note. Remove
    /// explicitly first; the revision-only tombstone may then be cleaned up
    /// with the account. This is also independent of any route or credential.
    pub(crate) fn require_no_private_account_note(&self, account: Id) -> Result<()> {
        if self
            .account_note_record(account)?
            .is_some_and(|record| record.text.is_some())
        {
            return Err(Error::Invalid("remove the private account note first"));
        }
        Ok(())
    }

    pub(crate) fn forget_account_note_revision(&mut self, account: Id) -> Result<()> {
        self.require_no_private_account_note(account)?;
        self.account_notes
            .retain(|record| record.account != account);
        Ok(())
    }
}

/// Exact prior note revision and direct account identity. No credential or
/// transport is needed to read/edit local notes. UI pins navigation and
/// credential generation separately; the core always requires direct ownership.
#[derive(Clone, PartialEq, Eq)]
pub struct AccountNoteScope {
    account: Account,
    lifecycle_revision: Option<Id>,
    prior: Option<AccountNoteRecord>,
}
impl AccountNoteScope {
    pub fn capture(state: &Snapshot, account: Id) -> Result<Self> {
        let active = state.active_account(account, crate::active_route::RouteUse::Direct)?;
        let prior = state.account_note_record(account)?.cloned();
        Ok(Self {
            account: active.account().clone(),
            lifecycle_revision: state.account_lifecycle_revision(account)?,
            prior,
        })
    }
    pub fn account(&self) -> &Account {
        &self.account
    }
    pub fn revision(&self) -> Option<Id> {
        self.prior.as_ref().map(|record| record.revision)
    }
    pub fn text(&self) -> Option<&str> {
        self.prior
            .as_ref()
            .and_then(|record| record.text.as_deref())
    }
    pub fn matches(&self, state: &Snapshot) -> bool {
        Self::capture(state, self.account.id).is_ok_and(|current| current == *self)
    }
}

/// Explicit immutable change review. Literal whitespace is retained, and
/// empty/whitespace-only text cannot implicitly delete an existing note.
#[derive(Clone, PartialEq, Eq)]
pub struct AccountNoteReview {
    id: Id,
    scope: AccountNoteScope,
    desired: Option<String>,
}
impl AccountNoteReview {
    pub fn prepare(
        state: &Snapshot,
        scope: &AccountNoteScope,
        desired: Option<&str>,
    ) -> Result<Self> {
        if !scope.matches(state) {
            return Err(Error::Conflict);
        }
        if let Some(text) = desired {
            validate_text(text)?;
        }
        if desired == scope.text() {
            return Err(Error::Invalid("unchanged private account note"));
        }
        Ok(Self {
            id: Id::new_v4(),
            scope: scope.clone(),
            desired: desired.map(str::to_owned),
        })
    }
    pub fn id(&self) -> Id {
        self.id
    }
    pub fn account(&self) -> &Account {
        self.scope.account()
    }
    pub fn previous(&self) -> Option<&str> {
        self.scope.text()
    }
    pub fn desired(&self) -> Option<&str> {
        self.desired.as_deref()
    }
    pub fn current(&self, state: &Snapshot) -> bool {
        self.scope.matches(state)
    }
    fn apply(self, state: &mut Snapshot) -> Result<()> {
        if !self.current(state) {
            return Err(Error::Conflict);
        }
        let record = AccountNoteRecord {
            account: self.scope.account.id,
            revision: self.id,
            text: self.desired,
        };
        if let Some(prior) = state
            .account_notes
            .iter_mut()
            .find(|r| r.account == record.account)
        {
            *prior = record;
        } else {
            if state.account_notes.len() >= MAX_ACCOUNT_NOTES {
                return Err(Error::Limit);
            }
            state.account_notes.push(record);
        }
        Ok(())
    }
}
impl Store {
    /// One exact approval ID, one transaction. Publish only after Store
    /// validation and durable save; route fields and all other records stay
    /// byte-identical.
    pub fn save_account_note(
        &self,
        state: &mut Snapshot,
        review: AccountNoteReview,
        approved: Id,
    ) -> Result<()> {
        if review.id() != approved {
            return Err(Error::Conflict);
        }
        state.validate()?;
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
    use crate::{
        Credentials, Delivery, Message, Role, RoomMode,
        export_html::{HtmlExportReview, TranscriptTarget},
        export_json::JsonExportReview,
    };
    fn fixture() -> (Snapshot, Id, Id) {
        let mut state = Snapshot::default();
        let first = Account::new("Same", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        let other = Account::new("Same", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        let ids = (first.id, other.id);
        state.add_account(first).unwrap();
        state.add_account(other).unwrap();
        (state, ids.0, ids.1)
    }
    fn review(state: &Snapshot, id: Id, text: Option<&str>) -> AccountNoteReview {
        AccountNoteReview::prepare(state, &AccountNoteScope::capture(state, id).unwrap(), text)
            .unwrap()
    }
    fn apply(store: &Store, state: &mut Snapshot, review: AccountNoteReview) -> Result<()> {
        let approved = review.id();
        store.save_account_note(state, review, approved)
    }

    #[test]
    fn private_note_exact_cas_and_route_independence() {
        let (mut state, a, b) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        store.save(&state).unwrap();
        let account_before = state.account(a).unwrap().clone();
        let old_absence = review(&state, a, Some("old create"));
        let literal = "  private fixture\nSecond line\t ";
        let initial = review(&state, a, Some(literal));
        assert!(
            store
                .save_account_note(&mut state, initial.clone(), Id::new_v4())
                .is_err()
        );
        assert!(state.account_note(a).unwrap().is_none());
        assert!(apply(&Store::new(path.clone()), &mut state, initial.clone()).is_err());
        apply(&store, &mut state, initial).unwrap();
        assert_eq!(state.account_note(a).unwrap(), Some(literal));
        assert_eq!(state.account(a).unwrap(), &account_before);
        assert_eq!(state.account_note(b).unwrap(), None);
        assert_eq!(
            store.load().unwrap().account_note(a).unwrap(),
            Some(literal)
        );
        let stale = review(&state, a, Some("stale"));
        let replacement = review(&state, a, Some("new"));
        apply(&store, &mut state, replacement).unwrap();
        let before = std::fs::read(&path).unwrap();
        assert!(apply(&store, &mut state, stale).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), before);
        let remove = review(&state, a, None);
        apply(&store, &mut state, remove).unwrap();
        assert_eq!(state.account_note(a).unwrap(), None);
        assert!(apply(&store, &mut state, old_absence).is_err());
        assert!(
            AccountNoteReview::prepare(
                &state,
                &AccountNoteScope::capture(&state, a).unwrap(),
                Some(" ")
            )
            .is_err()
        );
        assert!(
            AccountNoteReview::prepare(
                &state,
                &AccountNoteScope::capture(&state, a).unwrap(),
                Some(&"😀".repeat(MAX_ACCOUNT_NOTE_UNITS))
            )
            .is_err()
        );
    }

    #[test]
    fn grouped_member_note_inaccessible_and_absent_from_transcript_exports() {
        let (mut state, a, b) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let secret = "private bot note never transcript 3a38";
        let initial = review(&state, a, Some(secret));
        apply(&store, &mut state, initial).unwrap();
        let stale = review(&state, a, Some("new"));
        state
            .append(
                a,
                Message::new(
                    Role::User,
                    "visible direct message".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        let direct = TranscriptTarget::DirectAccount(a);
        let markdown = crate::export::markdown_current(
            &state,
            direct,
            "Direct",
            state.messages(a),
            &Default::default(),
        )
        .unwrap();
        assert!(!markdown.contains(secret));
        let html =
            HtmlExportReview::prepare(&state, direct, &dir.path().join("direct.html")).unwrap();
        let json =
            JsonExportReview::prepare(&state, direct, &dir.path().join("direct.json")).unwrap();
        assert!(!html.html().contains(secret));
        assert!(!json.json().contains(secret));
        let room = state
            .create_owned_room("Group", vec![a, b], RoomMode::Manual)
            .unwrap();
        assert!(state.account_note(a).is_err());
        assert!(AccountNoteScope::capture(&state, a).is_err());
        assert!(apply(&store, &mut state, stale).is_err());
        let group = TranscriptTarget::Group(room);
        let html =
            HtmlExportReview::prepare(&state, group, &dir.path().join("group.html")).unwrap();
        let json =
            JsonExportReview::prepare(&state, group, &dir.path().join("group.json")).unwrap();
        assert!(!html.html().contains(secret));
        assert!(!json.json().contains(secret));
        assert!(state.rooms[0].messages.is_empty());
        state.remove_owned_member(room, a).unwrap();
        assert_eq!(state.account_note(a).unwrap(), Some(secret));
    }

    #[test]
    fn legacy_default_and_explicit_note_removal_before_account_cleanup() {
        let (mut state, a, b) = fixture();
        let plain = serde_json::to_value(&state).unwrap();
        assert!(plain.get("account_notes").is_none());
        assert_eq!(
            serde_json::from_value::<Snapshot>(plain)
                .unwrap()
                .account_note(a)
                .unwrap(),
            None
        );
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let initial = review(&state, a, Some("private first"));
        apply(&store, &mut state, initial).unwrap();
        let second = review(&state, b, Some("private other"));
        apply(&store, &mut state, second).unwrap();
        let mut keys = Credentials::default();
        let protected = BTreeSet::new();
        use crate::account_remove_unused::UnusedDotRemovalReview;
        assert!(UnusedDotRemovalReview::prepare(&state, &keys, a, &protected).is_err());
        let removal = review(&state, a, None);
        apply(&store, &mut state, removal).unwrap();
        let stale = UnusedDotRemovalReview::prepare(&state, &keys, a, &protected).unwrap();
        let replacement = review(&state, a, Some("new private"));
        apply(&store, &mut state, replacement).unwrap();
        assert!(
            stale
                .confirm(&store, &mut state, &mut keys, &protected, true)
                .is_err()
        );
        let removal = review(&state, a, None);
        apply(&store, &mut state, removal).unwrap();
        UnusedDotRemovalReview::prepare(&state, &keys, a, &protected)
            .unwrap()
            .confirm(&store, &mut state, &mut keys, &protected, true)
            .unwrap();
        assert!(state.account(a).is_err());
        assert_eq!(state.account_notes.len(), 1);
        assert_eq!(state.account_note(b).unwrap(), Some("private other"));
        assert!(state.validate().is_ok());
    }
    #[test]
    fn note_record_validation_rejects_malformed_and_debug_is_private() {
        let (mut state, a, _) = fixture();
        let secret = "private validation fixture";
        let record = AccountNoteRecord {
            account: a,
            revision: Id::new_v4(),
            text: Some(secret.into()),
        };
        assert!(!format!("{record:?}").contains(secret));
        state.account_notes.push(record.clone());
        assert!(state.validate().is_ok());
        state.account_notes.push(record.clone());
        assert!(state.validate().is_err());
        state.account_notes.pop();
        state.account_notes[0].account = Id::new_v4();
        assert!(state.validate().is_err());
        state.account_notes[0] = record;
        state.account_notes[0].text = Some("bad\0note".into());
        assert!(state.validate().is_err());
    }
}
