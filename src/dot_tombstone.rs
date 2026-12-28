//! Bounded local evidence of explicit remote message deletion. A tombstone
//! contains identity and a deletion time only, never the deleted text or
//! attachment metadata. Existing local history is retained, not resurrected.
use crate::{Account, Error, Id, Provider, Result, Snapshot, dot::valid_id};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

const MAX_GLOBAL: usize = 8192;
const MAX_PER_ROUTE: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Scope {
    account: Id,
    profile: String,
    room: String,
    workspace: Option<String>,
}
impl Scope {
    fn capture(a: &Account) -> Result<Self> {
        if a.provider != Provider::Dot {
            return Err(Error::Unsupported);
        }
        let scope = Self {
            account: a.id,
            profile: a.remote_profile.clone().ok_or(Error::Conflict)?,
            room: a.remote_room.clone().ok_or(Error::Conflict)?,
            workspace: a.dot_account_id.clone(),
        };
        scope.validate()?;
        Ok(scope)
    }
    fn validate(&self) -> Result<()> {
        if self.account.is_nil()
            || !valid_id(&self.profile)
            || !valid_id(&self.room)
            || self
                .workspace
                .as_deref()
                .is_some_and(|s| !valid_id(s) || !s.is_ascii())
        {
            return Err(Error::Conflict);
        }
        Ok(())
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoteTombstone {
    scope: Scope,
    remote_id: String,
    deleted_at_ms: u64,
}
pub(crate) fn has_deletion_marker(v: &Value) -> bool {
    v.get("deleted_at").is_some_and(|v| !v.is_null())
}
impl RemoteTombstone {
    /// Only an explicit non-null deleted_at is deletion evidence. Unknown
    /// malformed markers must never fall back to message normalization.
    pub(crate) fn from_wire(a: &Account, v: &Value) -> Result<Option<Self>> {
        if !has_deletion_marker(v) {
            return Ok(None);
        }
        let scope = Scope::capture(a)?;
        if v.get("room_id")
            .is_some_and(|r| r.as_str() != Some(&scope.room))
        {
            return Err(Error::Conflict);
        }
        let remote_id = crate::dot::message_id(v).ok_or(Error::Protocol)?;
        // Reject ambiguous aliases even if one alias happens to be valid.
        if let (Some(id), Some(alias)) = (v.get("id"), v.get("message_id"))
            && id != alias
        {
            return Err(Error::Conflict);
        }
        let deleted_at_ms = v
            .get("deleted_at")
            .and_then(Value::as_str)
            .filter(|s| s.len() <= 64)
            .and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok())
            .and_then(|t| u64::try_from(t.unix_timestamp_nanos() / 1_000_000).ok())
            .filter(|t| *t > 0)
            .ok_or(Error::Protocol)?;
        let row = Self {
            scope,
            remote_id,
            deleted_at_ms,
        };
        row.validate()?;
        Ok(Some(row))
    }
    fn validate(&self) -> Result<()> {
        self.scope.validate()?;
        if !valid_id(&self.remote_id) || self.deleted_at_ms == 0 {
            return Err(Error::Protocol);
        }
        Ok(())
    }
    pub fn remote_id(&self) -> &str {
        &self.remote_id
    }
    pub fn deleted_at_ms(&self) -> u64 {
        self.deleted_at_ms
    }
    pub(crate) fn matches(&self, a: &Account) -> bool {
        Scope::capture(a).is_ok_and(|scope| scope == self.scope)
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoteTombstones {
    rows: Vec<RemoteTombstone>,
}
impl RemoteTombstones {
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
    pub fn len(&self) -> usize {
        self.rows.len()
    }
    pub(crate) fn validate_for_snapshot(&self, state: &Snapshot) -> Result<()> {
        if self.rows.len() > MAX_GLOBAL {
            return Err(Error::Limit);
        }
        let mut keys = BTreeSet::new();
        let mut counts = BTreeMap::new();
        for row in &self.rows {
            row.validate()?;
            if state.account(row.scope.account)?.provider != Provider::Dot
                || !keys.insert((&row.scope, row.remote_id.as_str()))
            {
                return Err(Error::Conflict);
            }
            let n = counts.entry(&row.scope).or_insert(0usize);
            *n += 1;
            if *n > MAX_PER_ROUTE {
                return Err(Error::Limit);
            }
        }
        Ok(())
    }
    pub(crate) fn insert(&mut self, a: &Account, row: RemoteTombstone) -> Result<bool> {
        row.validate()?;
        if !row.matches(a) {
            return Err(Error::Conflict);
        }
        if self
            .rows
            .iter()
            .any(|old| old.scope == row.scope && old.remote_id == row.remote_id)
        {
            // First exact deletion observation stays durable. A later stale
            // row or repeated marker cannot revive the content.
            return Ok(false);
        }
        if self.rows.len() >= MAX_GLOBAL
            || self
                .rows
                .iter()
                .filter(|old| old.scope == row.scope)
                .count()
                >= MAX_PER_ROUTE
        {
            return Err(Error::Limit);
        }
        self.rows.push(row);
        Ok(true)
    }
    fn lookup(&self, scope: &Scope, remote: &str) -> Option<u64> {
        self.rows
            .iter()
            .find(|row| &row.scope == scope && row.remote_id == remote)
            .map(RemoteTombstone::deleted_at_ms)
    }
}
/// Ephemeral read-only membership index for one exact current direct
/// route. Contains only borrowed remote deletion identities, never text or
/// attachments; cannot outlive the immutable Snapshot it was built from.
pub struct DirectDeletionIndex<'a> {
    ids: BTreeSet<&'a str>,
}
impl DirectDeletionIndex<'_> {
    pub fn contains(&self, remote: &str) -> bool {
        self.ids.contains(remote)
    }
}
impl Snapshot {
    /// One scan of bounded tombstones per direct transcript projection,
    /// rather than rebuilding the account scope and scanning them per row.
    /// Uses exactly the same scope capture as dot_message_deleted_at.
    pub fn dot_direct_deletion_index(&self, account: Id) -> DirectDeletionIndex<'_> {
        let scope = self
            .account(account)
            .ok()
            .and_then(|a| Scope::capture(a).ok());
        let ids = scope.map_or_else(BTreeSet::new, |scope| {
            self.dot_tombstones
                .rows
                .iter()
                .filter(|row| row.scope == scope)
                .map(|row| row.remote_id.as_str())
                .collect()
        });
        DirectDeletionIndex { ids }
    }
}
impl Snapshot {
    /// Current exact Dot route deletion marker. Absence does NOT certify
    /// the remote message exists; retained local history is not erased.
    pub fn dot_message_deleted_at(&self, account: Id, remote: &str) -> Option<u64> {
        let scope = Scope::capture(self.account(account).ok()?).ok()?;
        self.dot_tombstones.lookup(&scope, remote)
    }
    /// Exact group deletion identities in one bounded scan. Unlike direct
    /// deletion lookup, historical stamps select their original route/epoch.
    /// No current-account inference and no message content retained.
    pub fn dot_group_deleted_rows(&self, group: Id) -> BTreeSet<Id> {
        let Some(room) = self.rooms.iter().find(|r| r.id == group) else {
            return BTreeSet::new();
        };
        let deleted: BTreeSet<_> = self
            .dot_tombstones
            .rows
            .iter()
            .map(|t| {
                (
                    t.scope.account,
                    t.scope.profile.as_str(),
                    t.scope.room.as_str(),
                    t.scope.workspace.as_deref(),
                    t.remote_id.as_str(),
                )
            })
            .collect();
        room.projection_provenance
            .iter()
            .filter_map(|(row, stamp)| {
                deleted
                    .contains(&(
                        stamp.member,
                        stamp.profile.as_str(),
                        stamp.remote_room.as_str(),
                        stamp.workspace.as_deref(),
                        stamp.remote_id.as_str(),
                    ))
                    .then_some(*row)
            })
            .collect()
    }

    /// A historical group projection may belong to a prior route/epoch.
    /// Resolve only exact durable provenance, never a guessed same ID.
    pub fn dot_group_message_deleted_at(&self, group: Id, row_id: Id) -> Option<u64> {
        let room = self.rooms.iter().find(|r| r.id == group)?;
        let p = room.projection_provenance.get(&row_id)?;
        let scope = Scope {
            account: p.member,
            profile: p.profile.clone(),
            room: p.remote_room.clone(),
            workspace: p.workspace.clone(),
        };
        self.dot_tombstones.lookup(&scope, &p.remote_id)
    }
}

#[cfg(test)]
mod projection_index_tests {
    use super::*;
    use crate::{Delivery, Message, Role};
    use std::borrow::Cow;

    #[test]
    fn direct_index_10k_rows_exact_scope_and_projection_cost() {
        let mut state = Snapshot::default();
        let mut a = Account::new(
            "Synthetic direct",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        a.remote_profile = Some("fixture-profile".into());
        a.remote_room = Some("fixture-room".into());
        state.add_account(a.clone()).unwrap();
        let scope = Scope::capture(&a).unwrap();
        // 4096 real, bounded tombstone records. Exactly one matches the
        // visible 10k-row fixture; all remaining IDs are disjoint.
        state.dot_tombstones.rows = (0..MAX_PER_ROUTE)
            .map(|i| RemoteTombstone {
                scope: scope.clone(),
                remote_id: if i == 0 {
                    "visible-5000".into()
                } else {
                    format!("other-{i}")
                },
                deleted_at_ms: 1,
            })
            .collect();
        state.dot_tombstones.validate_for_snapshot(&state).unwrap();
        let rows: Vec<_> = (0..10_000)
            .map(|i| {
                let mut m =
                    Message::new(Role::Assistant, "x".repeat(1024), None, Delivery::Accepted)
                        .unwrap();
                m.remote_id = Some(format!("visible-{i}"));
                m
            })
            .collect();
        // Count the exact legacy linear scan positions on this fixture,
        // not wall-clock timings. Old render did this full scan twice.
        let old_comparisons: usize = rows
            .iter()
            .map(|m| {
                state
                    .dot_tombstones
                    .rows
                    .iter()
                    .position(|row| {
                        row.scope == scope
                            && row.remote_id.as_str() == m.remote_id.as_deref().unwrap()
                    })
                    .map_or(MAX_PER_ROUTE, |i| i + 1)
            })
            .sum();
        assert_eq!(old_comparisons, 9999 * MAX_PER_ROUTE + 1);
        assert_eq!(old_comparisons * 2, 81_911_810);
        let index = state.dot_direct_deletion_index(a.id);
        assert_eq!(index.ids.len(), MAX_PER_ROUTE);
        let (mut borrowed, mut owned) = (0, 0);
        for (i, m) in rows.iter().enumerate() {
            let projected = crate::export::current_direct_transcript_row(&index, m);
            match projected {
                Cow::Borrowed(row) => {
                    borrowed += 1;
                    assert_eq!(row.id, m.id);
                    assert!(std::ptr::eq(row, m));
                }
                Cow::Owned(row) => {
                    owned += 1;
                    assert_eq!(i, 5000);
                    assert_eq!(row.text, crate::export::REMOTE_DELETED_NOTICE);
                    assert_eq!(row.id, m.id);
                }
            }
        }
        // One indexed membership probe per row, one bounded index build;
        // no full-vector clone is necessary for a stable retained compare.
        assert_eq!((borrowed, owned), (9999, 1));
        assert_eq!(rows[5000].text.len(), 1024);
        assert_eq!(state.dot_message_deleted_at(a.id, "visible-5000"), Some(1));
        assert_eq!(state.dot_message_deleted_at(a.id, "visible-4999"), None);
        let old = crate::export::current_transcript_row(
            &state,
            crate::export_html::TranscriptTarget::DirectAccount(a.id),
            &rows[5000],
        );
        assert_eq!(
            old,
            crate::export::current_direct_transcript_row(&index, &rows[5000])
        );
        drop(index);
        // No borrowing or matching a tombstone across profile/room/workspace.
        state.account_mut(a.id).unwrap().remote_profile = Some("other-profile".into());
        let changed = state.dot_direct_deletion_index(a.id);
        assert!(!changed.contains("visible-5000"));
        assert_eq!(state.dot_message_deleted_at(a.id, "visible-5000"), None);
    }
}
