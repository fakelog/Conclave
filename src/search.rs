//! Local-only transcript search. Adapted from BotArk conversationSearch.ts (MIT).
//! No credentials, external requests, or implicit remote session switching.
use crate::{Error, Id, Message, Result, Role, Snapshot};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};

const MAX_QUERY: usize = 256;
const MAX_RESULTS: usize = 100;
const MAX_SCAN: usize = 64 * 1024 * 1024;
const SNIPPET: usize = 160;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "id")]
pub enum Source {
    Account(Id),
    Room(Id),
    Archived(String),
}
#[derive(Debug, Clone, Serialize)]
pub struct Hit {
    pub source: Source,
    pub message: Id,
    pub title: String,
    pub sender: String,
    pub timestamp: u64,
    pub snippet: String,
    #[serde(skip)]
    pub jump: Option<JumpKey>,
}
/// Local-only reveal identity. Excluded from the serialized search result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JumpKey {
    source: Source,
    message: Id,
    route: [u8; 32],
    revision: [u8; 32],
}
fn digest(value: &impl Serialize) -> Option<[u8; 32]> {
    let bytes = serde_json::to_vec(value).ok()?;
    ring::digest::digest(&ring::digest::SHA256, &bytes)
        .as_ref()
        .try_into()
        .ok()
}
fn jump_route(snapshot: &Snapshot, source: &Source) -> Option<[u8; 32]> {
    use crate::active_route::RouteUse;
    match *source {
        Source::Account(id) => {
            let account = snapshot
                .active_account(id, RouteUse::Direct)
                .ok()?
                .account();
            // Account serialization already includes the selected local session;
            // bind it explicitly as well to document the exact current conversation.
            digest(&(
                account,
                account.local_session,
                snapshot.account_lifecycle_revision(id).ok()?,
            ))
        }
        Source::Room(id) => {
            let mut rooms = snapshot.rooms.iter().filter(|r| r.id == id);
            let room = rooms.next()?;
            if rooms.next().is_some() {
                return None;
            }
            let members = room
                .members
                .iter()
                .map(|member| {
                    let account = snapshot
                        .active_account(*member, RouteUse::Group(id))
                        .ok()?
                        .account();
                    Some((
                        account,
                        room.member_epoch(*member).ok()?,
                        snapshot.account_lifecycle_revision(*member).ok()?,
                    ))
                })
                .collect::<Option<Vec<_>>>()?;
            digest(&(id, &room.name, room.mode, &members))
        }
        Source::Archived(_) => None,
    }
}
impl JumpKey {
    /// Capture the same exact local reveal identity for an already selected
    /// source (e.g. an artifact), without rerunning a text search.
    pub fn capture(snapshot: &Snapshot, source: Source, message: Id) -> Option<Self> {
        let route = jump_route(snapshot, &source)?;
        let messages = match source {
            Source::Account(id) => snapshot.messages(id),
            Source::Room(id) => &snapshot.rooms.iter().find(|r| r.id == id)?.messages,
            Source::Archived(_) => return None,
        };
        let mut rows = messages.iter().filter(|m| m.id == message);
        let row = rows.next()?;
        if rows.next().is_some() || deleted(snapshot, &source, row) {
            return None;
        }
        Some(Self {
            source,
            message,
            route,
            revision: digest(row)?,
        })
    }
    pub fn source(&self) -> &Source {
        &self.source
    }
    pub fn message(&self) -> Id {
        self.message
    }
    pub fn current(&self, snapshot: &Snapshot) -> bool {
        if jump_route(snapshot, &self.source) != Some(self.route) {
            return false;
        }
        let messages = match self.source {
            Source::Account(id) => snapshot.messages(id),
            Source::Room(id) => match snapshot.rooms.iter().find(|r| r.id == id) {
                Some(r) => &r.messages,
                None => return false,
            },
            Source::Archived(_) => return false,
        };
        let mut rows = messages.iter().filter(|m| m.id == self.message);
        rows.next().is_some_and(|m| {
            rows.next().is_none()
                && !deleted(snapshot, &self.source, m)
                && digest(m) == Some(self.revision)
        })
    }
    /// Ephemeral display-only validation aligned to the supplied results.
    /// None, stale, missing or duplicate rows are always false. No route
    /// or row index survives this call; actions must still call current().
    pub fn current_batch(snapshot: &Snapshot, keys: &[Option<&Self>]) -> Vec<bool> {
        enum Row<'a> {
            Missing,
            Unique(&'a Message),
            Duplicate,
        }
        let mut by_source = BTreeMap::<&Source, Vec<(usize, &Self)>>::new();
        for (index, key) in keys
            .iter()
            .enumerate()
            .filter_map(|(i, key)| key.map(|k| (i, k)))
        {
            by_source.entry(&key.source).or_default().push((index, key));
        }
        let mut current = vec![false; keys.len()];
        for (source, entries) in by_source {
            if let [(index, key)] = entries.as_slice() {
                current[*index] = key.current(snapshot);
                continue;
            }
            let Some(route) = jump_route(snapshot, source) else {
                continue;
            };
            let messages = match *source {
                Source::Account(id) => snapshot.messages(id),
                Source::Room(id) => match snapshot.rooms.iter().find(|r| r.id == id) {
                    Some(r) => &r.messages,
                    None => continue,
                },
                Source::Archived(_) => continue,
            };
            // Index only UUIDs requested for this exact current source,
            // not every transcript row. Record duplicate IDs before any
            // deletion/digest check, just like the singleton predicate.
            let mut rows = HashMap::with_capacity(entries.len());
            for (_, key) in &entries {
                if key.route == route {
                    rows.insert(key.message, Row::Missing);
                }
            }
            if rows.is_empty() {
                continue;
            }
            for message in messages {
                if let Some(row) = rows.get_mut(&message.id) {
                    *row = match row {
                        Row::Missing => Row::Unique(message),
                        _ => Row::Duplicate,
                    };
                }
            }
            for (index, key) in entries {
                if key.route != route {
                    continue;
                }
                if let Some(Row::Unique(message)) = rows.get(&key.message) {
                    current[index] = !deleted(snapshot, source, message)
                        && digest(*message) == Some(key.revision);
                }
            }
        }
        current
    }
}
#[derive(Debug, Default, Clone, Serialize)]
pub struct Results {
    pub hits: Vec<Hit>,
    pub total: usize,
    pub scan_limited: bool,
}

fn lower(s: &str) -> String {
    s.chars().flat_map(char::to_lowercase).collect()
}
fn snippet(text: &str, needle: &str) -> String {
    // Map folded-string match offset back to original characters, including
    // expansions such as U+0130. Never slice an original UTF-8 string at a
    // folded byte offset.
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let folded = lower(&flat);
    let match_at = folded.find(needle).unwrap_or(0);
    let mut folded_bytes = 0;
    let mut match_char: usize = 0;
    for c in flat.chars() {
        let len = c.to_lowercase().map(char::len_utf8).sum::<usize>();
        if folded_bytes + len > match_at {
            break;
        }
        folded_bytes += len;
        match_char += 1;
    }
    let count = flat.chars().count();
    let start = match_char
        .saturating_sub(SNIPPET / 4)
        .min(count.saturating_sub(SNIPPET - 2));
    let body: String = flat.chars().skip(start).take(SNIPPET - 2).collect();
    format!(
        "{}{}{}",
        if start > 0 { "…" } else { "" },
        body,
        if start + SNIPPET - 2 < count {
            "…"
        } else {
            ""
        }
    )
}

fn deleted(snapshot: &Snapshot, source: &Source, m: &Message) -> bool {
    let target = match source {
        Source::Account(id) => crate::export_html::TranscriptTarget::DirectAccount(*id),
        Source::Room(id) => crate::export_html::TranscriptTarget::Group(*id),
        Source::Archived(_) => return false,
    };
    crate::export::is_remote_deleted(snapshot, target, m)
}
pub fn resolve<'a>(snapshot: &'a Snapshot, source: &Source, message: Id) -> Option<&'a Message> {
    let messages = match source {
        Source::Account(id) => &snapshot.conversations.get(id)?.messages,
        Source::Room(id) => &snapshot.rooms.iter().find(|r| r.id == *id)?.messages,
        Source::Archived(key) => &snapshot.saved_sessions.get(key)?.messages,
    };
    messages
        .iter()
        .find(|m| m.id == message && !deleted(snapshot, source, m))
}
// Short sources retain the exact singleton predicate: building a full
// index for just one/few remote rows costs more than direct lookup.
// The cutoffs are conservative measured controls (not a global cache).
enum SearchDeletion<'a> {
    Legacy,
    None,
    Direct(crate::dot_tombstone::DirectDeletionIndex<'a>),
    Group(std::collections::BTreeSet<Id>),
}

impl<'a> SearchDeletion<'a> {
    fn new(snapshot: &'a Snapshot, source: &Source, messages: &[Message]) -> Self {
        if messages.is_empty() || snapshot.dot_tombstones.is_empty() {
            return Self::None;
        }
        match *source {
            Source::Account(id) => {
                match messages
                    .iter()
                    .filter(|m| m.remote_id.is_some())
                    .take(10)
                    .count()
                {
                    0 => Self::None,
                    10 => Self::Direct(snapshot.dot_direct_deletion_index(id)),
                    _ => Self::Legacy,
                }
            }
            Source::Room(id) => {
                // Use the same first matching room as the old deletion
                // predicate, including malformed duplicate room IDs.
                match snapshot.rooms.iter().find(|r| r.id == id) {
                    Some(room) if room.projection_provenance.is_empty() => Self::None,
                    Some(room)
                        if messages.len() >= 100 && room.projection_provenance.len() >= 100 =>
                    {
                        Self::Group(snapshot.dot_group_deleted_rows(id))
                    }
                    Some(_) => Self::Legacy,
                    None => Self::None,
                }
            }
            Source::Archived(_) => Self::None,
        }
    }

    fn contains(&self, snapshot: &Snapshot, source: &Source, message: &Message) -> bool {
        match self {
            Self::Legacy => deleted(snapshot, source, message),
            Self::None => false,
            Self::Direct(index) => message
                .remote_id
                .as_deref()
                .is_some_and(|remote| index.contains(remote)),
            Self::Group(rows) => rows.contains(&message.id),
        }
    }
}

/// Per-conversation Find: visible public text only, including a classified
/// final's displayed body rather than protocol prefix. Retained private
/// history and remotely deleted rows never participate.
pub fn group_find_hits(data: &Snapshot, room: Id, query: &str) -> Vec<Id> {
    let wanted = query.trim().to_lowercase();
    if wanted.is_empty() || wanted.len() > 4096 {
        return Vec::new();
    }
    let Some(r) = data.rooms.iter().find(|r| r.id == room) else {
        return Vec::new();
    };
    // Match the same first-room provenance as the singleton lookup.
    // On short histories a full global marker index is more expensive;
    // long populated projections reuse the exact ephemeral index.
    let has_deletions = !data.dot_tombstones.is_empty() && !r.projection_provenance.is_empty();
    let deleted =
        (has_deletions && r.messages.len() >= 100 && r.projection_provenance.len() >= 100)
            .then(|| data.dot_group_deleted_rows(room));
    let mut stamp = 0;
    let mut hits = Vec::new();
    for m in &r.messages {
        if m.created_at_ms != 0 {
            stamp = m.created_at_ms;
        }
        let undeleted = !has_deletions
            || deleted.as_ref().map_or_else(
                || data.dot_group_message_deleted_at(room, m.id).is_none(),
                |rows| !rows.contains(&m.id),
            );
        if undeleted
            && crate::artifact_gallery::group_reply_text(m)
                .to_lowercase()
                .contains(&wanted)
        {
            hits.push((stamp, m.id));
        }
    }
    // BotArk uses stable timestamp order, preserving transcript order for ties.
    hits.sort_by_key(|(stamp, _)| *stamp);
    hits.into_iter().map(|(_, id)| id).collect()
}

pub fn search(snapshot: &Snapshot, query: &str, limit: usize) -> Result<Results> {
    let trimmed = query.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > MAX_QUERY
        || limit == 0
        || limit > MAX_RESULTS
    {
        return Err(Error::Invalid("search query or result limit"));
    }
    let needle = lower(trimmed);
    let flat_needle = lower(&trimmed.split_whitespace().collect::<Vec<_>>().join(" "));
    let names: BTreeMap<_, _> = snapshot
        .accounts
        .iter()
        .map(|a| (a.id, a.name.as_str()))
        .collect();
    let mut top = BTreeMap::new();
    let mut bytes = 0usize;
    let mut total = 0usize;
    let mut scan_limited = false;
    let mut visit = |source: Source, title: &str, messages: &[Message]| {
        // A route digest is only needed for a hit admitted to the bounded
        // top set. Cache even None for this immutable source visit.
        let mut route = None;
        let deletion = SearchDeletion::new(snapshot, &source, messages);
        for m in messages {
            if deletion.contains(snapshot, &source, m) {
                continue;
            }
            bytes = bytes.saturating_add(m.text.len() + 64);
            if bytes > MAX_SCAN {
                scan_limited = true;
                break;
            }
            let sender = match m.role {
                Role::User => "You",
                Role::System => "System",
                Role::Assistant => m
                    .member
                    .and_then(|id| names.get(&id).copied())
                    .unwrap_or("Assistant"),
            };
            if !lower(&m.text).contains(&needle)
                && !lower(sender).contains(&needle)
                && !lower(title).contains(&needle)
            {
                continue;
            }
            total += 1;
            let key = (m.created_at_ms, source.clone(), m.id);
            if top.len() >= limit
                && top
                    .first_key_value()
                    .is_some_and(|(lowest, _)| *lowest >= key)
            {
                continue;
            }
            let hit = Hit {
                source: source.clone(),
                message: m.id,
                title: title.into(),
                sender: sender.into(),
                timestamp: m.created_at_ms,
                snippet: snippet(&m.text, &flat_needle),
                jump: (*route.get_or_insert_with(|| jump_route(snapshot, &source))).and_then(
                    |route| {
                        Some(JumpKey {
                            source: source.clone(),
                            message: m.id,
                            route,
                            revision: digest(m)?,
                        })
                    },
                ),
            };
            top.insert(key, hit);
            if top.len() > limit {
                top.pop_first();
            }
        }
    };
    for (id, c) in &snapshot.conversations {
        let name = names.get(id).copied().unwrap_or("Account");
        let title = snapshot
            .local_title(*id)
            .map_or_else(|_| name.to_owned(), |chat| format!("{name} • {chat}"));
        visit(Source::Account(*id), &title, &c.messages);
    }
    for r in &snapshot.rooms {
        visit(Source::Room(r.id), &r.name, &r.messages);
    }
    for (key, c) in &snapshot.saved_sessions {
        let name = names.get(&c.account).copied().unwrap_or("Account");
        let chat = if *key == crate::sessions::key(c.account, None) {
            "Default chat"
        } else {
            snapshot
                .local_sessions
                .iter()
                .find(|r| {
                    r.account == c.account && crate::sessions::key(c.account, Some(r.id)) == *key
                })
                .map_or("archived session", |r| r.title.as_str())
        };
        let title = format!("{name} • {chat}");
        visit(Source::Archived(key.clone()), &title, &c.messages);
    }
    Ok(Results {
        hits: top.into_values().rev().collect(),
        total,
        scan_limited,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Account, Conversation, Delivery, Provider, Room, RoomMode};
    #[test]
    fn jump_keys_only_current_exact_public_or_direct() {
        use crate::{
            Credentials, Store,
            account_lifecycle::{LifecycleReview, LifecycleState},
        };
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut state = Snapshot::default();
        let mut direct =
            Account::new("direct", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        direct.remote_profile = Some("test-profile".into());
        direct.remote_room = Some("test-room".into());
        let member =
            Account::new("member", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        let saved = Account::new(
            "saved",
            Provider::OpenAiCompatible,
            Provider::OpenAiCompatible.default_url(),
            "test",
        )
        .unwrap();
        let (d, m, a) = (direct.id, member.id, saved.id);
        for account in [direct.clone(), member, saved] {
            state.add_account(account).unwrap();
        }
        let make = |text: &str| {
            Message::new(Role::Assistant, text.into(), None, Delivery::Accepted).unwrap()
        };
        let mut row = make("needle direct");
        row.remote_id = Some("remote-row".into());
        let direct_row = state.append(d, row.clone()).unwrap();
        let private = state.append(m, make("needle retained private")).unwrap();
        let saved_row = state.append(a, make("needle saved")).unwrap();
        state.create_local_session(a, "Other").unwrap();
        let group = state
            .create_owned_room("group", vec![m], RoomMode::Manual)
            .unwrap();
        let public =
            Message::new(Role::User, "needle public".into(), None, Delivery::Accepted).unwrap();
        let public_id = public.id;
        state.rooms[0].messages.push(public);
        store.save(&state).unwrap();
        let hits = search(&state, "needle", 100).unwrap();
        let hit = |id| hits.hits.iter().find(|h| h.message == id).unwrap();
        let direct_key = hit(direct_row).jump.as_ref().unwrap();
        let public_key = hit(public_id).jump.as_ref().unwrap();
        assert!(direct_key.current(&state) && public_key.current(&state));
        assert_eq!(
            JumpKey::capture(&state, Source::Account(d), direct_row).as_ref(),
            Some(direct_key)
        );
        assert_eq!(
            JumpKey::capture(&state, Source::Room(group), public_id).as_ref(),
            Some(public_key)
        );
        assert!(JumpKey::capture(&state, Source::Account(m), private).is_none());
        assert!(JumpKey::capture(&state, Source::Room(group), private).is_none());
        assert!(hit(private).jump.is_none() && hit(saved_row).jump.is_none());
        assert!(
            !serde_json::to_string(hit(direct_row))
                .unwrap()
                .contains("jump")
        );
        let mut changed = state.clone();
        changed.conversations.get_mut(&d).unwrap().messages[0]
            .text
            .push_str(" changed");
        assert!(!direct_key.current(&changed));
        changed = state.clone();
        let tombstone = crate::dot_tombstone::RemoteTombstone::from_wire(
            &direct,
            &serde_json::json!({
                "room_id":"test-room","id":"remote-row","deleted_at":"2026-01-01T00:00:00Z"
            }),
        )
        .unwrap()
        .unwrap();
        changed.dot_tombstones.insert(&direct, tombstone).unwrap();
        assert!(!direct_key.current(&changed));
        assert!(JumpKey::capture(&changed, Source::Account(d), direct_row).is_none());
        changed = state.clone();
        changed.add_owned_member(group, d).unwrap();
        assert!(!direct_key.current(&changed) && !public_key.current(&changed));
        let credentials = Credentials::default();
        let protected = std::collections::BTreeSet::new();
        let review = LifecycleReview::prepare(
            &state,
            &credentials,
            d,
            LifecycleState::Archived,
            &protected,
        )
        .unwrap();
        let approval = review.id();
        store
            .confirm_account_lifecycle(&mut state, &credentials, review, approval, &protected)
            .unwrap();
        assert!(!direct_key.current(&state));
        assert!(
            search(&state, "needle", 100)
                .unwrap()
                .hits
                .iter()
                .find(|h| h.message == direct_row)
                .unwrap()
                .jump
                .is_none()
        );
        let review =
            LifecycleReview::prepare(&state, &credentials, d, LifecycleState::Active, &protected)
                .unwrap();
        let approval = review.id();
        store
            .confirm_account_lifecycle(&mut state, &credentials, review, approval, &protected)
            .unwrap();
        assert!(!direct_key.current(&state));
        assert_eq!(
            JumpKey::current_batch(
                &state,
                &[Some(direct_key), Some(public_key), Some(direct_key), None]
            ),
            vec![false, public_key.current(&state), false, false]
        );
    }
    #[test]
    fn jump_key_never_rebinds_same_uuid_in_another_local_session() {
        let mut state = Snapshot::default();
        let a = Account::new(
            "local",
            Provider::OpenAiCompatible,
            Provider::OpenAiCompatible.default_url(),
            "test",
        )
        .unwrap();
        let id = a.id;
        state.add_account(a).unwrap();
        let row = Message::new(
            Role::Assistant,
            "needle current".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        state.append(id, row.clone()).unwrap();
        let key = search(&state, "needle", 100).unwrap().hits[0]
            .jump
            .clone()
            .unwrap();
        assert!(key.current(&state));
        assert_eq!(
            JumpKey::current_batch(&state, &[Some(&key), None, Some(&key)]),
            vec![true, false, true]
        );
        state.create_local_session(id, "New").unwrap();
        state.append(id, row).unwrap();
        assert!(!key.current(&state));
        assert_eq!(
            JumpKey::current_batch(&state, &[Some(&key), None, Some(&key)]),
            vec![false, false, false]
        );
    }
    #[test]
    fn local_search_scopes_orders_limits_and_resolves() {
        let mut state = Snapshot::default();
        let a = Account::new(
            "Agent Alpha",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let aid = a.id;
        state.add_account(a).unwrap();
        let mut first = Message::new(
            Role::Assistant,
            "old красный".into(),
            Some(aid),
            Delivery::Accepted,
        )
        .unwrap();
        first.created_at_ms = 1;
        state.append(aid, first.clone()).unwrap();
        let mut r = Room::new("Room", vec![aid], RoomMode::Manual).unwrap();
        let mut second =
            Message::new(Role::User, "new КРАСНЫЙ".into(), None, Delivery::Accepted).unwrap();
        second.created_at_ms = 3;
        r.messages.push(second.clone());
        state.rooms.push(r);
        let mut archived = first.clone();
        archived.id = Id::new_v4();
        archived.created_at_ms = 2;
        state.saved_sessions.insert(
            format!("{aid}:local"),
            Conversation {
                account: aid,
                messages: vec![archived.clone()],
            },
        );
        let result = search(&state, "  Красный  ", 2).unwrap();
        assert_eq!(result.total, 3);
        assert_eq!(result.hits.len(), 2);
        assert_eq!(result.hits[0].message, second.id);
        assert_eq!(result.hits[1].message, archived.id);
        for hit in &result.hits {
            assert_eq!(
                resolve(&state, &hit.source, hit.message).unwrap().id,
                hit.message
            );
        }
        assert!(resolve(&state, &Source::Account(aid), archived.id).is_none());
        assert!(search(&state, "", 50).is_err());
        assert!(search(&state, "x", 101).is_err());
        assert_eq!(search(&state, "agent alpha", 100).unwrap().total, 2);
    }
    #[test]
    fn snippets_preserve_unicode_and_match_context() {
        let input = format!("{} İSTANBUL {}", "🍏".repeat(400), "界".repeat(400));
        let got = snippet(&input, &lower("İSTANBUL"));
        assert!(got.contains("İSTANBUL"));
        assert!(got.starts_with('…') && got.ends_with('…'));
        assert!(got.chars().count() <= SNIPPET);
    }
    // Include key preparation (cloning only the exact current keys), as
    // the sidebar render does after the aligned display mask.
    fn current_bulk_fixture(snapshot: &Snapshot, keys: &[&JumpKey]) -> Vec<Option<JumpKey>> {
        let keys = keys.iter().copied().map(Some).collect::<Vec<_>>();
        let current = JumpKey::current_batch(snapshot, &keys);
        keys.into_iter()
            .zip(current)
            .map(|(key, valid)| if valid { key.cloned() } else { None })
            .collect()
    }
    fn current_single_fixture(snapshot: &Snapshot, keys: &[&JumpKey]) -> Vec<Option<JumpKey>> {
        keys.iter()
            .map(|key| key.current(snapshot).then(|| (*key).clone()))
            .collect()
    }
    fn jump_perf_fixture(
        direct: usize,
        groups: usize,
        members: usize,
        rows: usize,
        hits: usize,
    ) -> Snapshot {
        let mut s = Snapshot::default();
        let mut account_ids = Vec::new();
        for i in 0..direct + groups * members {
            let mut a = Account::new(
                &format!("Synthetic {i}"),
                Provider::Dot,
                Provider::Dot.default_url(),
                "",
            )
            .unwrap();
            a.remote_profile = Some(format!("profile-{i}"));
            a.remote_room = Some(format!("room-{i}"));
            account_ids.push(a.id);
            s.add_account(a).unwrap();
        }
        let mk = |source: usize, role: Role| {
            (0..rows)
                .map(|i| {
                    let text = if i % (rows / hits) == 0 && i / (rows / hits) < hits {
                        format!("needle row {i} in source {source}")
                    } else {
                        format!("ordinary row {i} in source {source}")
                    };
                    let mut m = Message::new(role, text, None, Delivery::Accepted).unwrap();
                    m.created_at_ms = (i * (direct + groups) + source + 1) as u64;
                    m
                })
                .collect::<Vec<_>>()
        };
        for (i, id) in account_ids.iter().take(direct).copied().enumerate() {
            s.conversations.insert(
                id,
                Conversation {
                    account: id,
                    messages: mk(i, Role::Assistant),
                },
            );
        }
        for g in 0..groups {
            let start = direct + g * members;
            s.create_owned_room(
                &format!("Public group {g}"),
                account_ids[start..start + members].to_vec(),
                RoomMode::Manual,
            )
            .unwrap();
            s.rooms.last_mut().unwrap().messages = mk(direct + g, Role::User);
        }
        s.validate().unwrap();
        s
    }
    #[test]
    fn jump_batch_matches_singleton_stale_deleted_and_duplicates() {
        let mut state = jump_perf_fixture(3, 2, 4, 100, 10);
        let account = state.accounts[0].id;
        let direct_id = state.conversations.get_mut(&account).unwrap().messages[0].id;
        state.conversations.get_mut(&account).unwrap().messages[0].remote_id =
            Some("fixture-direct-deleted".into());
        // Actual durable provenance for one public assistant observation,
        // so group tombstones use the exact source route, not a guessed ID.
        let group = state.rooms[0].id;
        let member = state.rooms[0].members[0];
        let author = state.account(member).unwrap().clone();
        let epoch = state.rooms[0].member_epoch(member).unwrap();
        let mut canonical = Message::new(
            Role::Assistant,
            "needle projected".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        canonical.remote_id = Some("fixture-public-deleted".into());
        state.append(member, canonical.clone()).unwrap();
        let mut public = Message::new(
            Role::Assistant,
            canonical.text.clone(),
            Some(member),
            Delivery::Accepted,
        )
        .unwrap();
        public.remote_id = canonical.remote_id.clone();
        public.created_at_ms = canonical.created_at_ms;
        let public_id = public.id;
        let stamp =
            crate::room_projected_provenance::ProjectionProvenance::new(&author, epoch, &canonical)
                .unwrap();
        state.rooms[0].messages[0] = public;
        state.rooms[0]
            .projection_provenance
            .insert(public_id, stamp);
        state.validate().unwrap();
        let results = search(&state, "needle", 100).unwrap();
        let keys = results
            .hits
            .iter()
            .filter_map(|h| h.jump.as_ref())
            .collect::<Vec<_>>();
        assert_eq!(keys.len(), 50);
        let direct = keys.iter().find(|k| k.message == direct_id).unwrap();
        let public = keys.iter().find(|k| k.message == public_id).unwrap();
        assert_eq!(direct.source, Source::Account(account));
        assert_eq!(public.source, Source::Room(group));
        let mut wrong_route = (*direct).clone();
        wrong_route.route[0] ^= 1;
        let mut wrong_row = (*public).clone();
        wrong_row.revision[0] ^= 1;
        let mut archived = (*direct).clone();
        archived.source = Source::Archived("non-current".into());
        // Preserve alignment including no-jump rows, repeated requests
        // for a UUID, and contradictory revisions on the same UUID.
        let aligned = results
            .hits
            .iter()
            .map(|h| h.jump.as_ref())
            .chain([
                None,
                Some(*direct),
                Some(*public),
                Some(&wrong_route),
                Some(&wrong_row),
                Some(&archived),
            ])
            .collect::<Vec<_>>();
        let compare = |s: &Snapshot| {
            let expected = aligned
                .iter()
                .map(|key| key.is_some_and(|k| k.current(s)))
                .collect::<Vec<_>>();
            assert_eq!(JumpKey::current_batch(s, &aligned), expected);
        };
        compare(&state);
        assert_eq!(
            current_single_fixture(&state, &keys),
            current_bulk_fixture(&state, &keys)
        );
        for mutation in 0..8 {
            let mut changed = state.clone();
            match mutation {
                0 => changed
                    .conversations
                    .get_mut(&account)
                    .unwrap()
                    .messages
                    .iter_mut()
                    .find(|m| m.id == direct_id)
                    .unwrap()
                    .text
                    .push_str(" changed"),
                1 => {
                    let rows = &mut changed.conversations.get_mut(&account).unwrap().messages;
                    let row = rows.iter().find(|m| m.id == direct_id).unwrap().clone();
                    rows.push(row);
                }
                2 => {
                    let rows = &mut changed
                        .rooms
                        .iter_mut()
                        .find(|r| r.id == group)
                        .unwrap()
                        .messages;
                    let row = rows.iter().find(|m| m.id == public_id).unwrap().clone();
                    rows.push(row);
                }
                3 => changed.add_owned_member(group, account).unwrap(),
                4 => changed
                    .rooms
                    .iter_mut()
                    .find(|r| r.id == group)
                    .unwrap()
                    .name
                    .push_str(" changed"),
                5 => {
                    changed
                        .conversations
                        .get_mut(&account)
                        .unwrap()
                        .messages
                        .retain(|m| m.id != direct_id);
                }
                6 | 7 => {
                    let (who, remote) = if mutation == 6 {
                        (account, "fixture-direct-deleted")
                    } else {
                        (member, "fixture-public-deleted")
                    };
                    let author = changed.account(who).unwrap().clone();
                    let tombstone=crate::dot_tombstone::RemoteTombstone::from_wire(&author,&serde_json::json!({
                        "room_id":author.remote_room.as_deref().unwrap(),"id":remote,"deleted_at":"2026-01-01T00:00:00Z"
                    })).unwrap().unwrap();
                    changed.dot_tombstones.insert(&author, tombstone).unwrap();
                    assert!(!if mutation == 6 {
                        direct.current(&changed)
                    } else {
                        public.current(&changed)
                    });
                }
                _ => unreachable!(),
            }
            compare(&changed);
            assert_eq!(
                current_single_fixture(&changed, &keys),
                current_bulk_fixture(&changed, &keys),
                "mutation {mutation}"
            );
        }
        assert!(JumpKey::current_batch(&state, &[]).is_empty());
        assert_eq!(JumpKey::current_batch(&state, &[None]), vec![false]);
    }
    #[test]
    #[ignore = "paired synthetic benchmark; run explicitly"]
    fn benchmark_jump_current_batch() {
        use std::{hint::black_box, time::Instant};
        // 100 hits from a 10k-row direct source or a 32-member group;
        // 100 hits from 16 direct/4 8-member public sources; small singleton control.
        for (name, direct, groups, members, rows, hits, repeats) in [
            ("direct10k", 1, 0, 0, 10000, 100, 3),
            ("group10k32", 0, 1, 32, 10000, 100, 3),
            ("mixed20x1k", 16, 4, 8, 1000, 5, 3),
            ("singleton20", 16, 4, 8, 20, 1, 16),
            ("small10", 1, 0, 0, 100, 10, 16),
        ] {
            let state = jump_perf_fixture(direct, groups, members, rows, hits);
            let results = search(&state, "needle", 100).unwrap();
            let keys = results
                .hits
                .iter()
                .filter_map(|h| h.jump.as_ref())
                .collect::<Vec<_>>();
            assert_eq!(keys.len(), (direct + groups) * hits);
            assert!(keys.iter().all(|key| key.current(&state)));
            assert_eq!(
                current_single_fixture(&state, &keys),
                current_bulk_fixture(&state, &keys)
            );
            for _ in 0..2 {
                black_box(current_single_fixture(&state, &keys));
                black_box(current_bulk_fixture(&state, &keys));
            }
            let mut single = Vec::new();
            let mut bulk = Vec::new();
            for i in 0..9 {
                for optimized in [i % 2 == 1, i % 2 == 0] {
                    let start = Instant::now();
                    for _ in 0..repeats {
                        if optimized {
                            black_box(current_bulk_fixture(black_box(&state), black_box(&keys)));
                        } else {
                            black_box(current_single_fixture(black_box(&state), black_box(&keys)));
                        }
                    }
                    let ms = start.elapsed().as_secs_f64() * 1000.0 / repeats as f64;
                    if optimized {
                        bulk.push(ms)
                    } else {
                        single.push(ms)
                    }
                }
            }
            single.sort_by(f64::total_cmp);
            bulk.sort_by(f64::total_cmp);
            eprintln!(
                "{name} hits={} rows/source={rows} samples={single:?} bulk={bulk:?} median_ms {:.4} / {:.4} ({:.2}x)",
                keys.len(),
                single[4],
                bulk[4],
                single[4] / bulk[4]
            );
        }
    }

    fn search_legacy(snapshot: &Snapshot, query: &str, limit: usize) -> Result<Results> {
        let trimmed = query.trim();
        if trimmed.is_empty()
            || trimmed.chars().count() > MAX_QUERY
            || limit == 0
            || limit > MAX_RESULTS
        {
            return Err(Error::Invalid("search query or result limit"));
        }
        let needle = lower(trimmed);
        let flat_needle = lower(&trimmed.split_whitespace().collect::<Vec<_>>().join(" "));
        let names: BTreeMap<_, _> = snapshot
            .accounts
            .iter()
            .map(|a| (a.id, a.name.as_str()))
            .collect();
        let mut top = BTreeMap::new();
        let mut bytes = 0usize;
        let mut total = 0usize;
        let mut scan_limited = false;
        let mut visit = |source: Source, title: &str, messages: &[Message]| {
            let route = jump_route(snapshot, &source);
            for m in messages {
                if deleted(snapshot, &source, m) {
                    continue;
                }
                bytes = bytes.saturating_add(m.text.len() + 64);
                if bytes > MAX_SCAN {
                    scan_limited = true;
                    break;
                }
                let sender = match m.role {
                    Role::User => "You",
                    Role::System => "System",
                    Role::Assistant => m
                        .member
                        .and_then(|id| names.get(&id).copied())
                        .unwrap_or("Assistant"),
                };
                if !lower(&m.text).contains(&needle)
                    && !lower(sender).contains(&needle)
                    && !lower(title).contains(&needle)
                {
                    continue;
                }
                total += 1;
                let key = (m.created_at_ms, source.clone(), m.id);
                if top.len() >= limit
                    && top
                        .first_key_value()
                        .is_some_and(|(lowest, _)| *lowest >= key)
                {
                    continue;
                }
                let hit = Hit {
                    source: source.clone(),
                    message: m.id,
                    title: title.into(),
                    sender: sender.into(),
                    timestamp: m.created_at_ms,
                    snippet: snippet(&m.text, &flat_needle),
                    jump: route.and_then(|route| {
                        Some(JumpKey {
                            source: source.clone(),
                            message: m.id,
                            route,
                            revision: digest(m)?,
                        })
                    }),
                };
                top.insert(key, hit);
                if top.len() > limit {
                    top.pop_first();
                }
            }
        };
        for (id, c) in &snapshot.conversations {
            let name = names.get(id).copied().unwrap_or("Account");
            let title = snapshot
                .local_title(*id)
                .map_or_else(|_| name.to_owned(), |chat| format!("{name} • {chat}"));
            visit(Source::Account(*id), &title, &c.messages);
        }
        for r in &snapshot.rooms {
            visit(Source::Room(r.id), &r.name, &r.messages);
        }
        for (key, c) in &snapshot.saved_sessions {
            let name = names.get(&c.account).copied().unwrap_or("Account");
            let chat = if *key == crate::sessions::key(c.account, None) {
                "Default chat"
            } else {
                snapshot
                    .local_sessions
                    .iter()
                    .find(|r| {
                        r.account == c.account
                            && crate::sessions::key(c.account, Some(r.id)) == *key
                    })
                    .map_or("archived session", |r| r.title.as_str())
            };
            let title = format!("{name} • {chat}");
            visit(Source::Archived(key.clone()), &title, &c.messages);
        }
        Ok(Results {
            hits: top.into_values().rev().collect(),
            total,
            scan_limited,
        })
    }
    fn scan_account(i: usize) -> Account {
        let mut a = Account::new(
            &format!("Synthetic account {i}"),
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        a.remote_profile = Some(format!("profile-{i}"));
        a.remote_room = Some(format!("room-{i}"));
        a
    }
    fn scan_message(role: Role, i: usize, member: Option<Id>, remote: Option<String>) -> Message {
        let text = if i.is_multiple_of(100) {
            format!("needle row {i}")
        } else {
            format!("ordinary text row {i}")
        };
        let mut row = Message::new(role, text, member, Delivery::Accepted).unwrap();
        row.created_at_ms = (i + 1) as u64;
        row.remote_id = remote;
        row
    }
    fn tombstones_fixture(state: &mut Snapshot, a: &Account, matching: usize, count: usize) {
        for n in 0..count {
            // First matching IDs deliberately intermix retained deleted rows
            // and matching/nonmatching search text; remaining rows are
            // older observations absent from the current local history.
            let id = if n < matching {
                format!("visible-{}", n * 80)
            } else {
                format!("prior-{n}")
            };
            let row=crate::dot_tombstone::RemoteTombstone::from_wire(a,&serde_json::json!({
                "room_id":a.remote_room.as_deref().unwrap(),"id":id,"deleted_at":"2026-01-01T00:00:00Z"
            })).unwrap().unwrap();
            state.dot_tombstones.insert(a, row).unwrap();
        }
    }
    fn scan_direct(rows: usize, tombstones: usize) -> Snapshot {
        let mut state = Snapshot::default();
        let a = scan_account(0);
        state.add_account(a.clone()).unwrap();
        state.conversations.insert(
            a.id,
            Conversation {
                account: a.id,
                messages: (0..rows)
                    .map(|i| scan_message(Role::Assistant, i, None, Some(format!("visible-{i}"))))
                    .collect(),
            },
        );
        tombstones_fixture(&mut state, &a, (rows / 80).min(tombstones), tombstones);
        state.validate().unwrap();
        state
    }
    fn scan_group_rows(rows: usize) -> Snapshot {
        let mut state = Snapshot::default();
        let accounts = (0..8).map(scan_account).collect::<Vec<_>>();
        for a in &accounts {
            state.add_account(a.clone()).unwrap();
        }
        state
            .create_owned_room(
                "Synthetic group",
                accounts.iter().map(|a| a.id).collect(),
                RoomMode::Manual,
            )
            .unwrap();
        for i in 0..rows {
            let a = &accounts[i % accounts.len()];
            let remote = Some(format!("visible-{}", i / accounts.len()));
            let source = scan_message(Role::Assistant, i, None, remote.clone());
            let mut public = scan_message(Role::Assistant, i, Some(a.id), remote);
            public.created_at_ms = source.created_at_ms;
            let epoch = state.rooms[0].member_epoch(a.id).unwrap();
            let stamp =
                crate::room_projected_provenance::ProjectionProvenance::new(a, epoch, &source)
                    .unwrap();
            state.rooms[0]
                .projection_provenance
                .insert(public.id, stamp);
            state.rooms[0].messages.push(public);
            state
                .conversations
                .entry(a.id)
                .or_insert_with(|| Conversation {
                    account: a.id,
                    messages: Vec::new(),
                })
                .messages
                .push(source);
        }
        // Two exact member scopes at the global maximum.
        tombstones_fixture(&mut state, &accounts[0], 15, 4096);
        tombstones_fixture(&mut state, &accounts[1], 15, 4096);
        state.validate().unwrap();
        crate::room_projected_provenance::validate_persisted_contents(&state).unwrap();
        state
    }
    fn scan_no_hits_groups() -> Snapshot {
        let mut state = Snapshot::default();
        let accounts = (0..512).map(scan_account).collect::<Vec<_>>();
        for a in &accounts {
            state.add_account(a.clone()).unwrap();
        }
        for (i, member_accounts) in accounts.chunks(32).enumerate() {
            state
                .create_owned_room(
                    &format!("Synthetic group {i}"),
                    member_accounts.iter().map(|a| a.id).collect(),
                    RoomMode::Manual,
                )
                .unwrap();
            state.rooms.last_mut().unwrap().messages.push(
                Message::new(
                    Role::User,
                    "ordinary group row".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            );
        }
        state.validate().unwrap();
        state
    }
    fn assert_search_same(expected: &Results, actual: &Results) {
        assert_eq!(
            serde_json::to_vec(expected).unwrap(),
            serde_json::to_vec(actual).unwrap()
        );
        assert_eq!(
            expected
                .hits
                .iter()
                .map(|h| h.jump.as_ref())
                .collect::<Vec<_>>(),
            actual
                .hits
                .iter()
                .map(|h| h.jump.as_ref())
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn search_scan_preserves_exact_legacy_hits_and_keys() {
        for state in [
            scan_direct(1, 8),
            scan_direct(10, 8),
            scan_direct(100, 8),
            scan_direct(100, 0),
            scan_group_rows(10),
            scan_group_rows(100),
            scan_no_hits_groups(),
        ] {
            for query in [" needle ", "ordinary", "Synthetic", "Assistant", "absent"] {
                for limit in [1, 17, 100] {
                    assert_search_same(
                        &search_legacy(&state, query, limit).unwrap(),
                        &search(&state, query, limit).unwrap(),
                    );
                }
            }
        }
    }

    #[test]
    fn search_scan_preserves_historical_provenance_duplicate_room_and_archived() {
        let mut state = scan_group_rows(100);
        let group = state.rooms[0].id;
        let account = state.accounts[0].clone();
        // Same remote identity in multiple member scopes is not one deletion.
        let first = state.rooms[0].messages[0].clone();
        let third = state.rooms[0].messages[2].clone();
        assert_eq!(first.remote_id, third.remote_id);
        assert!(deleted(&state, &Source::Room(group), &first));
        assert!(!deleted(&state, &Source::Room(group), &third));
        // Direct route changes do not reinterpret durable historical public stamps.
        state.accounts[0].remote_profile = Some("changed-profile".into());
        state.accounts[0].remote_room = Some("changed-room".into());
        assert!(deleted(&state, &Source::Room(group), &first));
        let mut archived = first.clone();
        archived.id = Id::new_v4();
        state.saved_sessions.insert(
            format!("{}:local", account.id),
            Conversation {
                account: account.id,
                messages: vec![archived.clone()],
            },
        );
        // Two malformed rooms share one source ID; the old predicate still
        // uses first-room provenance, while no jump route is authorized.
        let mut duplicate = state.rooms[0].clone();
        duplicate.projection_provenance.clear();
        duplicate.name = "duplicate".into();
        duplicate.messages[0].text = "unique duplicate needle".into();
        state.rooms.push(duplicate);
        for query in ["needle", "ordinary", "duplicate", "Synthetic"] {
            let old = search_legacy(&state, query, 100).unwrap();
            let new = search(&state, query, 100).unwrap();
            assert_search_same(&old, &new);
            assert!(
                new.hits
                    .iter()
                    .filter(|h| h.source == Source::Room(group))
                    .all(|h| h.jump.is_none())
            );
        }
        let results = search(&state, "needle", 100).unwrap();
        assert!(
            results
                .hits
                .iter()
                .any(|h| h.message == archived.id && h.jump.is_none())
        );
        assert!(
            !results
                .hits
                .iter()
                .any(|h| h.source == Source::Room(group) && h.message == first.id)
        );
    }

    #[test]
    fn search_scan_preserves_exact_max_scan_truncation() {
        let mut state = scan_direct(264, 1);
        let account = state.accounts[0].id;
        let rows = &mut state.conversations.get_mut(&account).unwrap().messages;
        // True production cap; deleted first row must not consume byte budget.
        for row in rows.iter_mut() {
            row.text = "x".repeat(crate::MAX_TEXT);
        }
        // (MAX_TEXT + 64) * 255 < MAX_SCAN, next live row crosses cap.
        rows[255].text = "needle admitted at boundary".into();
        rows[256].text = "needle still admitted".into();
        rows[259].text = "needle must not be scanned".into();
        let old = search_legacy(&state, "needle", 100).unwrap();
        let new = search(&state, "needle", 100).unwrap();
        assert!(old.scan_limited);
        assert_eq!(old.total, 2);
        assert_search_same(&old, &new);
        assert!(new.hits.iter().all(|h| !h.snippet.contains("must not")));
    }

    fn legacy_group_find_hits(data: &Snapshot, room: Id, query: &str) -> Vec<Id> {
        let wanted = query.trim().to_lowercase();
        if wanted.is_empty() || wanted.len() > 4096 {
            return Vec::new();
        }
        let Some(r) = data.rooms.iter().find(|r| r.id == room) else {
            return Vec::new();
        };
        let mut stamp = 0;
        let mut hits = Vec::new();
        for m in &r.messages {
            if m.created_at_ms != 0 {
                stamp = m.created_at_ms;
            }
            if data.dot_group_message_deleted_at(room, m.id).is_none()
                && crate::artifact_gallery::group_reply_text(m)
                    .to_lowercase()
                    .contains(&wanted)
            {
                hits.push((stamp, m.id));
            }
        }
        // BotArk uses stable timestamp order, preserving transcript order for ties.
        hits.sort_by_key(|(stamp, _)| *stamp);
        hits.into_iter().map(|(_, id)| id).collect()
    }

    #[test]
    fn group_find_bulk_matches_legacy_exact_order_and_historical_scope() {
        for rows in [1, 10, 99, 100, 101] {
            let data = scan_group_rows(rows);
            let room = data.rooms[0].id;
            for query in [
                "",
                "  ",
                "NeEdLe",
                "ordinary",
                "absent",
                "[FINAL]",
                &"x".repeat(4097),
            ] {
                assert_eq!(
                    group_find_hits(&data, room, query),
                    legacy_group_find_hits(&data, room, query),
                    "{rows} rows, {query}"
                );
            }
        }
        let mut data = scan_group_rows(100);
        let room = data.rooms[0].id;
        let first = data.rooms[0].messages[0].clone();
        let third = data.rooms[0].messages[2].clone();
        let first_member = first.member.unwrap();
        assert_eq!(first.remote_id, third.remote_id);
        assert!(data.dot_group_message_deleted_at(room, first.id).is_some());
        assert!(data.dot_group_message_deleted_at(room, third.id).is_none());
        // Existing final classification and timestamp carry semantics.
        let member = data.rooms[0].members[1];
        let mut final_row = Message::new(
            Role::Assistant,
            "[FINAL] Visible final body".into(),
            Some(member),
            Delivery::Accepted,
        )
        .unwrap();
        final_row.created_at_ms = 1;
        let final_id = final_row.id;
        let mut zero = Message::new(
            Role::System,
            "Visible zero stamp".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        zero.created_at_ms = 0;
        let zero_id = zero.id;
        data.rooms[0].messages.splice(1..1, [final_row, zero]);
        assert_eq!(
            group_find_hits(&data, room, "visible"),
            vec![final_id, zero_id]
        );
        assert!(group_find_hits(&data, room, "[FINAL]").is_empty());
        // Add an exact private-only row; not part of the public search.
        data.conversations
            .get_mut(&first_member)
            .unwrap()
            .messages
            .push(
                Message::new(Role::User, "PRIVATE ONLY".into(), None, Delivery::Accepted).unwrap(),
            );
        assert!(group_find_hits(&data, room, "PRIVATE ONLY").is_empty());
        let compare = |data: &Snapshot| {
            for query in [
                "needle",
                "ordinary",
                "visible",
                "PRIVATE ONLY",
                "[FINAL]",
                "absent",
            ] {
                assert_eq!(
                    group_find_hits(data, room, query),
                    legacy_group_find_hits(data, room, query),
                    "{query}"
                );
            }
        };
        compare(&data);
        let mut no_markers = data.clone();
        no_markers.dot_tombstones = Default::default();
        compare(&no_markers);
        assert!(group_find_hits(&no_markers, room, "needle").contains(&first.id));
        // Exact historical scope survives membership exit; same ID from
        // another member is still live even with an identical remote ID.
        data.remove_owned_member(room, first_member).unwrap();
        assert!(data.dot_group_message_deleted_at(room, first.id).is_some());
        assert!(data.dot_group_message_deleted_at(room, third.id).is_none());
        compare(&data);
        let mut duplicate = data.rooms[0].clone();
        duplicate.projection_provenance.clear();
        data.rooms.push(duplicate);
        compare(&data);
        data.rooms.swap(0, 1);
        compare(&data);
        assert!(group_find_hits(&data, room, "needle").contains(&first.id));
    }
}
