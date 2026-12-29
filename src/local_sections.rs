//! Optional local sidebar organization, separate from conversation ownership.
//! Adapted from BotArk's local BotGroup/ConfigureSectionsDialog semantics.
//! These display preferences never change Account, provider routing, room
//! membership, credentials, schedule pins, history or transport.
use crate::{Account, Error, Id, MemberEpoch, Result, Snapshot, Store, room_ownership::RoomOwner};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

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

/// Only an explicitly reordered named section gets a persisted complete
/// order. Legacy/default sections continue to follow Snapshot.accounts
/// order, which this preference never changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SectionAccountOrder {
    section: Id,
    accounts: Vec<Id>,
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
    #[serde(skip_serializing_if = "Vec::is_empty")]
    account_orders: Vec<SectionAccountOrder>,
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
        if self.sections.len() > MAX_LOCAL_SECTIONS
            || self.assignments.len() > 512
            || self.account_orders.len() > MAX_LOCAL_SECTIONS
        {
            return Err(Error::Limit);
        }
        if self.revision.is_some_and(|id| id.is_nil())
            || (self.revision.is_none()
                && (!self.sections.is_empty()
                    || !self.assignments.is_empty()
                    || !self.account_orders.is_empty()))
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
        let mut ordered_sections = BTreeSet::new();
        for order in &self.account_orders {
            let members: BTreeSet<_> = self.members(order.section).collect();
            let exact: BTreeSet<_> = order.accounts.iter().copied().collect();
            if !section_ids.contains(&order.section)
                || !ordered_sections.insert(order.section)
                || order.accounts.is_empty()
                || order.accounts.len() > 512
                || exact.len() != order.accounts.len()
                || exact != members
            {
                return Err(Error::Conflict);
            }
        }
        Ok(())
    }
    fn detach_ordered_account(&mut self, id: Id) {
        for order in &mut self.account_orders {
            order.accounts.retain(|account| *account != id);
        }
        self.account_orders
            .retain(|order| !order.accounts.is_empty());
    }
    fn append_ordered_account(&mut self, section: Id, account: Id) {
        if let Some(order) = self
            .account_orders
            .iter_mut()
            .find(|order| order.section == section)
        {
            order.accounts.push(account);
        }
    }
    fn set_account_order(&mut self, section: Id, accounts: Vec<Id>) {
        if let Some(order) = self
            .account_orders
            .iter_mut()
            .find(|order| order.section == section)
        {
            order.accounts = accounts;
        } else {
            self.account_orders
                .push(SectionAccountOrder { section, accounts });
        }
    }
    fn changed(&mut self) {
        self.revision = Some(Id::new_v4());
    }
    fn forget_account(&mut self, id: Id) {
        let before = self.assignments.len();
        self.assignments.retain(|a| a.account != id);
        if self.assignments.len() != before {
            self.detach_ordered_account(id);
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

    /// Exact display order of all assigned accounts, including archived,
    /// grouped, pinned and ownership-conflicted rows that must remain hidden
    /// from the regular direct sidebar. Untouched sections follow the existing global
    /// account order without writing a preference or changing that array.
    pub fn local_section_account_order(&self, section: Id) -> Result<Vec<Id>> {
        let known: BTreeSet<_> = self.accounts.iter().map(|a| a.id).collect();
        if known.len() != self.accounts.len() {
            return Err(Error::Conflict);
        }
        self.local_sections.validate(&known)?;
        self.local_sections
            .section(section)
            .ok_or(Error::NotFound)?;
        if let Some(order) = self
            .local_sections
            .account_orders
            .iter()
            .find(|order| order.section == section)
        {
            return Ok(order.accounts.clone());
        }
        let members: BTreeSet<_> = self.local_sections.members(section).collect();
        Ok(self
            .accounts
            .iter()
            .filter_map(|account| members.contains(&account.id).then_some(account.id))
            .collect())
    }

    /// Ephemeral exact order for every named section from one validation.
    /// Includes all assigned identities (including hidden, grouped, pinned
    /// or archived); callers still filter their visible presentation rows.
    /// Untouched and empty sections keep their original global order.
    pub fn local_section_account_orders(&self) -> Result<BTreeMap<Id, Vec<Id>>> {
        let known: BTreeSet<_> = self.accounts.iter().map(|a| a.id).collect();
        if known.len() != self.accounts.len() {
            return Err(Error::Conflict);
        }
        self.local_sections.validate(&known)?;
        let sections = &self.local_sections;
        let mut orders: BTreeMap<_, Vec<_>> = sections
            .sections
            .iter()
            .map(|s| (s.id, Vec::new()))
            .collect();
        let assignments: BTreeMap<_, _> = sections
            .assignments
            .iter()
            .map(|a| (a.account, a.section))
            .collect();
        for account in &self.accounts {
            if let Some(section) = assignments.get(&account.id) {
                orders
                    .get_mut(section)
                    .ok_or(Error::Conflict)?
                    .push(account.id);
            }
        }
        for order in &sections.account_orders {
            *orders.get_mut(&order.section).ok_or(Error::Conflict)? = order.accounts.clone();
        }
        Ok(orders)
    }

    pub fn local_section_account_rows(&self, section: Id) -> Result<Vec<SectionAccountRow>> {
        self.local_section_account_order(section)?
            .into_iter()
            .map(|id| section_account_row(self, id).map(|(row, _)| row))
            .collect()
    }

    /// Used only within the same reviewed local account removal transaction.
    /// No other assignments or empty sections are pruned.
    pub(crate) fn forget_account_section(&mut self, id: Id) {
        self.local_sections.forget_account(id);
    }
}

/// Visible local organizer row; never a provider route or credential.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionAccountRow {
    pub account: Id,
    pub name: String,
    pub owner: Option<RoomOwner>,
    pub pinned: bool,
    /// Archived rows retain their stored section slot and pin, but cannot
    /// be moved through the active account ordering controls.
    pub archived: bool,
    lifecycle_revision: Option<Id>,
}

fn section_account_row(
    state: &Snapshot,
    id: Id,
) -> Result<(SectionAccountRow, Option<MemberEpoch>)> {
    let account = state.account(id)?;
    account.validate()?;
    let owner = state.room_owner(id).ok();
    let epoch = match owner {
        Some(RoomOwner::Group(group)) => Some(
            state
                .rooms
                .iter()
                .find(|r| r.id == group)
                .ok_or(Error::Conflict)?
                .member_epoch(id)?,
        ),
        _ => None,
    };
    Ok((
        SectionAccountRow {
            account: id,
            name: account.name.clone(),
            owner,
            pinned: state.is_account_pinned(id),
            archived: state.is_account_archived(id),
            lifecycle_revision: state.account_lifecycle_revision(id)?,
        },
        epoch,
    ))
}

/// Exact account revision without storing a second copy of route fields or
/// potentially large user-supplied system instructions in a display review.
fn account_revision(account: &Account) -> Result<[u8; 32]> {
    struct DigestWriter(ring::digest::Context);
    impl std::io::Write for DigestWriter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.update(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut writer = DigestWriter(ring::digest::Context::new(&ring::digest::SHA256));
    serde_json::to_writer(&mut writer, account).map_err(|_| Error::Local)?;
    writer
        .0
        .finish()
        .as_ref()
        .try_into()
        .map_err(|_| Error::Local)
}
#[derive(PartialEq, Eq)]
struct SectionAccountOrderWitness {
    row: SectionAccountRow,
    revision: [u8; 32],
    epoch: Option<MemberEpoch>,
}
#[derive(PartialEq, Eq)]
struct SectionAccountOrderPin {
    section: Id,
    accounts: Vec<SectionAccountOrderWitness>,
}
impl SectionAccountOrderPin {
    fn capture(state: &Snapshot, section: Id) -> Result<Self> {
        let accounts = state
            .local_section_account_order(section)?
            .into_iter()
            .map(|id| {
                let (row, epoch) = section_account_row(state, id)?;
                Ok(SectionAccountOrderWitness {
                    row,
                    epoch,
                    revision: account_revision(state.account(id)?)?,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Self { section, accounts })
    }
    fn rows(&self) -> Vec<SectionAccountRow> {
        self.accounts
            .iter()
            .map(|witness| witness.row.clone())
            .collect()
    }
    fn current(&self, state: &Snapshot) -> bool {
        Self::capture(state, self.section).is_ok_and(|fresh| fresh == *self)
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
    ReorderAccount {
        section: LocalSection,
        moved: SectionAccountRow,
        before: Option<SectionAccountRow>,
        original_order: Vec<SectionAccountRow>,
        successor_order: Vec<SectionAccountRow>,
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
    assigned_lifecycle_revision: Option<Id>,
    remove_member_lifecycle: Vec<(Id, Option<Id>)>,
    account_order_pin: Option<SectionAccountOrderPin>,
    sidebar_direct_assignment: bool,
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
        let assigned_lifecycle_revision = assigned_account
            .as_ref()
            .map(|a| state.account_lifecycle_revision(a.id))
            .transpose()?
            .flatten();
        let remove_member_lifecycle = match &summary {
            SectionChangeSummary::Remove {
                moved_to_default, ..
            } => moved_to_default
                .iter()
                .map(|&id| {
                    if state.is_account_archived(id) {
                        return Err(Error::Invalid(
                            "restore archived accounts before removing this section",
                        ));
                    }
                    Ok((id, state.account_lifecycle_revision(id)?))
                })
                .collect::<Result<Vec<_>>>()?,
            _ => vec![],
        };
        Ok(Self {
            id: Id::new_v4(),
            original: state.local_sections.clone(),
            successor,
            assigned_account,
            assigned_lifecycle_revision,
            remove_member_lifecycle,
            account_order_pin: None,
            sidebar_direct_assignment: false,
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
        next.account_orders
            .retain(|order| order.section != section_id);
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
    /// Move one account's display position within its exact named section.
    /// Group-owned/pinned active assignments remain reorderable without
    /// creating a direct conversation. Archived rows retain fixed original
    /// slots; only the nonarchived subset is reordered, never the global
    /// account array.
    pub fn reorder_account(
        state: &Snapshot,
        section: Id,
        account: Id,
        before: Option<Id>,
    ) -> Result<Self> {
        if before == Some(account) {
            return Err(Error::Invalid("same local account reorder target"));
        }
        let pin = SectionAccountOrderPin::capture(state, section)?;
        let mut next = state.local_sections.clone();
        let section = next.section(section).cloned().ok_or(Error::NotFound)?;
        let original_order = pin.rows();
        if original_order
            .iter()
            .any(|row| row.archived && (row.account == account || Some(row.account) == before))
        {
            return Err(Error::Invalid(
                "restore archived account before changing its position",
            ));
        }
        let mut active_order = original_order
            .iter()
            .filter(|row| !row.archived)
            .cloned()
            .collect::<Vec<_>>();
        let from = active_order
            .iter()
            .position(|row| row.account == account)
            .ok_or(Error::NotFound)?;
        let moved = active_order.remove(from);
        let target = before
            .map(|id| {
                active_order
                    .iter()
                    .find(|row| row.account == id)
                    .cloned()
                    .ok_or(Error::NotFound)
            })
            .transpose()?;
        let at = match before {
            Some(id) => active_order
                .iter()
                .position(|row| row.account == id)
                .ok_or(Error::NotFound)?,
            None => active_order.len(),
        };
        active_order.insert(at, moved.clone());
        let mut active = active_order.into_iter();
        let successor_order = original_order
            .iter()
            .map(|row| {
                if row.archived {
                    Ok(row.clone())
                } else {
                    active.next().ok_or(Error::Conflict)
                }
            })
            .collect::<Result<Vec<_>>>()?;
        if active.next().is_some() {
            return Err(Error::Conflict);
        }
        if successor_order == original_order {
            return Err(Error::Invalid("unchanged local account order"));
        }
        next.set_account_order(
            section.id(),
            successor_order.iter().map(|row| row.account).collect(),
        );
        let mut review = Self::prepare(
            state,
            next,
            None,
            SectionChangeSummary::ReorderAccount {
                section,
                moved,
                before: target,
                original_order,
                successor_order,
            },
        )?;
        review.account_order_pin = Some(pin);
        Ok(review)
    }
    pub fn assign(state: &Snapshot, account: Id, to: Option<Id>) -> Result<Self> {
        Self::assign_inner(state, account, to, false)
    }

    /// Row-local Dot sidebar action. Expand the named destination in the
    /// same transaction, so the moved row remains visible. Settings keeps
    /// its existing assignment-only behavior and may organize grouped accounts.
    pub fn assign_from_sidebar(state: &Snapshot, account: Id, to: Option<Id>) -> Result<Self> {
        Self::assign_inner(state, account, to, true)
    }

    fn assign_inner(
        state: &Snapshot,
        account: Id,
        to: Option<Id>,
        sidebar_direct_assignment: bool,
    ) -> Result<Self> {
        if sidebar_direct_assignment {
            let active = state.active_account(account, crate::active_route::RouteUse::Direct)?;
            if active.account().provider != crate::Provider::Dot {
                return Err(Error::Conflict);
            }
        }
        state.require_active_lifecycle(account)?;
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
        next.detach_ordered_account(account);
        if let Some(section) = to {
            next.assignments.push(Assignment { account, section });
            next.append_ordered_account(section, account);
            if sidebar_direct_assignment {
                next.sections
                    .iter_mut()
                    .find(|s| s.id == section)
                    .ok_or(Error::NotFound)?
                    .collapsed = false;
            }
        }
        let summary = SectionChangeSummary::Assign {
            account,
            name: current.name.clone(),
            from: source,
            to: destination,
        };
        let mut review = Self::prepare(state, next, Some(current), summary)?;
        review.sidebar_direct_assignment = sidebar_direct_assignment;
        Ok(review)
    }
    pub fn current(&self, state: &Snapshot) -> bool {
        state.local_sections == self.original
            && self.assigned_account.as_ref().is_none_or(|a| {
                state.account(a.id).ok() == Some(a)
                    && (!self.sidebar_direct_assignment
                        || state
                            .active_account_for(a, crate::active_route::RouteUse::Direct)
                            .is_ok())
                    && !state.is_account_archived(a.id)
                    && state
                        .account_lifecycle_revision(a.id)
                        .is_ok_and(|revision| revision == self.assigned_lifecycle_revision)
            })
            && self.remove_member_lifecycle.iter().all(|(id, revision)| {
                !state.is_account_archived(*id)
                    && state
                        .account_lifecycle_revision(*id)
                        .is_ok_and(|current| current == *revision)
            })
            && self
                .account_order_pin
                .as_ref()
                .is_none_or(|pin| pin.current(state))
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
    fn sidebar_assignment_expands_atomically_and_only_moves_active_direct_dot() {
        use crate::account_lifecycle::{LifecycleReview, LifecycleState};
        let (mut state, a, b, c) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let room = state
            .create_owned_room("Group", vec![b.id], RoomMode::Manual)
            .unwrap();
        state.set_account_pinned(c.id, true).unwrap();
        let mut sections = Vec::new();
        for name in ["Work", "Personal"] {
            let review = SectionChangeReview::create(&state, name).unwrap();
            sections.push(created_id(&review));
            store
                .confirm_section_change(&mut state, review, true)
                .unwrap();
        }
        let (work, personal) = (sections[0], sections[1]);
        for (account, section) in [(a.id, work), (b.id, personal)] {
            let review = SectionChangeReview::assign(&state, account, Some(section)).unwrap();
            store
                .confirm_section_change(&mut state, review, true)
                .unwrap();
        }
        let revision = state.local_sections().revision();
        store
            .toggle_local_section(&mut state, work, revision, false)
            .unwrap();
        let revision = state.local_sections().revision();
        store
            .toggle_local_section(&mut state, personal, revision, false)
            .unwrap();
        let baseline = other_state(&state);
        let settings = SectionChangeReview::assign(&state, c.id, Some(work)).unwrap();
        assert!(settings.successor.section(work).unwrap().collapsed());
        let before = std::fs::read(&path).unwrap();
        let old = SectionChangeReview::assign_from_sidebar(&state, c.id, Some(work)).unwrap();
        assert!(!old.successor.section(work).unwrap().collapsed());
        assert!(old.successor.section(personal).unwrap().collapsed());
        assert!(SectionChangeReview::assign_from_sidebar(&state, b.id, Some(work)).is_err());
        assert!(SectionChangeReview::assign_from_sidebar(&state, c.id, None).is_err());
        assert!(
            SectionChangeReview::assign_from_sidebar(&state, c.id, Some(Id::new_v4())).is_err()
        );
        // Exact save failure is atomic, and an unchanged unapproved review
        // can never silently mutate either the assignment or collapse state.
        let unlocked = Store::new(dir.path().join("unlocked.json"));
        let original = serde_json::to_vec(&state).unwrap();
        assert!(
            unlocked
                .confirm_section_change(&mut state, old, true)
                .is_err()
        );
        assert_eq!(serde_json::to_vec(&state).unwrap(), original);
        assert_eq!(std::fs::read(&path).unwrap(), before);
        let old = SectionChangeReview::assign_from_sidebar(&state, c.id, Some(work)).unwrap();
        assert!(
            store
                .confirm_section_change(&mut state, old, false)
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);

        let stale = SectionChangeReview::assign_from_sidebar(&state, c.id, Some(work)).unwrap();
        let rename = SectionChangeReview::rename(&state, work, "Research").unwrap();
        store
            .confirm_section_change(&mut state, rename, true)
            .unwrap();
        let changed = std::fs::read(&path).unwrap();
        assert!(
            store
                .confirm_section_change(&mut state, stale, true)
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), changed);
        let old = SectionChangeReview::assign_from_sidebar(&state, c.id, Some(work)).unwrap();
        let mut grouped = state.clone();
        // This does not alter the already reviewed LocalSections or Account,
        // yet a group now owns the target. Core must independently reject.
        grouped
            .create_owned_room("Different group", vec![c.id], RoomMode::Manual)
            .unwrap();
        assert!(!old.current(&grouped));
        assert!(SectionChangeReview::assign_from_sidebar(&grouped, c.id, Some(work)).is_err());
        assert!(grouped.require_direct_owner(c.id).is_err());
        assert_eq!(state.room_owner(b.id).unwrap(), RoomOwner::Group(room));
        let mut lifecycle = state.clone();
        let keys = Credentials::default();
        let lifecycle_store = Store::new(dir.path().join("lifecycle.json"))
            .lock()
            .unwrap();
        lifecycle_store.save(&lifecycle).unwrap();
        for target in [LifecycleState::Archived, LifecycleState::Active] {
            let review =
                LifecycleReview::prepare(&lifecycle, &keys, c.id, target, &BTreeSet::new())
                    .unwrap();
            let id = review.id();
            lifecycle_store
                .confirm_account_lifecycle(&mut lifecycle, &keys, review, id, &BTreeSet::new())
                .unwrap();
            assert!(!old.current(&lifecycle));
            if target == LifecycleState::Archived {
                assert!(
                    SectionChangeReview::assign_from_sidebar(&lifecycle, c.id, Some(work)).is_err()
                );
            }
        }
        store.confirm_section_change(&mut state, old, true).unwrap();
        assert_eq!(state.local_sections().assigned_section(c.id), Some(work));
        assert!(!state.local_sections().section(work).unwrap().collapsed());
        assert!(
            state
                .local_sections()
                .section(personal)
                .unwrap()
                .collapsed()
        );
        assert!(state.is_account_pinned(c.id));
        assert_eq!(other_state(&state), baseline);
        assert_eq!(other_state(&store.load().unwrap()), baseline);
        let back = SectionChangeReview::assign_from_sidebar(&state, c.id, None).unwrap();
        store
            .confirm_section_change(&mut state, back, true)
            .unwrap();
        assert_eq!(state.local_sections().assigned_section(c.id), None);
        assert_eq!(other_state(&state), baseline);
        assert_eq!(other_state(&store.load().unwrap()), baseline);
    }

    #[test]
    fn sidebar_assignment_preserves_unmoved_custom_slots_and_rejects_other_providers() {
        let (mut state, a, b, c) = fixture();
        let d = account("Direct D");
        let e = account("Direct E");
        let non_dot = Account::new(
            "Other provider",
            Provider::GeminiApi,
            Provider::GeminiApi.default_url(),
            Provider::GeminiApi.default_model(),
        )
        .unwrap();
        for account in [&d, &e, &non_dot] {
            state.add_account(account.clone()).unwrap();
        }
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut sections = Vec::new();
        for name in ["Work", "Personal"] {
            let create = SectionChangeReview::create(&state, name).unwrap();
            sections.push(created_id(&create));
            store
                .confirm_section_change(&mut state, create, true)
                .unwrap();
        }
        let (work, personal) = (sections[0], sections[1]);
        for (id, section) in [
            (a.id, work),
            (b.id, work),
            (c.id, work),
            (d.id, personal),
            (e.id, personal),
        ] {
            let assign = SectionChangeReview::assign(&state, id, Some(section)).unwrap();
            store
                .confirm_section_change(&mut state, assign, true)
                .unwrap();
        }
        for (section, moved, prior) in [(work, c.id, a.id), (personal, e.id, d.id)] {
            let reorder =
                SectionChangeReview::reorder_account(&state, section, moved, Some(prior)).unwrap();
            store
                .confirm_section_change(&mut state, reorder, true)
                .unwrap();
        }
        assert!(SectionChangeReview::assign(&state, non_dot.id, Some(work)).is_ok());
        assert!(SectionChangeReview::assign_from_sidebar(&state, non_dot.id, Some(work)).is_err());
        let baseline = other_state(&state);
        let move_a =
            SectionChangeReview::assign_from_sidebar(&state, a.id, Some(personal)).unwrap();
        store
            .confirm_section_change(&mut state, move_a, true)
            .unwrap();
        assert_eq!(
            state.local_section_account_order(work).unwrap(),
            vec![c.id, b.id]
        );
        assert_eq!(
            state.local_section_account_order(personal).unwrap(),
            vec![e.id, d.id, a.id]
        );
        assert_eq!(other_state(&state), baseline);
        let back = SectionChangeReview::assign_from_sidebar(&state, a.id, None).unwrap();
        store
            .confirm_section_change(&mut state, back, true)
            .unwrap();
        assert_eq!(
            state.local_section_account_order(work).unwrap(),
            vec![c.id, b.id]
        );
        assert_eq!(
            state.local_section_account_order(personal).unwrap(),
            vec![e.id, d.id]
        );
        assert_eq!(other_state(&state), baseline);
        assert_eq!(other_state(&store.load().unwrap()), baseline);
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
    fn section_account_order_default_compat_and_strict_complete_membership() {
        let (mut state, a, b, c) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let create = SectionChangeReview::create(&state, "Work").unwrap();
        let section = created_id(&create);
        store
            .confirm_section_change(&mut state, create, true)
            .unwrap();
        // Assignment sequence is deliberately unlike global account order.
        for id in [c.id, a.id, b.id] {
            let review = SectionChangeReview::assign(&state, id, Some(section)).unwrap();
            store
                .confirm_section_change(&mut state, review, true)
                .unwrap();
        }
        let legacy = serde_json::to_value(&state).unwrap();
        assert!(legacy["local_sections"].get("account_orders").is_none());
        let old: Snapshot = serde_json::from_value(legacy.clone()).unwrap();
        assert_eq!(serde_json::to_value(&old).unwrap(), legacy);
        assert_eq!(
            old.local_section_account_order(section).unwrap(),
            vec![a.id, b.id, c.id]
        );
        for orders in [
            json!([{"section":section,"accounts":[]}]),
            json!([{"section":section,"accounts":[a.id,b.id]}]),
            json!([{"section":section,"accounts":[a.id,b.id,b.id]}]),
            json!([{"section":section,"accounts":[a.id,b.id,Id::new_v4()]}]),
            json!([{"section":Id::new_v4(),"accounts":[a.id,b.id,c.id]}]),
            json!([{"section":section,"accounts":[a.id,b.id,c.id]},{"section":section,"accounts":[c.id,b.id,a.id]}]),
        ] {
            let mut value = legacy.clone();
            value["local_sections"]["account_orders"] = orders;
            assert!(
                serde_json::from_value::<Snapshot>(value)
                    .unwrap()
                    .validate()
                    .is_err()
            );
        }
        let mut value = legacy;
        value["local_sections"]["account_orders"] =
            json!([{"section":section,"accounts":[c.id,a.id,b.id]}]);
        let loaded: Snapshot = serde_json::from_value(value).unwrap();
        loaded.validate().unwrap();
        assert_eq!(
            loaded.local_section_account_order(section).unwrap(),
            vec![c.id, a.id, b.id]
        );
        assert_eq!(loaded.accounts, state.accounts);
    }

    #[test]
    fn archived_section_slots_and_pins_are_read_only_and_reviews_fence_restore_aba() {
        use crate::account_lifecycle::{LifecycleReview, LifecycleState};
        let (mut state, a, b, c) = fixture();
        let d = account("Other direct D");
        let mut e = account("Other direct E");
        e.remote_profile = Some("E-profile".into());
        e.remote_room = Some("E-room".into());
        state.add_account(d.clone()).unwrap();
        state.add_account(e.clone()).unwrap();
        let room = state
            .create_owned_room("Group", vec![b.id], RoomMode::Manual)
            .unwrap();
        state.set_account_pinned(c.id, true).unwrap();
        state.set_account_pinned(e.id, true).unwrap();
        let mut keys = Credentials::default();
        keys.set(c.id, "synthetic-section-lifecycle-only".into())
            .unwrap();
        let generation = keys.generation(c.id);
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::new(tmp.path().join("state.json")).lock().unwrap();
        let create = SectionChangeReview::create(&state, "Work").unwrap();
        let work = created_id(&create);
        store
            .confirm_section_change(&mut state, create, true)
            .unwrap();
        for id in [a.id, b.id, c.id, d.id, e.id] {
            let assign = SectionChangeReview::assign(&state, id, Some(work)).unwrap();
            store
                .confirm_section_change(&mut state, assign, true)
                .unwrap();
        }
        let ids = |s: &Snapshot| s.local_section_account_order(work).unwrap();
        let original = ids(&state);
        assert_eq!(original, vec![a.id, b.id, c.id, d.id, e.id]);
        let pin_before = state.local_section_account_rows(work).unwrap();
        let old_assign = SectionChangeReview::assign(&state, c.id, None).unwrap();
        let old_order =
            SectionChangeReview::reorder_account(&state, work, d.id, Some(a.id)).unwrap();
        let old_remove = SectionChangeReview::remove(&state, work).unwrap();
        let update = |state: &mut Snapshot, id: Id, target| {
            let r = LifecycleReview::prepare(state, &keys, id, target, &BTreeSet::new()).unwrap();
            let review_id = r.id();
            store
                .confirm_account_lifecycle(state, &keys, r, review_id, &BTreeSet::new())
                .unwrap();
        };
        update(&mut state, c.id, LifecycleState::Archived);
        assert!(!old_assign.current(&state));
        assert!(!old_order.current(&state));
        assert!(!old_remove.current(&state));
        assert_ne!(state.local_section_account_rows(work).unwrap(), pin_before);
        assert_eq!(ids(&state), original);
        assert!(state.is_account_pinned(c.id));
        assert!(state.set_account_pinned(c.id, false).is_err());
        assert!(state.set_account_pinned(c.id, true).is_err());
        assert!(SectionChangeReview::assign(&state, c.id, None).is_err());
        assert!(SectionChangeReview::reorder_account(&state, work, c.id, Some(a.id)).is_err());
        assert!(SectionChangeReview::reorder_account(&state, work, d.id, Some(c.id)).is_err());
        assert!(SectionChangeReview::remove(&state, work).is_err());

        update(&mut state, c.id, LifecycleState::Active);
        // Exactly the original local Account, section revision, owner,
        // pin, credential bytes and slot return; only lifecycle changed.
        assert_eq!(ids(&state), original);
        assert_eq!(state.account(c.id).unwrap(), &c);
        assert_eq!(keys.generation(c.id), generation);
        assert!(state.is_account_pinned(c.id));
        assert!(!old_assign.current(&state));
        assert!(!old_order.current(&state));
        assert!(!old_remove.current(&state));
        assert_ne!(state.local_section_account_rows(work).unwrap(), pin_before);
        let before = serde_json::to_vec(&state).unwrap();
        for stale in [old_assign, old_order, old_remove] {
            assert!(
                store
                    .confirm_section_change(&mut state, stale, true)
                    .is_err()
            );
        }
        assert_eq!(serde_json::to_vec(&state).unwrap(), before);

        update(&mut state, c.id, LifecycleState::Archived);
        update(&mut state, e.id, LifecycleState::Archived);
        let rows = state.local_section_account_rows(work).unwrap();
        assert!(rows[2].archived && rows[2].pinned);
        assert!(rows[4].archived && rows[4].pinned);
        assert_eq!(rows[1].owner, Some(RoomOwner::Group(room)));
        let before = other_state(&state);
        let change = SectionChangeReview::reorder_account(&state, work, d.id, Some(a.id)).unwrap();
        assert!(
            matches!(change.summary(), SectionChangeSummary::ReorderAccount { successor_order, .. }
            if successor_order.iter().map(|r| r.account).collect::<Vec<_>>() == vec![d.id,a.id,c.id,b.id,e.id])
        );
        store
            .confirm_section_change(&mut state, change, true)
            .unwrap();
        assert_eq!(ids(&state), vec![d.id, a.id, c.id, b.id, e.id]);
        assert_eq!(
            state.local_section_account_orders().unwrap()[&work],
            ids(&state)
        );
        assert_eq!(named_capture(&state, false), named_capture(&state, true));
        assert_eq!(other_state(&state), before);
        let mut reloaded = store.load().unwrap();
        assert_eq!(ids(&reloaded), ids(&state));
        assert!(reloaded.is_account_pinned(c.id) && reloaded.is_account_pinned(e.id));
        assert_eq!(reloaded.local_sections().assigned_section(c.id), Some(work));
        assert_eq!(reloaded.local_sections().assigned_section(e.id), Some(work));
        let change = SectionChangeReview::reorder_account(&reloaded, work, d.id, None).unwrap();
        store
            .confirm_section_change(&mut reloaded, change, true)
            .unwrap();
        assert_eq!(ids(&reloaded), original);
        update(&mut reloaded, c.id, LifecycleState::Active);
        update(&mut reloaded, e.id, LifecycleState::Active);
        assert!(SectionChangeReview::assign(&reloaded, c.id, None).is_ok());
        assert!(SectionChangeReview::remove(&reloaded, work).is_ok());
        assert_eq!(ids(&reloaded), original);
        assert!(reloaded.is_account_pinned(c.id) && reloaded.is_account_pinned(e.id));
    }

    #[test]
    fn section_account_order_exact_review_hidden_routes_and_store_lifecycle() {
        let (mut state, a, b, c) = fixture();
        let d = account("Other direct D");
        let e = account("Other direct E");
        state.add_account(d.clone()).unwrap();
        state.add_account(e.clone()).unwrap();
        let room = state
            .create_owned_room("Group", vec![b.id], RoomMode::Manual)
            .unwrap();
        state.set_account_pinned(c.id, true).unwrap();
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
            .push(Schedule::new(c.clone(), "Task", "fixture prompt", 1, 10, None).unwrap());
        let mut credentials = Credentials::default();
        credentials
            .set(c.id, "synthetic-section-account-order-only".into())
            .unwrap();
        let generation = credentials.generation(c.id);
        let baseline = other_state(&state);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let create = SectionChangeReview::create(&state, "Work").unwrap();
        let work = created_id(&create);
        store
            .confirm_section_change(&mut state, create, true)
            .unwrap();
        let create = SectionChangeReview::create(&state, "Other").unwrap();
        let other = created_id(&create);
        store
            .confirm_section_change(&mut state, create, true)
            .unwrap();
        for (id, section) in [
            (a.id, work),
            (b.id, work),
            (c.id, work),
            (d.id, other),
            (e.id, other),
        ] {
            let review = SectionChangeReview::assign(&state, id, Some(section)).unwrap();
            store
                .confirm_section_change(&mut state, review, true)
                .unwrap();
        }
        let bytes = std::fs::read(&path).unwrap();
        for (source, before) in [
            (a.id, Some(a.id)),
            (a.id, Some(b.id)),
            (c.id, None),
            (a.id, Some(d.id)),
            (d.id, None),
            (Id::new_v4(), None),
        ] {
            assert!(SectionChangeReview::reorder_account(&state, work, source, before).is_err());
        }
        let reviewed =
            SectionChangeReview::reorder_account(&state, work, c.id, Some(a.id)).unwrap();
        let row_ids =
            |rows: &[SectionAccountRow]| rows.iter().map(|r| r.account).collect::<Vec<_>>();
        match reviewed.summary() {
            SectionChangeSummary::ReorderAccount {
                section,
                moved,
                before,
                original_order,
                successor_order,
            } => {
                assert_eq!(section.id(), work);
                assert_eq!(moved.account, c.id);
                assert!(moved.pinned && moved.owner == Some(RoomOwner::Direct));
                assert_eq!(before.as_ref().map(|r| r.account), Some(a.id));
                assert_eq!(row_ids(original_order), vec![a.id, b.id, c.id]);
                assert_eq!(row_ids(successor_order), vec![c.id, a.id, b.id]);
                assert_eq!(original_order[1].owner, Some(RoomOwner::Group(room)));
            }
            _ => panic!("account order review"),
        }
        assert!(
            store
                .confirm_section_change(&mut state, reviewed, false)
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        let stale = SectionChangeReview::reorder_account(&state, work, c.id, Some(a.id)).unwrap();
        let mut changed = state.clone();
        changed.accounts.swap(0, 1);
        assert!(!stale.current(&changed));
        let mut changed = state.clone();
        changed
            .accounts
            .iter_mut()
            .find(|a| a.id == c.id)
            .unwrap()
            .name = "Rename fixture".into();
        assert!(!stale.current(&changed));
        let mut changed = state.clone();
        changed.set_account_pinned(c.id, false).unwrap();
        assert!(!stale.current(&changed));
        let mut changed = state.clone();
        changed.remove_owned_member(room, b.id).unwrap();
        changed.add_owned_member(room, b.id).unwrap();
        assert!(!stale.current(&changed));
        let fresh = SectionChangeReview::reorder_account(&state, work, c.id, Some(a.id)).unwrap();
        store
            .confirm_section_change(&mut state, fresh, true)
            .unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert!(
            store
                .confirm_section_change(&mut state, stale, true)
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert_eq!(
            state.local_section_account_order(work).unwrap(),
            vec![c.id, a.id, b.id]
        );
        assert_eq!(other_state(&state), baseline);
        assert_eq!(credentials.generation(c.id), generation);
        assert!(state.require_direct_owner(b.id).is_err());
        assert!(state.is_account_pinned(c.id));
        let stale_roundtrip =
            SectionChangeReview::reorder_account(&state, work, b.id, Some(c.id)).unwrap();
        let restore = SectionChangeReview::reorder_account(&state, work, c.id, None).unwrap();
        store
            .confirm_section_change(&mut state, restore, true)
            .unwrap();
        let restore = SectionChangeReview::reorder_account(&state, work, c.id, Some(a.id)).unwrap();
        store
            .confirm_section_change(&mut state, restore, true)
            .unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert!(
            store
                .confirm_section_change(&mut state, stale_roundtrip, true)
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert_eq!(other_state(&state), baseline);

        let reorder =
            SectionChangeReview::reorder_account(&state, other, e.id, Some(d.id)).unwrap();
        store
            .confirm_section_change(&mut state, reorder, true)
            .unwrap();
        let move_account = SectionChangeReview::assign(&state, b.id, Some(other)).unwrap();
        store
            .confirm_section_change(&mut state, move_account, true)
            .unwrap();
        assert_eq!(
            state.local_section_account_order(work).unwrap(),
            vec![c.id, a.id]
        );
        assert_eq!(
            state.local_section_account_order(other).unwrap(),
            vec![e.id, d.id, b.id]
        );
        assert_eq!(other_state(&state), baseline);
        let saved = state.local_sections().clone();
        drop(store);
        let store = Store::new(path).lock().unwrap();
        let mut reopened = store.load().unwrap();
        assert_eq!(reopened.local_sections(), &saved);
        assert_eq!(other_state(&reopened), baseline);
        let remove =
            UnusedDotRemovalReview::prepare(&reopened, &credentials, a.id, &BTreeSet::new())
                .unwrap();
        remove
            .confirm(
                &store,
                &mut reopened,
                &mut credentials,
                &BTreeSet::new(),
                true,
            )
            .unwrap();
        assert_eq!(
            reopened.local_section_account_order(work).unwrap(),
            vec![c.id]
        );
        let remove = SectionChangeReview::remove(&reopened, work).unwrap();
        store
            .confirm_section_change(&mut reopened, remove, true)
            .unwrap();
        assert!(reopened.local_sections().assigned_section(c.id).is_none());
        assert!(
            reopened
                .local_sections()
                .account_orders
                .iter()
                .all(|order| order.section != work)
        );
        assert_eq!(
            reopened.local_section_account_order(other).unwrap(),
            vec![e.id, d.id, b.id]
        );
        assert!(reopened.require_direct_owner(b.id).is_err());
        assert!(reopened.is_account_pinned(c.id));
        assert_eq!(credentials.generation(c.id), generation);
        reopened.validate().unwrap();
        assert_eq!(
            store.load().unwrap().local_sections(),
            reopened.local_sections()
        );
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
    fn projection_fixture(accounts: usize, sections: usize) -> Snapshot {
        let mut state = Snapshot::default();
        for i in 0..accounts {
            state
                .add_account(account(&format!("Synthetic {i}")))
                .unwrap();
        }
        state.local_sections.revision = Some(Id::new_v4());
        for n in 0..sections {
            let section = Id::new_v4();
            state.local_sections.sections.push(LocalSection {
                id: section,
                name: format!("Section {n}"),
                collapsed: n % 7 == 0,
            });
            let mut members = Vec::new();
            for a in state.accounts.iter().skip(n).step_by(sections) {
                state.local_sections.assignments.push(Assignment {
                    account: a.id,
                    section,
                });
                members.push(a.id);
            }
            members.reverse();
            state
                .local_sections
                .account_orders
                .push(SectionAccountOrder {
                    section,
                    accounts: members,
                });
        }
        state.validate().unwrap();
        state
    }
    // Same named regular roster selection/grouping/rank sort path as
    // Sidebar Roster::capture. No rendering or persistence in the timing.
    fn named_capture(state: &Snapshot, bulk: bool) -> Vec<(Option<Id>, Vec<Id>)> {
        use std::collections::BTreeMap;
        let sections = state.local_sections();
        let mut by_section = BTreeMap::<Option<Id>, Vec<_>>::new();
        for row in state
            .direct_display_roster()
            .into_iter()
            .filter(|a| !a.pinned())
        {
            let section = sections
                .assigned_section(row.account().id)
                .filter(|id| sections.section(*id).is_some());
            by_section
                .entry(section)
                .or_default()
                .push(row.account().id);
        }
        let mut orders = if bulk {
            state.local_section_account_orders().ok()
        } else {
            None
        };
        let mut out = Vec::new();
        if let Some(rows) = by_section.remove(&None) {
            out.push((None, rows));
        }
        for section in sections.sections() {
            if let Some(mut rows) = by_section.remove(&Some(section.id())) {
                let order = if bulk {
                    orders.as_mut().and_then(|o| o.remove(&section.id()))
                } else {
                    state.local_section_account_order(section.id()).ok()
                };
                if let Some(order) = order {
                    let ranks: BTreeMap<_, _> = order
                        .into_iter()
                        .enumerate()
                        .map(|(i, id)| (id, i))
                        .collect();
                    rows.sort_by_key(|id| ranks.get(id).copied().unwrap_or(usize::MAX));
                }
                out.push((Some(section.id()), rows));
            }
        }
        out
    }
    #[test]
    fn bulk_section_orders_exact_singleton_semantics() {
        let mut state = projection_fixture(512, 32);
        let bulk = state.local_section_account_orders().unwrap();
        assert_eq!(bulk.len(), 32);
        for section in state.local_sections.sections() {
            assert_eq!(
                bulk[&section.id()],
                state.local_section_account_order(section.id()).unwrap()
            );
        }
        assert_eq!(named_capture(&state, false), named_capture(&state, true));
        // Mixed explicit/legacy sections, empty named section, unassigned
        // accounts, hidden named sections, grouped and pinned rows.
        state = projection_fixture(16, 4);
        let sections = state
            .local_sections
            .sections
            .iter()
            .map(|s| s.id)
            .collect::<Vec<_>>();
        state
            .local_sections
            .account_orders
            .retain(|o| o.section == sections[0]);
        state
            .local_sections
            .assignments
            .retain(|a| a.section != sections[3]);
        let first = state.accounts[0].id;
        let second = state.accounts[1].id;
        state.set_account_pinned(first, true).unwrap();
        state
            .create_owned_room("Synthetic group", vec![second], RoomMode::Manual)
            .unwrap();
        state.accounts.swap(5, 9);
        state.validate().unwrap();
        let before = serde_json::to_vec(&state).unwrap();
        let bulk = state.local_section_account_orders().unwrap();
        for section in state.local_sections.sections() {
            assert_eq!(
                bulk[&section.id()],
                state.local_section_account_order(section.id()).unwrap()
            );
        }
        assert!(bulk[&sections[0]].contains(&first));
        assert!(bulk[&sections[1]].contains(&second));
        assert!(bulk[&sections[3]].is_empty());
        assert_eq!(named_capture(&state, false), named_capture(&state, true));
        assert!(
            !named_capture(&state, true)
                .iter()
                .flat_map(|(_, rows)| rows)
                .any(|id| *id == first || *id == second)
        );
        assert_eq!(serde_json::to_vec(&state).unwrap(), before);
        assert!(
            Snapshot::default()
                .local_section_account_orders()
                .unwrap()
                .is_empty()
        );
        assert!(state.local_section_account_order(Id::new_v4()).is_err());
    }
    #[test]
    fn bulk_section_orders_fail_closed_like_singleton_and_keep_fallback() {
        let state = projection_fixture(16, 4);
        let section = state.local_sections.sections[0].id;
        for malformed in 0..8 {
            let mut candidate = state.clone();
            match malformed {
                0 => candidate.accounts.push(candidate.accounts[0].clone()),
                1 => candidate
                    .local_sections
                    .sections
                    .push(candidate.local_sections.sections[0].clone()),
                2 => candidate
                    .local_sections
                    .assignments
                    .push(candidate.local_sections.assignments[0].clone()),
                3 => candidate.local_sections.assignments[0].account = Id::new_v4(),
                4 => {
                    candidate.local_sections.account_orders[0].accounts.pop();
                }
                5 => candidate
                    .local_sections
                    .account_orders
                    .push(candidate.local_sections.account_orders[0].clone()),
                6 => candidate.local_sections.revision = None,
                7 => candidate.local_sections.assignments[0].section = Id::new_v4(),
                _ => unreachable!(),
            }
            let before = serde_json::to_vec(&candidate).unwrap();
            let bulk = candidate
                .local_section_account_orders()
                .unwrap_err()
                .to_string();
            assert_eq!(
                bulk,
                candidate
                    .local_section_account_order(section)
                    .unwrap_err()
                    .to_string()
            );
            for section in candidate.local_sections.sections() {
                assert_eq!(
                    bulk,
                    candidate
                        .local_section_account_order(section.id())
                        .unwrap_err()
                        .to_string()
                );
            }
            assert_eq!(
                named_capture(&candidate, false),
                named_capture(&candidate, true)
            );
            assert_eq!(serde_json::to_vec(&candidate).unwrap(), before);
        }
    }
    #[test]
    #[ignore = "paired synthetic benchmark; run explicitly"]
    fn benchmark_bulk_section_projection() {
        use std::{hint::black_box, time::Instant};
        for (accounts, sections, repeats) in [
            (16, 1, 32),
            (16, 2, 32),
            (32, 4, 16),
            (128, 8, 8),
            (512, 2, 3),
            (512, 32, 3),
        ] {
            let state = projection_fixture(accounts, sections);
            assert_eq!(state.accounts.len(), accounts);
            assert_eq!(state.local_sections.account_orders.len(), sections);
            assert_eq!(named_capture(&state, false), named_capture(&state, true));
            let mut current = Vec::new();
            let mut bulk = Vec::new();
            for _ in 0..2 {
                black_box(named_capture(&state, false));
                black_box(named_capture(&state, true));
            }
            for i in 0..9 {
                for optimized in [i % 2 == 1, i % 2 == 0] {
                    let start = Instant::now();
                    for _ in 0..repeats {
                        black_box(named_capture(black_box(&state), optimized));
                    }
                    let ms = start.elapsed().as_secs_f64() * 1000.0 / repeats as f64;
                    if optimized {
                        bulk.push(ms)
                    } else {
                        current.push(ms)
                    }
                }
            }
            current.sort_by(f64::total_cmp);
            bulk.sort_by(f64::total_cmp);
            eprintln!(
                "accounts={accounts} sections={sections} repeats={repeats} current_ms={current:?} bulk_ms={bulk:?} medians {:.4} / {:.4} speedup {:.2}x",
                current[4],
                bulk[4],
                current[4] / bulk[4]
            );
        }
    }
}
