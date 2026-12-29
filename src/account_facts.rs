//! Private short local facts, adapted from BotArk MemoryEditor. The free-form
//! account note, provider memory and outbound conversation context are distinct.
use crate::{Account, Error, Id, Provider, Result, Snapshot, Store};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const MAX_ACCOUNT_FACTS: usize = 64;
pub const MAX_ACCOUNT_FACT_UNITS: usize = 512;
const MAX_FACT_RECORDS: usize = 512;
const MAX_TOTAL_FACTS: usize = 4096;

fn validate_text(text: &str) -> Result<()> {
    if text.len() > MAX_ACCOUNT_FACT_UNITS * 3
        || text.encode_utf16().count() > MAX_ACCOUNT_FACT_UNITS
    {
        return Err(Error::Limit);
    }
    if text.is_empty() || text.trim() != text || text.chars().any(char::is_control) {
        return Err(Error::Invalid("short single-line private fact"));
    }
    Ok(())
}

/// A local user's short fact, not a remote memory entry. Debug excludes text.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccountFact {
    id: Id,
    text: String,
    created_at_ms: u64,
}
impl AccountFact {
    pub fn id(&self) -> Id {
        self.id
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn created_at_ms(&self) -> u64 {
        self.created_at_ms
    }
}
impl std::fmt::Debug for AccountFact {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccountFact")
            .field("id", &self.id)
            .field("created_at_ms", &self.created_at_ms)
            .finish_non_exhaustive()
    }
}

/// The empty list is a revision-only tombstone. Stale create reviews cannot
/// bypass a prior create→forget cycle, and removed text is not retained here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AccountFactRecord {
    account: Id,
    revision: Id,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    facts: Vec<AccountFact>,
}

pub(crate) fn validate_records(records: &[AccountFactRecord], accounts: &[Account]) -> Result<()> {
    if records.len() > MAX_FACT_RECORDS {
        return Err(Error::Limit);
    }
    let mut account_ids = BTreeSet::new();
    let mut revisions = BTreeSet::new();
    let mut fact_ids = BTreeSet::new();
    let mut total = 0;
    for record in records {
        if record.facts.len() > MAX_ACCOUNT_FACTS {
            return Err(Error::Limit);
        }
        total += record.facts.len();
        if total > MAX_TOTAL_FACTS {
            return Err(Error::Limit);
        }
        if record.account.is_nil()
            || record.revision.is_nil()
            || !account_ids.insert(record.account)
            || !revisions.insert(record.revision)
            || !accounts
                .iter()
                .any(|a| a.id == record.account && a.provider == Provider::Dot)
        {
            return Err(Error::Conflict);
        }
        for fact in &record.facts {
            if fact.id.is_nil() || !fact_ids.insert(fact.id) {
                return Err(Error::Conflict);
            }
            validate_text(&fact.text)?;
        }
    }
    Ok(())
}

impl Snapshot {
    fn account_fact_record(&self, id: Id) -> Result<Option<&AccountFactRecord>> {
        let mut accounts = self.accounts.iter().filter(|a| a.id == id);
        let account = accounts.next().ok_or(Error::NotFound)?;
        if id.is_nil() || account.provider != Provider::Dot || accounts.next().is_some() {
            return Err(Error::Conflict);
        }
        let mut records = self.account_facts.iter().filter(|r| r.account == id);
        let row = records.next();
        if records.next().is_some() {
            return Err(Error::Conflict);
        }
        Ok(row)
    }

    /// Only the exact direct owner may observe private facts. Group member
    /// management and transcript/prompt machinery have no read helper here.
    pub fn account_facts(&self, id: Id) -> Result<&[AccountFact]> {
        self.require_direct_owner(id)?;
        Ok(self
            .account_fact_record(id)?
            .map_or(&[], |r| r.facts.as_slice()))
    }

    pub(crate) fn require_no_private_account_facts(&self, id: Id) -> Result<()> {
        if self
            .account_fact_record(id)?
            .is_some_and(|r| !r.facts.is_empty())
        {
            return Err(Error::Invalid("forget all private account facts first"));
        }
        Ok(())
    }

    pub(crate) fn forget_account_fact_revision(&mut self, id: Id) -> Result<()> {
        self.require_no_private_account_facts(id)?;
        self.account_facts.retain(|r| r.account != id);
        Ok(())
    }
}

/// Exact local Account and existing list revision, including empty tombstone.
/// No credential or network access is required for private local metadata.
#[derive(Clone, PartialEq, Eq)]
pub struct AccountFactScope {
    account: Account,
    lifecycle_revision: Option<Id>,
    prior: Option<AccountFactRecord>,
}
impl AccountFactScope {
    pub fn capture(state: &Snapshot, id: Id) -> Result<Self> {
        let active = state.active_account(id, crate::active_route::RouteUse::Direct)?;
        Ok(Self {
            account: active.account().clone(),
            lifecycle_revision: state.account_lifecycle_revision(id)?,
            prior: state.account_fact_record(id)?.cloned(),
        })
    }
    pub fn account(&self) -> &Account {
        &self.account
    }
    pub fn revision(&self) -> Option<Id> {
        self.prior.as_ref().map(|r| r.revision)
    }
    pub fn facts(&self) -> &[AccountFact] {
        self.prior.as_ref().map_or(&[], |r| r.facts.as_slice())
    }
    pub fn matches(&self, state: &Snapshot) -> bool {
        Self::capture(state, self.account.id).is_ok_and(|scope| scope == *self)
    }
}

#[derive(Clone, PartialEq, Eq)]
enum FactChange {
    Add(AccountFact),
    Forget(AccountFact),
}

/// Immutable single-use local review. Forget pins the entire prior fact,
/// including immutable ID, text and creation time, not a list position.
#[derive(Clone, PartialEq, Eq)]
pub struct AccountFactReview {
    id: Id,
    scope: AccountFactScope,
    change: FactChange,
}
impl AccountFactReview {
    pub fn prepare_add(
        state: &Snapshot,
        scope: &AccountFactScope,
        raw: &str,
        now_ms: u64,
    ) -> Result<Self> {
        if !scope.matches(state) {
            return Err(Error::Conflict);
        }
        if scope.facts().len() >= MAX_ACCOUNT_FACTS || raw.len() > MAX_ACCOUNT_FACT_UNITS * 3 {
            return Err(Error::Limit);
        }
        if raw.chars().any(char::is_control) {
            return Err(Error::Invalid("short single-line private fact"));
        }
        // Source MemoryEditor trims single-line whitespace before saving.
        let text = raw.trim();
        validate_text(text)?;
        Ok(Self {
            id: Id::new_v4(),
            scope: scope.clone(),
            change: FactChange::Add(AccountFact {
                id: Id::new_v4(),
                text: text.into(),
                created_at_ms: now_ms,
            }),
        })
    }

    pub fn prepare_forget(state: &Snapshot, scope: &AccountFactScope, fact_id: Id) -> Result<Self> {
        if !scope.matches(state) {
            return Err(Error::Conflict);
        }
        let fact = scope
            .facts()
            .iter()
            .find(|f| f.id == fact_id)
            .ok_or(Error::NotFound)?;
        Ok(Self {
            id: Id::new_v4(),
            scope: scope.clone(),
            change: FactChange::Forget(fact.clone()),
        })
    }

    pub fn id(&self) -> Id {
        self.id
    }
    pub fn account(&self) -> &Account {
        self.scope.account()
    }
    pub fn fact(&self) -> &AccountFact {
        match &self.change {
            FactChange::Add(fact) | FactChange::Forget(fact) => fact,
        }
    }
    pub fn is_forget(&self) -> bool {
        matches!(self.change, FactChange::Forget(_))
    }
    pub fn current(&self, state: &Snapshot) -> bool {
        self.scope.matches(state)
    }

    fn apply(self, state: &mut Snapshot) -> Result<()> {
        if !self.current(state) {
            return Err(Error::Conflict);
        }
        let mut facts = self.scope.facts().to_vec();
        match self.change {
            FactChange::Add(fact) => {
                if facts.len() >= MAX_ACCOUNT_FACTS {
                    return Err(Error::Limit);
                }
                facts.push(fact);
            }
            FactChange::Forget(fact) => {
                let index = facts
                    .iter()
                    .position(|f| f == &fact)
                    .ok_or(Error::Conflict)?;
                facts.remove(index);
            }
        }
        let record = AccountFactRecord {
            account: self.scope.account.id,
            revision: self.id,
            facts,
        };
        if let Some(old) = state
            .account_facts
            .iter_mut()
            .find(|r| r.account == record.account)
        {
            *old = record;
        } else {
            if state.account_facts.len() >= MAX_FACT_RECORDS {
                return Err(Error::Limit);
            }
            state.account_facts.push(record);
        }
        Ok(())
    }
}

impl Store {
    /// Exact reviewed local metadata transaction. No publication until the
    /// complete successor validates and the locked workspace save succeeds.
    pub fn save_account_fact(
        &self,
        state: &mut Snapshot,
        review: AccountFactReview,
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
        account_notes::{AccountNoteReview, AccountNoteScope},
        account_remove_unused::UnusedDotRemovalReview,
        export_html::{HtmlExportReview, TranscriptTarget},
        export_json::JsonExportReview,
    };

    fn fixture() -> (Snapshot, Id, Id) {
        let mut state = Snapshot::default();
        let a = Account::new("Same", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        let b = Account::new("Same", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        let ids = (a.id, b.id);
        state.add_account(a).unwrap();
        state.add_account(b).unwrap();
        (state, ids.0, ids.1)
    }
    fn add(state: &Snapshot, id: Id, text: &str, now: u64) -> AccountFactReview {
        AccountFactReview::prepare_add(
            state,
            &AccountFactScope::capture(state, id).unwrap(),
            text,
            now,
        )
        .unwrap()
    }
    fn forget(state: &Snapshot, id: Id, fact: Id) -> AccountFactReview {
        AccountFactReview::prepare_forget(
            state,
            &AccountFactScope::capture(state, id).unwrap(),
            fact,
        )
        .unwrap()
    }
    fn apply(store: &Store, state: &mut Snapshot, review: AccountFactReview) -> Result<()> {
        let approved = review.id();
        store.save_account_fact(state, review, approved)
    }
    fn opened(state: &Snapshot) -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(state).unwrap();
        (dir, store)
    }

    #[test]
    fn fact_list_exact_independent_cas_and_empty_tombstone() {
        let (mut state, a, b) = fixture();
        let (_dir, store) = opened(&state);
        let old_absence = add(&state, a, "stale", 1);
        let first = add(&state, a, "  private fact 😀  ", 2);
        let first_id = first.fact().id();
        assert_eq!(first.fact().text(), "private fact 😀");
        assert_eq!(first.fact().created_at_ms(), 2);
        assert!(
            store
                .save_account_fact(&mut state, first.clone(), Id::new_v4())
                .is_err()
        );
        assert!(
            apply(
                &Store::new(store.path().to_owned()),
                &mut state,
                first.clone()
            )
            .is_err()
        );
        apply(&store, &mut state, first).unwrap();
        let stale_forget = forget(&state, a, first_id);
        let duplicate = add(&state, a, "private fact 😀", 3);
        assert_ne!(first_id, duplicate.fact().id());
        let duplicate_id = duplicate.fact().id();
        apply(&store, &mut state, duplicate).unwrap();
        assert_eq!(state.account_facts(a).unwrap().len(), 2);
        assert!(state.account_facts(b).unwrap().is_empty());
        let bytes = std::fs::read(store.path()).unwrap();
        assert!(apply(&store, &mut state, stale_forget).is_err());
        assert_eq!(std::fs::read(store.path()).unwrap(), bytes);
        let review = forget(&state, a, first_id);
        apply(&store, &mut state, review).unwrap();
        assert_eq!(state.account_facts(a).unwrap()[0].id(), duplicate_id);
        let review = forget(&state, a, duplicate_id);
        apply(&store, &mut state, review).unwrap();
        assert!(state.account_facts(a).unwrap().is_empty());
        assert!(
            AccountFactScope::capture(&state, a)
                .unwrap()
                .revision()
                .is_some()
        );
        assert!(apply(&store, &mut state, old_absence).is_err());
        assert!(store.load().unwrap().account_facts(a).unwrap().is_empty());
        let persisted = std::fs::read_to_string(store.path()).unwrap();
        assert!(!persisted.contains("private fact"));
    }

    #[test]
    fn facts_separate_from_notes_transcripts_and_group_metadata() {
        let (mut state, a, b) = fixture();
        let (dir, store) = opened(&state);
        let note = AccountNoteReview::prepare(
            &state,
            &AccountNoteScope::capture(&state, a).unwrap(),
            Some("ordinary private note"),
        )
        .unwrap();
        let approved = note.id();
        store.save_account_note(&mut state, note, approved).unwrap();
        let secret = "private short fact fixture 3cfe";
        let fact = add(&state, a, secret, 10);
        let fact_id = fact.fact().id();
        let account_before = state.account(a).unwrap().clone();
        apply(&store, &mut state, fact).unwrap();
        assert_eq!(state.account(a).unwrap(), &account_before);
        assert_eq!(
            state.account_note(a).unwrap(),
            Some("ordinary private note")
        );
        assert!(state.messages(a).is_empty());
        assert!(state.account_facts(b).unwrap().is_empty());
        let stale = forget(&state, a, fact_id);
        state
            .append(
                a,
                Message::new(
                    Role::User,
                    "user transcript".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        let target = TranscriptTarget::DirectAccount(a);
        let md = crate::export::markdown_current(
            &state,
            target,
            "Direct",
            state.messages(a),
            &Default::default(),
        )
        .unwrap();
        let html =
            HtmlExportReview::prepare(&state, target, &dir.path().join("direct.html")).unwrap();
        let json =
            JsonExportReview::prepare(&state, target, &dir.path().join("direct.json")).unwrap();
        assert!(
            !md.contains(secret) && !html.html().contains(secret) && !json.json().contains(secret)
        );
        let group = state
            .create_owned_room("Group", vec![a, b], RoomMode::Manual)
            .unwrap();
        assert!(state.account_facts(a).is_err());
        assert!(AccountFactScope::capture(&state, a).is_err());
        assert!(apply(&store, &mut state, stale).is_err());
        assert!(state.rooms[0].messages.is_empty());
        let target = TranscriptTarget::Group(group);
        let html =
            HtmlExportReview::prepare(&state, target, &dir.path().join("group.html")).unwrap();
        let json =
            JsonExportReview::prepare(&state, target, &dir.path().join("group.json")).unwrap();
        assert!(!html.html().contains(secret) && !json.json().contains(secret));
        let metadata = crate::workspace_metadata::MetadataReview::prepare_at(
            &state,
            &dir.path().join("metadata.json"),
            1,
        )
        .unwrap();
        assert!(!metadata.json().contains(secret) && !metadata.json().contains("account_facts"));
        state.remove_owned_member(group, a).unwrap();
        assert_eq!(state.account_facts(a).unwrap()[0].id(), fact_id);
        assert_eq!(state.account_facts(a).unwrap()[0].text(), secret);
        assert_eq!(
            state.account_note(a).unwrap(),
            Some("ordinary private note")
        );
    }

    #[test]
    fn legacy_defaults_and_explicit_empty_cleanup_before_account_removal() {
        let (mut state, a, b) = fixture();
        let legacy = serde_json::to_value(&state).unwrap();
        assert!(legacy.get("account_facts").is_none());
        let loaded: Snapshot = serde_json::from_value(legacy).unwrap();
        assert!(loaded.account_facts(a).unwrap().is_empty());
        let (_dir, store) = opened(&state);
        let review = add(&state, a, "private first", 1);
        let first = review.fact().id();
        apply(&store, &mut state, review).unwrap();
        let review = add(&state, b, "private other", 2);
        apply(&store, &mut state, review).unwrap();
        let mut keys = Credentials::default();
        let protected = BTreeSet::new();
        assert!(UnusedDotRemovalReview::prepare(&state, &keys, a, &protected).is_err());
        let review = forget(&state, a, first);
        apply(&store, &mut state, review).unwrap();
        let pending_removal =
            UnusedDotRemovalReview::prepare(&state, &keys, a, &protected).unwrap();
        let review = add(&state, a, "private new", 3);
        let replacement = review.fact().id();
        apply(&store, &mut state, review).unwrap();
        assert!(
            pending_removal
                .confirm(&store, &mut state, &mut keys, &protected, true)
                .is_err()
        );
        let review = forget(&state, a, replacement);
        apply(&store, &mut state, review).unwrap();
        UnusedDotRemovalReview::prepare(&state, &keys, a, &protected)
            .unwrap()
            .confirm(&store, &mut state, &mut keys, &protected, true)
            .unwrap();
        assert!(state.account(a).is_err());
        assert_eq!(state.account_facts.len(), 1);
        assert_eq!(state.account_facts(b).unwrap()[0].text(), "private other");
        assert!(state.validate().is_ok());
    }

    #[test]
    fn total_fact_and_tombstone_record_caps_are_checked() {
        let mut accounts = Vec::new();
        let mut records = Vec::new();
        for i in 0..=MAX_TOTAL_FACTS / MAX_ACCOUNT_FACTS {
            let a =
                Account::new("fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            let count = if i == MAX_TOTAL_FACTS / MAX_ACCOUNT_FACTS {
                1
            } else {
                MAX_ACCOUNT_FACTS
            };
            records.push(AccountFactRecord {
                account: a.id,
                revision: Id::new_v4(),
                facts: (0..count)
                    .map(|_| AccountFact {
                        id: Id::new_v4(),
                        text: "bounded".into(),
                        created_at_ms: 0,
                    })
                    .collect(),
            });
            accounts.push(a);
        }
        assert!(matches!(
            validate_records(&records, &accounts),
            Err(Error::Limit)
        ));
        records.pop();
        validate_records(&records, &accounts).unwrap();
        let mut tombstone = records[0].clone();
        tombstone.facts.clear();
        assert!(matches!(
            validate_records(&vec![tombstone; MAX_FACT_RECORDS + 1], &accounts),
            Err(Error::Limit)
        ));
    }

    #[test]
    fn bounded_and_structural_fact_records_no_debug_text() {
        let (mut state, a, _) = fixture();
        let scope = AccountFactScope::capture(&state, a).unwrap();
        for invalid in [" ", "bad\nline", "bad\0", "\ttrim"] {
            assert!(AccountFactReview::prepare_add(&state, &scope, invalid, 0).is_err());
        }
        assert!(AccountFactReview::prepare_add(&state, &scope, &"😀".repeat(257), 0).is_err());
        let secret = "private fact debug fixture";
        let record = AccountFactRecord {
            account: a,
            revision: Id::new_v4(),
            facts: (0..MAX_ACCOUNT_FACTS)
                .map(|i| AccountFact {
                    id: Id::new_v4(),
                    text: secret.into(),
                    created_at_ms: i as u64,
                })
                .collect(),
        };
        assert!(!format!("{record:?}").contains(secret));
        state.account_facts.push(record.clone());
        state.validate().unwrap();
        let scope = AccountFactScope::capture(&state, a).unwrap();
        assert!(AccountFactReview::prepare_add(&state, &scope, "too many", 0).is_err());
        state.account_facts[0].facts.push(record.facts[0].clone());
        assert!(state.validate().is_err());
        state.account_facts[0] = record.clone();
        state.account_facts[0].facts[1].id = record.facts[0].id;
        assert!(state.validate().is_err());
        state.account_facts[0] = record.clone();
        state.account_facts[0].account = Id::new_v4();
        assert!(state.validate().is_err());
        state.account_facts[0] = record.clone();
        state.account_facts[0].facts[0].text = "bad\nline".into();
        assert!(state.validate().is_err());
        state.account_facts[0] = record.clone();
        state.account_facts.push(record);
        assert!(state.validate().is_err());
    }
}
