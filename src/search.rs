//! Local-only transcript search. Adapted from BotArk conversationSearch.ts (MIT).
//! No credentials, external requests, or implicit remote session switching.
use crate::{Error, Id, Message, Result, Role, Snapshot};
use serde::Serialize;
use std::collections::BTreeMap;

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
        state.create_local_session(id, "New").unwrap();
        state.append(id, row).unwrap();
        assert!(!key.current(&state));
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
}
