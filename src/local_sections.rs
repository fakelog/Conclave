//! Optional local sidebar organization, separate from conversation ownership.
//! Adapted from BotArk's local BotGroup/ConfigureSectionsDialog semantics.
//! These display preferences never change Account, provider routing, room
//! membership, credentials, schedule pins, history or transport.
use crate::{Account, Error, Id, Result, Snapshot, Store};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const MAX_LOCAL_SECTIONS: usize = 32;
pub const MAX_SECTION_NAME_CHARS: usize = 40;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalSection {
    id: Id,
    name: String,
    #[serde(default, skip_serializing_if = "is_false")]
    collapsed: bool,
}
fn is_false(value: &bool) -> bool {
    !*value
}
impl LocalSection {
    pub fn id(&self) -> Id {
        self.id
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn collapsed(&self) -> bool {
        self.collapsed
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Assignment {
    account: Id,
    section: Id,
}

/// Omitted from untouched legacy/default snapshots. A nonempty revision
/// survives deleting the last named section so an old empty-state review
/// cannot be resurrected by create/remove roundtrips. The actual UI still
/// has its unchanged flat default whenever sections() is empty.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LocalSections {
    #[serde(skip_serializing_if = "Option::is_none")]
    revision: Option<Id>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    sections: Vec<LocalSection>,
    /// Vec intentionally rejects duplicate account assignments instead of
    /// accepting a serde map whose repeated key silently overwrites a row.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    assignments: Vec<Assignment>,
}
impl LocalSections {
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }
    pub fn revision(&self) -> Option<Id> {
        self.revision
    }
    pub fn sections(&self) -> &[LocalSection] {
        &self.sections
    }
    pub fn section(&self, id: Id) -> Option<&LocalSection> {
        self.sections.iter().find(|s| s.id == id)
    }
    pub fn assigned_section(&self, account: Id) -> Option<Id> {
        self.assignments
            .iter()
            .find(|a| a.account == account)
            .map(|a| a.section)
    }
    /// Includes pinned/group-owned accounts: their display assignment is
    /// retained but must not expose a parallel direct route.
    pub fn members(&self, section: Id) -> impl Iterator<Item = Id> + '_ {
        self.assignments
            .iter()
            .filter(move |a| a.section == section)
            .map(|a| a.account)
    }

    pub(crate) fn validate(&self, known: &BTreeSet<Id>) -> Result<()> {
        if self.sections.len() > MAX_LOCAL_SECTIONS || self.assignments.len() > 512 {
            return Err(Error::Limit);
        }
        if self.revision.is_some_and(|id| id.is_nil())
            || (self.revision.is_none()
                && (!self.sections.is_empty() || !self.assignments.is_empty()))
        {
            return Err(Error::Conflict);
        }
        let mut section_ids = BTreeSet::new();
        let mut names = BTreeSet::new();
        for section in &self.sections {
            if section.id.is_nil()
                || !section_ids.insert(section.id)
                || normalized_name(&section.name)? != section.name
                || !names.insert(section.name.to_lowercase())
            {
                return Err(Error::Conflict);
            }
        }
        let mut assigned = BTreeSet::new();
        for assignment in &self.assignments {
            if assignment.account.is_nil()
                || !known.contains(&assignment.account)
                || !section_ids.contains(&assignment.section)
                || !assigned.insert(assignment.account)
            {
                return Err(Error::Conflict);
            }
        }
        Ok(())
    }
    fn changed(&mut self) {
        self.revision = Some(Id::new_v4());
    }
    fn forget_account(&mut self, id: Id) {
        let before = self.assignments.len();
        self.assignments.retain(|a| a.account != id);
        if self.assignments.len() != before {
            self.changed();
        }
    }
}

fn normalized_name(raw: &str) -> Result<String> {
    // Trim ordinary outer whitespace but never silently erase controls or
    // directional spoofing characters. Fixed sidebar headings are reserved.
    let name = raw.trim();
    if name.is_empty()
        || name.chars().count() > MAX_SECTION_NAME_CHARS
        || raw.chars().any(|c| c.is_control() || matches!(c,
            '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        || matches!(name.to_lowercase().as_str(), "bots" | "pinned" | "group chats")
    {
        return Err(Error::Invalid("local section name"));
    }
    Ok(name.to_owned())
}

impl Snapshot {
    pub fn local_sections(&self) -> &LocalSections {
        &self.local_sections
    }

    /// Used only within the same reviewed local account removal transaction.
    /// No other assignments or empty sections are pruned.
    pub(crate) fn forget_account_section(&mut self, id: Id) {
        self.local_sections.forget_account(id);
    }
}

/// Exact nonsecret consequence for review. Missing source/destination in an
/// assignment denotes the unchanged default Bots section, not a room.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SectionChangeSummary {
    Create {
        section: LocalSection,
    },
    Rename {
        before: LocalSection,
        after: LocalSection,
        assigned: usize,
    },
    Remove {
        section: LocalSection,
        moved_to_default: Vec<Id>,
    },
    Assign {
        account: Id,
        name: String,
        from: Option<LocalSection>,
        to: Option<LocalSection>,
    },
    Reorder {
        section: LocalSection,
        before: Option<LocalSection>,
        original_order: Vec<LocalSection>,
        successor_order: Vec<LocalSection>,
    },
}

/// Session-only immutable review of one local display preference change.
/// Private successor and exact original preference/revision prohibit a
/// stale selection from silently reassigning accounts or removing a section.
pub struct SectionChangeReview {
    id: Id,
    original: LocalSections,
    successor: LocalSections,
    assigned_account: Option<Account>,
    summary: SectionChangeSummary,
}
impl SectionChangeReview {
    pub fn id(&self) -> Id {
        self.id
    }
    pub fn summary(&self) -> &SectionChangeSummary {
        &self.summary
    }
    fn prepare(
        state: &Snapshot,
        mut successor: LocalSections,
        assigned_account: Option<Account>,
        summary: SectionChangeSummary,
    ) -> Result<Self> {
        let known: BTreeSet<_> = state.accounts.iter().map(|a| a.id).collect();
        if known.len() != state.accounts.len() {
            return Err(Error::Conflict);
        }
        state.local_sections.validate(&known)?;
        successor.changed();
        successor.validate(&known)?;
        Ok(Self {
            id: Id::new_v4(),
            original: state.local_sections.clone(),
            successor,
            assigned_account,
            summary,
        })
    }
    pub fn create(state: &Snapshot, raw_name: &str) -> Result<Self> {
        let mut next = state.local_sections.clone();
        let section = LocalSection {
            id: Id::new_v4(),
            name: normalized_name(raw_name)?,
            collapsed: false,
        };
        next.sections.push(section.clone());
        Self::prepare(state, next, None, SectionChangeSummary::Create { section })
    }
    pub fn rename(state: &Snapshot, section_id: Id, raw_name: &str) -> Result<Self> {
        let mut next = state.local_sections.clone();
        let section = next
            .sections
            .iter_mut()
            .find(|s| s.id == section_id)
            .ok_or(Error::NotFound)?;
        let before = section.clone();
        section.name = normalized_name(raw_name)?;
        if *section == before {
            return Err(Error::Invalid("unchanged local section name"));
        }
        let after = section.clone();
        let assigned = next.members(section_id).count();
        Self::prepare(
            state,
            next,
            None,
            SectionChangeSummary::Rename {
                before,
                after,
                assigned,
            },
        )
    }
    pub fn remove(state: &Snapshot, section_id: Id) -> Result<Self> {
        let mut next = state.local_sections.clone();
        let section = next.section(section_id).cloned().ok_or(Error::NotFound)?;
        let moved_to_default = next.members(section_id).collect();
        next.sections.retain(|s| s.id != section_id);
        next.assignments.retain(|a| a.section != section_id);
        Self::prepare(
            state,
            next,
            None,
            SectionChangeSummary::Remove {
                section,
                moved_to_default,
            },
        )
    }
    /// Move a named local section before another exact section, or to the
    /// end. The fixed Bots default, pin grid and collaboration rooms are not
    /// section records and cannot be moved by this operation.
    pub fn reorder(state: &Snapshot, section_id: Id, before: Option<Id>) -> Result<Self> {
        if before == Some(section_id) {
            return Err(Error::Invalid("same local section reorder target"));
        }
        let mut next = state.local_sections.clone();
        let original_order = next.sections.clone();
        let from = next
            .sections
            .iter()
            .position(|s| s.id == section_id)
            .ok_or(Error::NotFound)?;
        let section = next.sections.remove(from);
        let target = before
            .map(|id| next.section(id).cloned().ok_or(Error::NotFound))
            .transpose()?;
        let at = match before {
            Some(id) => next
                .sections
                .iter()
                .position(|s| s.id == id)
                .ok_or(Error::NotFound)?,
            None => next.sections.len(),
        };
        next.sections.insert(at, section.clone());
        if next.sections == original_order {
            return Err(Error::Invalid("unchanged local section order"));
        }
        let successor_order = next.sections.clone();
        Self::prepare(
            state,
            next,
            None,
            SectionChangeSummary::Reorder {
                section,
                before: target,
                original_order,
                successor_order,
            },
        )
    }
    pub fn assign(state: &Snapshot, account: Id, to: Option<Id>) -> Result<Self> {
        let current = state.account(account)?.clone();
        current.validate()?;
        let mut next = state.local_sections.clone();
        let from = next.assigned_section(account);
        if from == to {
            return Err(Error::Invalid("unchanged local section assignment"));
        }
        let source = from
            .map(|id| next.section(id).cloned().ok_or(Error::Conflict))
            .transpose()?;
        let destination = to
            .map(|id| next.section(id).cloned().ok_or(Error::NotFound))
            .transpose()?;
        next.assignments.retain(|a| a.account != account);
        if let Some(section) = to {
            next.assignments.push(Assignment { account, section });
        }
        let summary = SectionChangeSummary::Assign {
            account,
            name: current.name.clone(),
            from: source,
            to: destination,
        };
        Self::prepare(state, next, Some(current), summary)
    }
    pub fn current(&self, state: &Snapshot) -> bool {
        state.local_sections == self.original
            && self
                .assigned_account
                .as_ref()
                .is_none_or(|a| state.account(a.id).ok() == Some(a))
    }
}
impl Store {
    /// A reversible local header action, not an account/ownership operation.
    /// Apply only to the exact displayed section revision and prior state.
    pub fn toggle_local_section(
        &self,
        state: &mut Snapshot,
        section_id: Id,
        displayed_revision: Option<Id>,
        displayed_collapsed: bool,
    ) -> Result<()> {
        if state.local_sections.revision() != displayed_revision {
            return Err(Error::Conflict);
        }
        let mut next = state.clone();
        let section = next
            .local_sections
            .sections
            .iter_mut()
            .find(|s| s.id == section_id)
            .ok_or(Error::NotFound)?;
        if section.collapsed != displayed_collapsed {
            return Err(Error::Conflict);
        }
        section.collapsed = !displayed_collapsed;
        next.local_sections.changed();
        self.save(&next)?;
        *state = next;
        Ok(())
    }

    /// Store the exact reviewed local preference transaction. Nothing is
    /// written on cancellation, stale review, missing account or failed save.
    /// Never normalize/modify existing Account or group/schedule identity.
    pub fn confirm_section_change(
        &self,
        state: &mut Snapshot,
        review: SectionChangeReview,
        approved: bool,
    ) -> Result<()> {
        if !approved || !review.current(state) {
            return Err(Error::Conflict);
        }
        let mut next = state.clone();
        next.local_sections = review.successor;
        self.save(&next)?;
        *state = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Credentials, Delivery, Message, Provider, Role, RoomMode,
        account_remove_unused::UnusedDotRemovalReview, schedule::Schedule,
    };
    use serde_json::{Value, json};

    fn account(name: &str) -> Account {
        Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap()
    }
    fn fixture() -> (Snapshot, Account, Account, Account) {
        let mut state = Snapshot::default();
        let a = account("Unused A");
        let b = account("Group member B");
        let mut c = account("Direct C");
        c.remote_profile = Some("fixture-profile".into());
        c.remote_room = Some("fixture-room".into());
        for a in [&a, &b, &c] {
            state.add_account(a.clone()).unwrap();
        }
        (state, a, b, c)
    }
    fn created_id(review: &SectionChangeReview) -> Id {
        match review.summary() {
            SectionChangeSummary::Create { section } => section.id(),
            _ => panic!("expected create review"),
        }
    }
    fn other_state(state: &Snapshot) -> Value {
        let mut value = serde_json::to_value(state).unwrap();
        value.as_object_mut().unwrap().remove("local_sections");
        value
    }
    #[test]
    fn backward_default_omitted_and_invalid_preferences_rejected() {
        let (state, a, _, _) = fixture();
        let original = serde_json::to_value(&state).unwrap();
        assert!(original.get("local_sections").is_none());
        let decoded: Snapshot = serde_json::from_value(original.clone()).unwrap();
        decoded.validate().unwrap();
        assert!(decoded.local_sections().is_default());
        assert_eq!(serde_json::to_value(decoded).unwrap(), original);
        let section = Id::new_v4();
        let other = Id::new_v4();
        let revision = Id::new_v4();
        let valid = json!({"revision":revision,"sections":[{"id":section,"name":"Work"}],
            "assignments":[{"account":a.id,"section":section}]});
        let mut value = original.clone();
        value["local_sections"] = valid.clone();
        let valid_snapshot: Snapshot = serde_json::from_value(value).unwrap();
        valid_snapshot.validate().unwrap();
        assert_eq!(
            valid_snapshot.local_sections().assigned_section(a.id),
            Some(section)
        );
        assert_eq!(
            valid_snapshot
                .local_sections()
                .members(section)
                .collect::<Vec<_>>(),
            vec![a.id]
        );

        for invalid in [
            json!({"sections":[{"id":section,"name":"Work"}]}),
            json!({"revision":Id::nil()}),
            json!({"revision":revision,"sections":[{"id":Id::nil(),"name":"Work"}]}),
            json!({"revision":revision,"sections":[{"id":section,"name":" Work"}]}),
            json!({"revision":revision,"sections":[{"id":section,"name":"Bots"}]}),
            json!({"revision":revision,"sections":[{"id":section,"name":"Work"},{"id":other,"name":"work"}]}),
            json!({"revision":revision,"sections":[{"id":section,"name":"Work"},{"id":section,"name":"Other"}]}),
            json!({"revision":revision,"sections":[{"id":section,"name":"Work"}],"assignments":[{"account":a.id,"section":other}]}),
            json!({"revision":revision,"sections":[{"id":section,"name":"Work"}],"assignments":[{"account":Id::new_v4(),"section":section}]}),
            json!({"revision":revision,"sections":[{"id":section,"name":"Work"},{"id":other,"name":"Other"}],"assignments":[{"account":a.id,"section":section},{"account":a.id,"section":other}]}),
        ] {
            let mut value = original.clone();
            value["local_sections"] = invalid;
            assert!(
                serde_json::from_value::<Snapshot>(value)
                    .unwrap()
                    .validate()
                    .is_err()
            );
        }
        let mut value = original;
        value["local_sections"] = json!({"revision":revision,"unknown":true});
        assert!(serde_json::from_value::<Snapshot>(value).is_err());
        for invalid in [
            "",
            "  ",
            "Group chats",
            "Pinned",
            "hello\nworld",
            "\u{202e}spoof",
        ] {
            assert!(SectionChangeReview::create(&state, invalid).is_err());
        }
        assert!(SectionChangeReview::create(&state, &"a".repeat(41)).is_err());
    }

    #[test]
    fn exact_reviewed_preferences_preserve_routes_groups_pins_credentials_and_history() {
        let (mut state, a, b, c) = fixture();
        state.set_account_pinned(c.id, true).unwrap();
        let room = state
            .create_owned_room("Collaboration", vec![b.id], RoomMode::Manual)
            .unwrap();
        state
            .append(
                c.id,
                Message::new(
                    Role::Assistant,
                    "Retained direct fixture".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        state
            .schedules
            .push(Schedule::new(c.clone(), "Schedule", "fixture prompt", 1, 10, None).unwrap());
        let mut keys = Credentials::default();
        keys.set(c.id, "synthetic-private-key".into()).unwrap();
        let generation = keys.generation(c.id);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        store.save(&state).unwrap();
        let baseline = other_state(&state);
        let before = std::fs::read(&path).unwrap();

        let create = SectionChangeReview::create(&state, "  Work  ").unwrap();
        let work = created_id(&create);
        assert!(
            store
                .confirm_section_change(&mut state, create, false)
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);
        let create = SectionChangeReview::create(&state, "Work").unwrap();
        assert_ne!(work, created_id(&create));
        let work = created_id(&create);
        store
            .confirm_section_change(&mut state, create, true)
            .unwrap();
        assert_eq!(state.local_sections().section(work).unwrap().name(), "Work");
        assert!(SectionChangeReview::create(&state, "work").is_err());
        let create = SectionChangeReview::create(&state, "Personal").unwrap();
        let personal = created_id(&create);
        store
            .confirm_section_change(&mut state, create, true)
            .unwrap();

        // Exact grouped and pinned identities retain the display preference,
        // but it never changes their active owner or pin selection.
        for id in [a.id, b.id, c.id] {
            let assign = SectionChangeReview::assign(&state, id, Some(work)).unwrap();
            store
                .confirm_section_change(&mut state, assign, true)
                .unwrap();
        }
        assert_eq!(other_state(&state), baseline);
        assert_eq!(state.local_sections().members(work).count(), 3);
        assert!(state.require_direct_owner(b.id).is_err());
        assert!(state.is_account_pinned(c.id));
        assert_eq!(keys.generation(c.id), generation);
        let rename = SectionChangeReview::rename(&state, work, "Research").unwrap();
        assert!(matches!(
            rename.summary(),
            SectionChangeSummary::Rename { assigned: 3, .. }
        ));
        store
            .confirm_section_change(&mut state, rename, true)
            .unwrap();
        assert_eq!(state.local_sections().assigned_section(b.id), Some(work));
        assert_eq!(
            state.local_sections().section(work).unwrap().name(),
            "Research"
        );

        let stale_remove = SectionChangeReview::remove(&state, work).unwrap();
        let moved = SectionChangeReview::assign(&state, a.id, Some(personal)).unwrap();
        store
            .confirm_section_change(&mut state, moved, true)
            .unwrap();
        let before = std::fs::read(&path).unwrap();
        assert!(
            store
                .confirm_section_change(&mut state, stale_remove, true)
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);
        let remove = SectionChangeReview::remove(&state, work).unwrap();
        match remove.summary() {
            SectionChangeSummary::Remove {
                moved_to_default, ..
            } => assert_eq!(
                moved_to_default.iter().copied().collect::<BTreeSet<_>>(),
                BTreeSet::from([b.id, c.id])
            ),
            _ => panic!("expected remove"),
        }
        store
            .confirm_section_change(&mut state, remove, true)
            .unwrap();
        assert_eq!(state.local_sections().assigned_section(b.id), None);
        assert_eq!(state.local_sections().assigned_section(c.id), None);
        assert_eq!(
            state.local_sections().assigned_section(a.id),
            Some(personal)
        );
        assert_eq!(other_state(&state), baseline);
        assert_eq!(
            store.load().unwrap().local_sections(),
            state.local_sections()
        );
        assert_eq!(keys.generation(c.id), generation);
        assert!(
            !std::fs::read_to_string(&path)
                .unwrap()
                .contains("synthetic-private-key")
        );

        let assign = SectionChangeReview::assign(&state, b.id, Some(personal)).unwrap();
        store
            .confirm_section_change(&mut state, assign, true)
            .unwrap();
        state.remove_owned_member(room, b.id).unwrap();
        assert!(state.require_direct_owner(b.id).is_ok());
        assert_eq!(
            state.local_sections().assigned_section(b.id),
            Some(personal)
        );
        store.save(&state).unwrap();
        let review =
            UnusedDotRemovalReview::prepare(&state, &keys, a.id, &BTreeSet::new()).unwrap();
        let before_section = state.local_sections().revision();
        review
            .confirm(&store, &mut state, &mut keys, &BTreeSet::new(), true)
            .unwrap();
        assert!(state.account(a.id).is_err());
        assert_eq!(state.local_sections().assigned_section(a.id), None);
        assert_eq!(
            state.local_sections().assigned_section(b.id),
            Some(personal)
        );
        assert_ne!(state.local_sections().revision(), before_section);
        state.validate().unwrap();
    }

    #[test]
    fn named_section_reorder_exact_review_persists_and_preserves_every_other_record() {
        let (mut state, a, b, c) = fixture();
        state.set_account_pinned(c.id, true).unwrap();
        let room = state
            .create_owned_room("Group", vec![b.id], RoomMode::Manual)
            .unwrap();
        state
            .append(
                c.id,
                Message::new(
                    Role::Assistant,
                    "Local retained fixture".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        state
            .schedules
            .push(Schedule::new(c.clone(), "Schedule", "fixture prompt", 1, 10, None).unwrap());
        let mut credentials = Credentials::default();
        credentials
            .set(c.id, "synthetic-section-order-only".into())
            .unwrap();
        let generation = credentials.generation(c.id);
        let baseline = other_state(&state);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut sections = Vec::new();
        for name in ["Work", "Research", "Personal"] {
            let review = SectionChangeReview::create(&state, name).unwrap();
            sections.push(created_id(&review));
            store
                .confirm_section_change(&mut state, review, true)
                .unwrap();
        }
        for (account, section) in [
            (a.id, sections[0]),
            (b.id, sections[1]),
            (c.id, sections[2]),
        ] {
            let review = SectionChangeReview::assign(&state, account, Some(section)).unwrap();
            store
                .confirm_section_change(&mut state, review, true)
                .unwrap();
        }
        let revision = state.local_sections().revision();
        store
            .toggle_local_section(&mut state, sections[1], revision, false)
            .unwrap();
        let original = state.local_sections().clone();
        let bytes = std::fs::read(&path).unwrap();
        for (source, target) in [
            (sections[0], Some(sections[0])),
            (sections[0], Some(sections[1])),
            (sections[2], None),
            (Id::new_v4(), None),
            (sections[0], Some(Id::new_v4())),
        ] {
            assert!(SectionChangeReview::reorder(&state, source, target).is_err());
        }
        let review = SectionChangeReview::reorder(&state, sections[2], Some(sections[0])).unwrap();
        let ids = |order: &[LocalSection]| order.iter().map(LocalSection::id).collect::<Vec<_>>();
        match review.summary() {
            SectionChangeSummary::Reorder {
                section,
                before,
                original_order,
                successor_order,
            } => {
                assert_eq!(section.id(), sections[2]);
                assert_eq!(before.as_ref().map(LocalSection::id), Some(sections[0]));
                assert_eq!(ids(original_order), sections);
                assert_eq!(
                    ids(successor_order),
                    vec![sections[2], sections[0], sections[1]]
                );
            }
            _ => panic!("expected reorder review"),
        }
        assert_eq!(state.local_sections(), &original);
        assert!(
            store
                .confirm_section_change(&mut state, review, false)
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        let stale = SectionChangeReview::reorder(&state, sections[0], None).unwrap();
        let fresh = SectionChangeReview::reorder(&state, sections[2], Some(sections[0])).unwrap();
        store
            .confirm_section_change(&mut state, fresh, true)
            .unwrap();
        assert_eq!(
            ids(state.local_sections().sections()),
            vec![sections[2], sections[0], sections[1]]
        );
        let changed = std::fs::read(&path).unwrap();
        assert!(
            store
                .confirm_section_change(&mut state, stale, true)
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), changed);
        let stale_roundtrip = SectionChangeReview::reorder(&state, sections[0], None).unwrap();
        let restore = SectionChangeReview::reorder(&state, sections[2], None).unwrap();
        store
            .confirm_section_change(&mut state, restore, true)
            .unwrap();
        let restore_move =
            SectionChangeReview::reorder(&state, sections[2], Some(sections[0])).unwrap();
        store
            .confirm_section_change(&mut state, restore_move, true)
            .unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert!(
            store
                .confirm_section_change(&mut state, stale_roundtrip, true)
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert_ne!(state.local_sections().revision(), original.revision());
        assert_eq!(other_state(&state), baseline);
        assert_eq!(state.local_sections().assignments, original.assignments);
        assert!(
            state
                .local_sections()
                .section(sections[1])
                .unwrap()
                .collapsed()
        );
        assert!(state.require_group_owner(room, b.id).is_ok());
        assert!(state.require_direct_owner(b.id).is_err());
        assert!(state.is_account_pinned(c.id));
        assert_eq!(credentials.generation(c.id), generation);

        drop(store);
        let reopened = Store::new(path).lock().unwrap().load().unwrap();
        assert_eq!(reopened.local_sections(), state.local_sections());
        assert_eq!(other_state(&reopened), baseline);
    }

    #[test]
    fn named_section_collapse_persists_and_fences_stale_headers() {
        let (mut state, a, b, c) = fixture();
        state.set_account_pinned(c.id, true).unwrap();
        state
            .create_owned_room("Group", vec![b.id], RoomMode::Manual)
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let create = SectionChangeReview::create(&state, "Work").unwrap();
        let work = created_id(&create);
        store
            .confirm_section_change(&mut state, create, true)
            .unwrap();
        for id in [a.id, b.id, c.id] {
            let assign = SectionChangeReview::assign(&state, id, Some(work)).unwrap();
            store
                .confirm_section_change(&mut state, assign, true)
                .unwrap();
        }
        let original = other_state(&state);
        let baseline = serde_json::to_value(&state).unwrap();
        assert!(
            baseline["local_sections"]["sections"][0]
                .get("collapsed")
                .is_none()
        );
        let legacy: Snapshot = serde_json::from_value(baseline).unwrap();
        assert!(!legacy.local_sections().section(work).unwrap().collapsed());
        let revision = state.local_sections().revision();
        let stale_remove = SectionChangeReview::remove(&state, work).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert!(
            store
                .toggle_local_section(&mut state, work, revision, true)
                .is_err()
        );
        assert!(
            store
                .toggle_local_section(&mut state, Id::new_v4(), revision, false)
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        store
            .toggle_local_section(&mut state, work, revision, false)
            .unwrap();
        assert!(state.local_sections().section(work).unwrap().collapsed());
        assert_eq!(other_state(&state), original);
        assert_eq!(
            store.load().unwrap().local_sections(),
            state.local_sections()
        );
        assert_eq!(
            serde_json::to_value(&state).unwrap()["local_sections"]["sections"][0]["collapsed"],
            true
        );
        let bytes = std::fs::read(&path).unwrap();
        assert!(
            store
                .toggle_local_section(&mut state, work, revision, false)
                .is_err()
        );
        assert!(
            store
                .confirm_section_change(&mut state, stale_remove, true)
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        let current = state.local_sections().revision();
        store
            .toggle_local_section(&mut state, work, current, true)
            .unwrap();
        assert!(!state.local_sections().section(work).unwrap().collapsed());
        assert_eq!(other_state(&state), original);
        assert!(
            serde_json::to_value(&state).unwrap()["local_sections"]["sections"][0]
                .get("collapsed")
                .is_none()
        );
        // Back to same bool is not back to the same revision.
        assert!(
            store
                .toggle_local_section(&mut state, work, revision, false)
                .is_err()
        );
        let rename = SectionChangeReview::rename(&state, work, "Renamed").unwrap();
        store
            .confirm_section_change(&mut state, rename, true)
            .unwrap();
        let current = state.local_sections().revision();
        store
            .toggle_local_section(&mut state, work, current, false)
            .unwrap();
        let remove = SectionChangeReview::remove(&state, work).unwrap();
        store
            .confirm_section_change(&mut state, remove, true)
            .unwrap();
        assert!(state.local_sections().sections().is_empty());
        assert_eq!(other_state(&state), original);
    }

    #[test]
    fn stale_empty_roundtrip_and_exact_account_pin_rejected() {
        let (mut state, a, _, _) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        store.save(&state).unwrap();
        let old = SectionChangeReview::create(&state, "Old review").unwrap();
        let first = SectionChangeReview::create(&state, "First").unwrap();
        let id = created_id(&first);
        store
            .confirm_section_change(&mut state, first, true)
            .unwrap();
        let stale_assign = SectionChangeReview::assign(&state, a.id, Some(id)).unwrap();
        state.account_mut(a.id).unwrap().name = "Renamed account".into();
        assert!(
            store
                .confirm_section_change(&mut state, stale_assign, true)
                .is_err()
        );
        let remove = SectionChangeReview::remove(&state, id).unwrap();
        store
            .confirm_section_change(&mut state, remove, true)
            .unwrap();
        assert!(state.local_sections().sections().is_empty());
        assert!(state.local_sections().revision().is_some());
        let before = std::fs::read(&path).unwrap();
        assert!(store.confirm_section_change(&mut state, old, true).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), before);
        let fresh = SectionChangeReview::create(&state, "Fresh").unwrap();
        assert!(
            Store::new(path.clone())
                .confirm_section_change(&mut state, fresh, true)
                .is_err()
        );
        assert_eq!(std::fs::read(path).unwrap(), before);
        for n in 0..MAX_LOCAL_SECTIONS {
            let next = SectionChangeReview::create(&state, &format!("Section {n}")).unwrap();
            store
                .confirm_section_change(&mut state, next, true)
                .unwrap();
        }
        assert!(SectionChangeReview::create(&state, "Overflow").is_err());
    }
}
