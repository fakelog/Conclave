//! Durable identity for projected remote observations. A group row belongs to
//! the exact membership epoch and source route under which it was created.
//! Legacy rows without this evidence remain immutable; never invent an epoch.
use crate::{
    Account, Delivery, Error, Id, MemberEpoch, Message, Provider, Result, Role, Room, Snapshot,
    dot::valid_id,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
pub const MAX_PROJECTIONS: usize = 10_000;
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectionProvenance {
    pub member: Id,
    pub epoch: MemberEpoch,
    pub profile: String,
    pub remote_room: String,
    pub workspace: Option<String>,
    pub remote_id: String,
    pub source_id: Id,
}
impl ProjectionProvenance {
    pub fn new(account: &Account, epoch: MemberEpoch, source: &Message) -> Result<Self> {
        let stamp = Self {
            member: account.id,
            epoch,
            profile: account.remote_profile.clone().ok_or(Error::Conflict)?,
            remote_room: account.remote_room.clone().ok_or(Error::Conflict)?,
            workspace: account.dot_account_id.clone(),
            remote_id: source.remote_id.clone().ok_or(Error::Conflict)?,
            source_id: source.id,
        };
        if !stamp.matches(account, epoch) || !stamp.matches_source(source) {
            return Err(Error::Conflict);
        }
        stamp.validate()?;
        Ok(stamp)
    }
    pub fn matches(&self, account: &Account, epoch: MemberEpoch) -> bool {
        self.member == account.id
            && self.epoch == epoch
            && account.provider == Provider::Dot
            && account.remote_profile.as_deref() == Some(&self.profile)
            && account.remote_room.as_deref() == Some(&self.remote_room)
            && account.dot_account_id == self.workspace
    }
    pub fn matches_source(&self, source: &Message) -> bool {
        source.id == self.source_id
            && source.remote_id.as_deref() == Some(&self.remote_id)
            && source.role == Role::Assistant
            && source.delivery == Delivery::Accepted
            && source.member.is_none()
    }
    fn validate(&self) -> Result<()> {
        if self.member.is_nil()
            || self.source_id.is_nil()
            || self.epoch.id.is_nil()
            || self.epoch.joined_at_ms == 0
            || !valid_id(&self.profile)
            || !valid_id(&self.remote_room)
            || !valid_id(&self.remote_id)
            || self.workspace.as_deref().is_some_and(|w| !valid_id(w))
        {
            return Err(Error::Conflict);
        }
        Ok(())
    }
}

/// Structure-only validation independent of source history. Historical
/// records survive member removal/rejoin, without assigning them to a new
/// epoch. Current and prior epochs may use equal remote IDs legitimately.
pub(crate) fn validate_room(room: &Room, known: &BTreeSet<Id>) -> Result<()> {
    if room.projection_provenance.len() > MAX_PROJECTIONS
        || room.projection_provenance.len() > room.messages.len()
    {
        return Err(Error::Limit);
    }
    let rows: BTreeMap<_, _> = room.messages.iter().map(|m| (m.id, m)).collect();
    let mut epochs = BTreeMap::new();
    let mut remote_keys = BTreeSet::new();
    let mut source_keys = BTreeSet::new();
    for (row_id, stamp) in &room.projection_provenance {
        stamp.validate()?;
        let row = rows.get(row_id).ok_or(Error::Conflict)?;
        let route = (
            stamp.member,
            stamp.epoch.joined_at_ms,
            stamp.profile.as_str(),
            stamp.remote_room.as_str(),
            stamp.workspace.as_deref(),
        );
        if !known.contains(&stamp.member)
            || row_id.is_nil()
            || *row_id == stamp.source_id
            || row.role != Role::Assistant
            || row.delivery != Delivery::Accepted
            || row.member != Some(stamp.member)
            || row.remote_id.as_deref() != Some(&stamp.remote_id)
            || row.final_deliverable
            || row.image.is_some()
            || row.dot_file_upload.is_some()
            || row.dot_image_approval.is_some()
            || row.dot_reply_send.is_some()
            || epochs
                .insert(stamp.epoch.id, route)
                .is_some_and(|old| old != route)
            || room
                .member_epochs
                .values()
                .any(|current| current.id == stamp.epoch.id && *current != stamp.epoch)
            || room
                .member_epochs
                .iter()
                .any(|(member, current)| current.id == stamp.epoch.id && *member != stamp.member)
            || !remote_keys.insert((stamp.epoch.id, stamp.remote_id.as_str()))
            || !source_keys.insert((stamp.epoch.id, stamp.source_id))
        {
            return Err(Error::Conflict);
        }
    }
    Ok(())
}

/// Current continuous membership must resolve its exact canonical source
/// row. Prior epochs deliberately need no currently selected account route
/// or current source transcript: leave/rejoin/profile switching is allowed.
pub(crate) fn validate_for_snapshot(room: &Room, state: &Snapshot) -> Result<()> {
    validate_sources(room, state, false)
}

/// At durable Store boundaries the source and visible current projection
/// must agree, not just have matching identifiers. The internal history
/// merge temporarily changes canonical source before updating its group
/// row; it intentionally uses the identity-only snapshot validation above.
/// Historical and legacy frozen rows need no current source/content match.
pub(crate) fn validate_persisted_contents(state: &Snapshot) -> Result<()> {
    for room in &state.rooms {
        validate_sources(room, state, true)?;
    }
    Ok(())
}
fn validate_sources(room: &Room, state: &Snapshot, strict: bool) -> Result<()> {
    let projected: BTreeMap<_, _> = if strict {
        room.messages.iter().map(|m| (m.id, m)).collect()
    } else {
        BTreeMap::new()
    };
    // One canonical remote index per current member; avoid re-scanning the
    // same 10k-message transcript for every projected row on each save.
    let mut canonical: BTreeMap<Id, BTreeMap<&str, &Message>> = BTreeMap::new();
    for (row_id, stamp) in &room.projection_provenance {
        let account = state.account(stamp.member)?;
        if account.provider != Provider::Dot {
            return Err(Error::Conflict);
        }
        if room.member_epochs.get(&stamp.member) == Some(&stamp.epoch) {
            if !stamp.matches(account, stamp.epoch) {
                return Err(Error::Conflict);
            }
            if let std::collections::btree_map::Entry::Vacant(entry) = canonical.entry(stamp.member)
            {
                let mut rows = BTreeMap::new();
                for message in state.messages(stamp.member) {
                    if let Some(remote) = message.remote_id.as_deref()
                        && rows.insert(remote, message).is_some()
                    {
                        return Err(Error::Conflict);
                    }
                }
                entry.insert(rows);
            }
            let source = canonical
                .get(&stamp.member)
                .and_then(|rows| rows.get(stamp.remote_id.as_str()))
                .ok_or(Error::Conflict)?;
            if !stamp.matches_source(source) {
                return Err(Error::Conflict);
            }
            if strict {
                let row = projected.get(row_id).ok_or(Error::Conflict)?;
                // Identity/role/delivery/attachment-kind constraints were
                // validated by Room::validate; compare the mutable display
                // payload against the exact canonical source without copying.
                if row.text != source.text
                    || row.created_at_ms != source.created_at_ms
                    || row.dot_attachments != source.dot_attachments
                {
                    return Err(Error::Conflict);
                }
            }
        }
    }
    Ok(())
}
