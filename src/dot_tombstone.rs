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
impl Snapshot {
    /// Current exact Dot route deletion marker. Absence does NOT certify
    /// the remote message exists; retained local history is not erased.
    pub fn dot_message_deleted_at(&self, account: Id, remote: &str) -> Option<u64> {
        let scope = Scope::capture(self.account(account).ok()?).ok()?;
        self.dot_tombstones.lookup(&scope, remote)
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
