//! Passive reply relationship observed in an already verified Dot DM.
//! Independent wire facts: Beeper chatgpt-dots a0b5a40f
//! client.go 81-94, interactions.go 12-36, connector/replies.go nativeReply.
//! BotArk MIT MessageBubble.tsx 1038-1063 derives a bounded local quote.
//! Never persist an unobserved raw remote target ID or copied quote, fetch a
//! target, submit a reply, or project relationship metadata into a group.
use crate::{Delivery, Id, Provider, Role, Snapshot, dot::valid_id};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

const MAX_QUOTE_CHARS: usize = 140;
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ReplyKey([u8; 32]);
impl std::fmt::Debug for ReplyKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ReplyKey([REDACTED])")
    }
}
impl ReplyKey {
    fn of(room: &str, message: &str) -> Self {
        let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
        hash.update(b"conclave-dot-reply-v1\0");
        for part in [room, message] {
            hash.update(&(part.len() as u64).to_be_bytes());
            hash.update(part.as_bytes());
        }
        Self(hash.finish().as_ref().try_into().expect("SHA256"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReplyKind {
    Direct,
    ThreadRoot,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum ReplyObservation {
    /// Explicit null/empty, distinct from omitted partial metadata.
    Cleared,
    Unresolved,
    Reference {
        source: ReplyKey,
        target: ReplyKey,
        root: Option<ReplyKey>,
        kind: ReplyKind,
    },
}
impl ReplyObservation {
    pub fn valid(&self) -> bool {
        match self {
            Self::Reference {
                source,
                target,
                root,
                kind,
            } => {
                source != target
                    && root.as_ref() != Some(source)
                    && (*kind != ReplyKind::ThreadRoot || root.as_ref() == Some(target))
            }
            _ => true,
        }
    }
}

fn optional_id(value: Option<&Value>) -> Option<Option<&str>> {
    match value {
        None | Some(Value::Null) => Some(None),
        Some(v) if v.as_str() == Some("") => Some(None),
        Some(v) => v.as_str().filter(|s| valid_id(s)).map(Some),
    }
}
fn parse_reference(v: &Value, room: &str, source_id: &str) -> Option<ReplyObservation> {
    let immediate = match v.get("reply_to") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let fields = value.as_object()?;
            // No third-party quote text, URL, or arbitrary nested ID accepted.
            // A room field, if unexpectedly supplied, must match exactly.
            if fields
                .keys()
                .any(|k| !matches!(k.as_str(), "message_id" | "room_id"))
                || fields
                    .get("room_id")
                    .is_some_and(|r| r.as_str() != Some(room))
            {
                return None;
            }
            Some(fields.get("message_id")?.as_str().filter(|s| valid_id(s))?)
        }
    };
    let root = optional_id(v.get("reply_root_message_id"))?;
    let (target, kind) = match (immediate, root) {
        (Some(target), _) => (target, ReplyKind::Direct),
        (None, Some(root)) => (root, ReplyKind::ThreadRoot),
        (None, None) => return Some(ReplyObservation::Cleared),
    };
    let observation = ReplyObservation::Reference {
        source: ReplyKey::of(room, source_id),
        target: ReplyKey::of(room, target),
        root: root.map(|r| ReplyKey::of(room, r)),
        kind,
    };
    observation.valid().then_some(observation)
}
pub(crate) fn parse(v: &Value, room: &str, source_id: &str) -> Option<ReplyObservation> {
    if v.get("reply_to").is_none() && v.get("reply_root_message_id").is_none() {
        return None;
    }
    Some(parse_reference(v, room, source_id).unwrap_or(ReplyObservation::Unresolved))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplyDisplay {
    Unresolved,
    Resolved { kind: ReplyKind, snippet: String },
}
impl ReplyDisplay {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Unresolved => "Reply target unavailable in this local chat",
            Self::Resolved {
                kind: ReplyKind::Direct,
                ..
            } => "Reply to a local message",
            Self::Resolved {
                kind: ReplyKind::ThreadRoot,
                ..
            } => "Reply thread root (local message)",
        }
    }
    pub fn snippet(&self) -> Option<&str> {
        match self {
            Self::Resolved { snippet, .. } => Some(snippet),
            _ => None,
        }
    }
}
pub(crate) fn snippet(text: &str) -> String {
    // Literal view only, collapse whitespace and strip controls. Never
    // interpret markdown/links or copy a provider-supplied quote.
    let mut out = String::new();
    let mut n = 0;
    let mut pending_space = false;
    let mut truncated = false;
    for c in text.chars() {
        if c.is_whitespace() {
            pending_space = !out.is_empty();
            continue;
        }
        if c.is_control()
            || matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        {
            continue;
        }
        let needed = 1 + usize::from(pending_space);
        if n + needed > MAX_QUOTE_CHARS {
            truncated = true;
            break;
        }
        if pending_space {
            out.push(' ');
            n += 1;
            pending_space = false;
        }
        out.push(c);
        n += 1;
    }
    if truncated {
        out.push('…');
    }
    if out.is_empty() {
        "Local message (no text excerpt)".into()
    } else {
        out
    }
}

/// Resolve solely from the active direct owner's real local current
/// conversation. No source/target lookup across saved sessions, other
/// accounts, groups, or tombstones. Duplicate wire IDs are ambiguous.
/// Eliminate cycles (and chains leading into them) without recursion.
pub fn direct_labels(state: &Snapshot, id: Id) -> BTreeMap<Id, ReplyDisplay> {
    let Ok(active) = state.active_account(id, crate::active_route::RouteUse::Direct) else {
        return BTreeMap::new();
    };
    let account = active.account();
    if account.provider != Provider::Dot || account.remote_profile.is_none() {
        return BTreeMap::new();
    }
    let Some(room) = account.remote_room.as_deref().filter(|r| valid_id(r)) else {
        return BTreeMap::new();
    };
    let messages = state.messages(id);
    if messages.len() > 10_000
        || !messages.iter().any(|m| {
            m.dot_observation
                .as_ref()
                .and_then(|o| o.reply.as_ref())
                .is_some_and(|r| !matches!(r, ReplyObservation::Cleared))
        })
    {
        return BTreeMap::new();
    }
    // At most two rows did not amortize constructing the deletion index
    // in the max-tombstone fixture. Keep the exact prior singleton checks.
    if messages.len() <= 2 {
        return labels_for_current_room(messages, room, |remote| {
            state.dot_message_deleted_at(id, remote).is_some()
        });
    }
    // Keep both source and quote-target deletions scoped to the exact
    // current account/room. A long transcript needs only one immutable
    // tombstone scan, rather than rebuilding that scope for every row.
    let deleted = state.dot_direct_deletion_index(id);
    labels_for_current_room(messages, room, |remote| deleted.contains(remote))
}

fn labels_for_current_room(
    messages: &[crate::Message],
    room: &str,
    deleted: impl Fn(&str) -> bool,
) -> BTreeMap<Id, ReplyDisplay> {
    let mut labels = BTreeMap::new();
    visit_room_graph(messages, room, deleted, |index, resolved| {
        let label = match resolved {
            Some((other, kind)) => ReplyDisplay::Resolved {
                kind,
                snippet: snippet(&messages[other].text),
            },
            None => ReplyDisplay::Unresolved,
        };
        labels.insert(messages[index].id, label);
    });
    labels
}

/// One graph walker for display labels and the stricter export selection
/// candidate. Report unresolved first, then only graph-proven edges. No
/// text, persistence or provider action is required by the walker.
fn visit_room_graph(
    messages: &[crate::Message],
    room: &str,
    deleted: impl Fn(&str) -> bool,
    mut visit: impl FnMut(usize, Option<(usize, ReplyKind)>),
) {
    let mut local = BTreeMap::<ReplyKey, Option<usize>>::new();
    let mut keys = vec![None; messages.len()];
    for (index, message) in messages.iter().enumerate() {
        let Some(remote) = message.remote_id.as_deref().filter(|r| valid_id(r)) else {
            continue;
        };
        if message.delivery != Delivery::Accepted || message.role == Role::System || deleted(remote)
        {
            continue;
        }
        let key = ReplyKey::of(room, remote);
        keys[index] = Some(key);
        local
            .entry(key)
            .and_modify(|entry| *entry = None)
            .or_insert(Some(index));
    }
    let mut target = vec![None; messages.len()];
    let mut remaining = vec![0usize; messages.len()];
    let mut dependents = vec![Vec::<usize>::new(); messages.len()];
    for (index, message) in messages.iter().enumerate() {
        let Some(observed) = message
            .dot_observation
            .as_ref()
            .and_then(|o| o.reply.as_ref())
        else {
            continue;
        };
        let Some(key) = keys[index] else {
            continue;
        };
        if matches!(observed, ReplyObservation::Cleared) {
            continue;
        }
        visit(index, None);
        let ReplyObservation::Reference {
            source,
            target: reference,
            root,
            kind,
        } = observed
        else {
            continue;
        };
        if !observed.valid() || *source != key || local.get(source) != Some(&Some(index)) {
            continue;
        }
        let mut edges = BTreeSet::new();
        let mut complete = true;
        for reference in std::iter::once(reference).chain(root.iter()) {
            if let Some(Some(other)) = local.get(reference) {
                if *other == index {
                    complete = false;
                } else {
                    edges.insert(*other);
                }
            } else {
                complete = false;
            }
        }
        for other in edges {
            dependents[other].push(index);
            remaining[index] += 1;
        }
        if complete && let Some(Some(other)) = local.get(reference) {
            target[index] = Some((*other, *kind));
        }
    }
    // Repeatedly remove graph sinks. Nodes in a cycle, and nodes relying
    // on any such cycle, keep a nonzero count and must remain unresolved.
    let mut ready = remaining
        .iter()
        .enumerate()
        .filter_map(|(ix, n)| (*n == 0).then_some(ix))
        .collect::<VecDeque<_>>();
    while let Some(index) = ready.pop_front() {
        if let Some(resolved) = target[index] {
            visit(index, Some(resolved));
        }
        for &dependent in &dependents[index] {
            remaining[dependent] -= 1;
            if remaining[dependent] == 0 {
                ready.push_back(dependent);
            }
        }
    }
}

/// A strictly verified observed row is a subset of the existing selected
/// Direct export eligibility: local accepted nonempty text, no deleted
/// placeholder or group author, with role/room/remote identity proven by a
/// native creation witness. An ordinary ACK or legacy inferred role is not
/// sufficient. The witness is used for provenance, never to infer ordering.
fn observed_export_row(message: &crate::Message, room: &str, role: Role) -> bool {
    message.role == role
        && message.delivery == Delivery::Accepted
        && message.member.is_none()
        && !message.text.trim().is_empty()
        && message.text.len() <= crate::MAX_TEXT
        && message.text != crate::export::REMOTE_DELETED_NOTICE
        && message
            .dot_observation
            .as_ref()
            .is_some_and(|observation| observation.validate().is_ok())
        && crate::dot_observation::verified_created_at_ns(message, room).is_some()
}

/// The exact earlier local User message directly referenced by an observed
/// Assistant in the current active Dot DM, if any. This is only a read-only
/// selection candidate, not a causal prompt/reply claim or export authority.
/// No adjacency, root-only relation, legacy role, other conversation, or
/// timestamp ordering may substitute for the verified immediate edge.
///
/// Callers must explicitly opt into this two-row selection and re-evaluate
/// the relation on every review and confirmation, in addition to the exact
/// row revisions and ordinary selected-export guards.
pub fn direct_user_reference(state: &Snapshot, account_id: Id, assistant_id: Id) -> Option<Id> {
    if assistant_id.is_nil() {
        return None;
    }
    let active = state
        .active_account(account_id, crate::active_route::RouteUse::Direct)
        .ok()?;
    let account = active.account();
    if account.provider != Provider::Dot {
        return None;
    }
    account
        .remote_profile
        .as_deref()
        .filter(|profile| valid_id(profile))?;
    let room = account
        .remote_room
        .as_deref()
        .filter(|room| valid_id(room))?;
    let conversation = state.conversations.get(&account_id)?;
    if conversation.account != account_id || conversation.messages.len() > 10_000 {
        return None;
    }
    let messages = &conversation.messages;
    let mut local_ids = BTreeSet::new();
    let mut remote_ids = BTreeSet::new();
    let mut source = None;
    for (index, message) in messages.iter().enumerate() {
        // Unlike ordinary display labels, reject ambiguity even if a duplicate
        // row is ineligible or deleted. No first/last duplicate preference.
        if message.id.is_nil() || !local_ids.insert(message.id) {
            return None;
        }
        if let Some(remote) = message.remote_id.as_deref()
            && (!valid_id(remote) || !remote_ids.insert(remote))
        {
            return None;
        }
        if message.id == assistant_id {
            source = Some(index);
        }
    }
    let source = source?;
    let assistant = &messages[source];
    if !observed_export_row(assistant, room, Role::Assistant)
        || !matches!(
            assistant.dot_observation.as_ref()?.reply.as_ref()?,
            ReplyObservation::Reference {
                kind: ReplyKind::Direct,
                ..
            }
        )
    {
        return None;
    }
    let deleted = (messages.len() > 2).then(|| state.dot_direct_deletion_index(account_id));
    let mut resolved = None;
    visit_room_graph(
        messages,
        room,
        |remote| {
            deleted.as_ref().map_or_else(
                || state.dot_message_deleted_at(account_id, remote).is_some(),
                |index| index.contains(remote),
            )
        },
        |index, edge| {
            if index == source {
                resolved = edge;
            }
        },
    );
    let (target, ReplyKind::Direct) = resolved? else {
        return None;
    };
    // Earlier in the actual local transcript only; not a time correlation.
    if target >= source || !observed_export_row(&messages[target], room, Role::User) {
        return None;
    }
    Some(messages[target].id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Account, Message};
    use serde_json::json;
    fn state() -> (Snapshot, Account) {
        let mut a =
            Account::new("fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some("profile".into());
        a.remote_room = Some("room".into());
        let mut s = Snapshot::default();
        s.add_account(a.clone()).unwrap();
        (s, a)
    }
    fn row(s: &mut Snapshot, a: &Account, id: &str, body: &str, raw: Value) -> Id {
        let mut m = Message::new(Role::Assistant, body.into(), None, Delivery::Accepted).unwrap();
        m.remote_id = Some(id.into());
        m.dot_observation = crate::dot_observation::parse(
            &json!({}),
            None,
            None,
            parse(&raw, a.remote_room.as_deref().unwrap(), id),
        )
        .unwrap();
        let local = m.id;
        s.append(a.id, m).unwrap();
        local
    }
    // Exercise the same exact fixture DM proof and normalizer as a verified
    // remote observation, not a locally constructed role or synthetic stamp.
    fn verified_row(
        state: &mut Snapshot,
        account: &Account,
        remote: &str,
        role: Role,
        text: &str,
        reply: Value,
    ) -> Id {
        // Identical native times intentionally do not establish order.
        verified_row_at(
            state,
            account,
            remote,
            role,
            text,
            reply,
            "2026-01-01T00:00:03.000000001Z",
        )
    }

    fn verified_row_at(
        state: &mut Snapshot,
        account: &Account,
        remote: &str,
        role: Role,
        text: &str,
        reply: Value,
        created_at: &str,
    ) -> Id {
        let proof = crate::dot_room_proof::live_fixture(account);
        let member = match role {
            Role::User => "fixture-human",
            Role::Assistant => "fixture-dot-member",
            Role::System => unreachable!(),
        };
        let mut wire = json!({
            "id":remote,
            "room_id":account.remote_room,
            "account_user_id":member,
            "text":text,
            "created_at":created_at,
        });
        for (key, value) in reply.as_object().unwrap() {
            wire[key] = value.clone();
        }
        let message = crate::dot::verified_live_message(&proof, &wire).unwrap();
        assert_eq!(message.role, role);
        assert!(crate::dot_observation::verified_created_at_ns(&message, proof.room()).is_some());
        state.append(account.id, message).unwrap()
    }

    fn pair_fixture() -> (Snapshot, Account, Id, Id, Id) {
        let (mut state, account) = state();
        let user = verified_row(
            &mut state,
            &account,
            "target-user",
            Role::User,
            "Exact referenced local User text Ω",
            json!({}),
        );
        let sentinel = verified_row(
            &mut state,
            &account,
            "intervening-user",
            Role::User,
            "PRIVATE ADJACENT SENTINEL",
            json!({}),
        );
        let assistant = verified_row(
            &mut state,
            &account,
            "source-assistant",
            Role::Assistant,
            "Exact referencing Assistant result",
            json!({"reply_to":{"message_id":"target-user"}}),
        );
        state.validate().unwrap();
        (state, account, user, sentinel, assistant)
    }

    fn pair_message_mut(state: &mut Snapshot, account: Id, id: Id) -> &mut Message {
        state
            .conversations
            .get_mut(&account)
            .unwrap()
            .messages
            .iter_mut()
            .find(|row| row.id == id)
            .unwrap()
    }

    fn pair_reply_mut(state: &mut Snapshot, account: Id, id: Id, reply: Option<ReplyObservation>) {
        pair_message_mut(state, account, id)
            .dot_observation
            .as_mut()
            .unwrap()
            .reply = reply;
    }

    #[test]
    fn direct_user_reference_nonadjacent_exact_selection_and_no_causal_time_inference() {
        use crate::direct_export::{self, Format, SelectedExportReview, Selection};
        let (state, account, user, sentinel, assistant) = pair_fixture();
        let before = serde_json::to_vec(&state).unwrap();
        assert_eq!(
            direct_user_reference(&state, account.id, assistant),
            Some(user)
        );
        assert_eq!(direct_user_reference(&state, account.id, user), None);
        assert_eq!(direct_user_reference(&state, account.id, sentinel), None);
        let eligible = direct_export::eligible_rows(&state, account.id).unwrap();
        assert!(
            eligible.iter().any(|row| row.id == user)
                && eligible.iter().any(|row| row.id == assistant)
        );
        for format in [Format::Html, Format::Markdown, Format::Json] {
            let review = SelectedExportReview::prepare(
                &state,
                account.id,
                Selection::Messages {
                    ids: vec![user, assistant],
                },
                format,
            )
            .unwrap();
            assert_eq!(review.summary().message_ids(), &[user, assistant]);
            assert!(review.body().contains("Exact referenced local User text Ω"));
            assert!(review.body().contains("Exact referencing Assistant result"));
            assert!(!review.body().contains("PRIVATE ADJACENT SENTINEL"));
            assert!(!review.body().contains("target-user"));
            assert!(!review.body().contains("source-assistant"));
            let mut changed = state.clone();
            pair_message_mut(&mut changed, account.id, assistant)
                .text
                .push_str(" edited");
            // Relation may remain exact, but the prior review of the two
            // literal rows is stale and cannot be reused.
            assert_eq!(
                direct_user_reference(&changed, account.id, assistant),
                Some(user)
            );
            assert!(!review.matches_current(&changed));
        }
        assert_eq!(serde_json::to_vec(&state).unwrap(), before);
        let mut reordered = state.clone();
        reordered
            .conversations
            .get_mut(&account.id)
            .unwrap()
            .messages
            .swap(0, 2);
        assert!(matches!(
            direct_labels(&reordered, account.id).get(&assistant),
            Some(ReplyDisplay::Resolved { .. })
        ));
        assert_eq!(
            direct_user_reference(&reordered, account.id, assistant),
            None
        );
    }

    #[test]
    fn direct_user_reference_reverse_native_times_and_singleton_deletion_path() {
        let (mut state, account) = state();
        let user = verified_row_at(
            &mut state,
            &account,
            "user",
            Role::User,
            "Earlier local row",
            json!({}),
            "2026-01-01T00:00:05Z",
        );
        let assistant = verified_row_at(
            &mut state,
            &account,
            "assistant",
            Role::Assistant,
            "Later local row",
            json!({"reply_to":{"message_id":"user"}}),
            "2026-01-01T00:00:03Z",
        );
        assert!(
            state.messages(account.id)[0].created_at_ms
                > state.messages(account.id)[1].created_at_ms
        );
        // The exact wire relation, not either timestamp, establishes the
        // reference. Local transcript order governs selection ordering only.
        assert_eq!(
            direct_user_reference(&state, account.id, assistant),
            Some(user)
        );
        for remote in ["user", "assistant"] {
            let mut changed = state.clone();
            changed.dot_tombstones =
                serde_json::from_value(json!({"rows":[tombstone(&account,"room",remote)]}))
                    .unwrap();
            assert_eq!(direct_user_reference(&changed, account.id, assistant), None);
        }
    }

    #[test]
    fn direct_user_reference_sanctioned_profile_switch_never_reads_saved_session() {
        let (mut state, account, user, _, assistant) = pair_fixture();
        let alternate = crate::dot::parse_profile(&json!({
            "id":"new-profile","display_name":"New profile","messaging_room_id":"new-room","status":"active"
        })).unwrap();
        let original = crate::dot::parse_profile(&json!({
            "id":"profile","display_name":"Original profile","messaging_room_id":"room","status":"active"
        })).unwrap();
        state.choose_dot(account.id, &alternate).unwrap();
        assert!(state.messages(account.id).is_empty());
        assert!(!state.saved_sessions.is_empty());
        assert!(
            state
                .active_account_for(&account, crate::active_route::RouteUse::Direct)
                .is_err()
        );
        assert_eq!(direct_user_reference(&state, account.id, assistant), None);
        state.choose_dot(account.id, &original).unwrap();
        assert_eq!(state.account(account.id).unwrap(), &account);
        assert_eq!(
            direct_user_reference(&state, account.id, assistant),
            Some(user)
        );
    }

    #[test]
    fn direct_user_reference_absent_cleared_root_only_wrong_source_and_graph_cycle() {
        let (state, account, user, _, assistant) = pair_fixture();
        for relation in [
            None,
            Some(ReplyObservation::Cleared),
            Some(ReplyObservation::Unresolved),
            parse(
                &json!({"reply_root_message_id":"target-user"}),
                "room",
                "source-assistant",
            ),
            parse(
                &json!({"reply_to":{"message_id":"target-user","room_id":"foreign"}}),
                "room",
                "source-assistant",
            ),
            parse(
                &json!({"reply_to":{"message_id":"target-user"}}),
                "foreign-room",
                "source-assistant",
            ),
            parse(
                &json!({"reply_to":{"message_id":"missing"}}),
                "room",
                "source-assistant",
            ),
            parse(
                &json!({"reply_to":{"message_id":"target-user"},"reply_root_message_id":"missing"}),
                "room",
                "source-assistant",
            ),
            parse(
                &json!({"reply_to":{"message_id":"target-user"}}),
                "room",
                "different-source",
            ),
        ] {
            let mut changed = state.clone();
            pair_reply_mut(&mut changed, account.id, assistant, relation);
            assert_eq!(direct_user_reference(&changed, account.id, assistant), None);
        }
        let mut cycle = state.clone();
        pair_reply_mut(
            &mut cycle,
            account.id,
            user,
            parse(
                &json!({"reply_to":{"message_id":"source-assistant"}}),
                "room",
                "target-user",
            ),
        );
        assert_eq!(
            direct_labels(&cycle, account.id).get(&assistant),
            Some(&ReplyDisplay::Unresolved)
        );
        assert_eq!(direct_user_reference(&cycle, account.id, assistant), None);
        let mut root = state.clone();
        pair_reply_mut(
            &mut root,
            account.id,
            assistant,
            parse(
                &json!({"reply_to":{"message_id":"target-user"},"reply_root_message_id":"target-user"}),
                "room",
                "source-assistant",
            ),
        );
        assert_eq!(
            direct_user_reference(&root, account.id, assistant),
            Some(user)
        );
    }

    #[test]
    fn direct_user_reference_duplicate_identity_and_tombstone_fail_closed() {
        let (state, account, user, sentinel, assistant) = pair_fixture();
        for duplicate in state
            .messages(account.id)
            .iter()
            .filter(|row| [user, sentinel, assistant].contains(&row.id))
        {
            let mut changed = state.clone();
            changed
                .conversations
                .get_mut(&account.id)
                .unwrap()
                .messages
                .push(duplicate.clone());
            assert_eq!(direct_user_reference(&changed, account.id, assistant), None);
            let mut duplicate = duplicate.clone();
            duplicate.id = Id::new_v4();
            duplicate.delivery = Delivery::Unknown; // not an eligible display target
            let mut changed = state.clone();
            changed
                .conversations
                .get_mut(&account.id)
                .unwrap()
                .messages
                .push(duplicate);
            assert_eq!(direct_user_reference(&changed, account.id, assistant), None);
        }
        let mut duplicate_local_only = state.clone();
        let row = pair_message_mut(&mut duplicate_local_only, account.id, sentinel);
        row.id = user;
        assert_eq!(
            direct_user_reference(&duplicate_local_only, account.id, assistant),
            None
        );
        for remote in ["target-user", "source-assistant"] {
            let mut changed = state.clone();
            changed.dot_tombstones =
                serde_json::from_value(json!({"rows":[tombstone(&account,"room",remote)]}))
                    .unwrap();
            assert_eq!(direct_user_reference(&changed, account.id, assistant), None);
        }
        let mut unrelated = state.clone();
        unrelated.dot_tombstones = serde_json::from_value(json!({"rows":[tombstone(&account,"room","intervening-user"),tombstone(&account,"other-room","target-user")]})).unwrap();
        assert_eq!(
            direct_user_reference(&unrelated, account.id, assistant),
            Some(user)
        );
    }

    #[test]
    fn direct_user_reference_wrong_owner_route_legacy_or_changed_row_rejected() {
        let (state, account, user, _, assistant) = pair_fixture();
        for row in [user, assistant] {
            for mutation in 0..7 {
                let mut changed = state.clone();
                let message = pair_message_mut(&mut changed, account.id, row);
                match mutation {
                    0 => {
                        message
                            .dot_observation
                            .as_mut()
                            .unwrap()
                            .verified_created_at = None
                    }
                    1 => {
                        message.role = if row == user {
                            Role::Assistant
                        } else {
                            Role::User
                        }
                    }
                    2 => message.member = Some(account.id),
                    3 => message.delivery = Delivery::Unknown,
                    4 => message.remote_id = Some("different-remote".into()),
                    5 => message.created_at_ms += 1,
                    6 => message.text = crate::export::REMOTE_DELETED_NOTICE.into(),
                    _ => unreachable!(),
                }
                assert_eq!(
                    direct_user_reference(&changed, account.id, assistant),
                    None,
                    "row {row} mutation {mutation}"
                );
            }
        }
        let mut legacy = state.clone();
        pair_message_mut(&mut legacy, account.id, user).dot_observation = None;
        // Ordinary display can show the previously observed quote, but an
        // export candidate cannot infer authority from a legacy target role.
        assert!(matches!(
            direct_labels(&legacy, account.id).get(&assistant),
            Some(ReplyDisplay::Resolved { .. })
        ));
        assert_eq!(direct_user_reference(&legacy, account.id, assistant), None);
        let mut foreign_room = state.clone();
        foreign_room.account_mut(account.id).unwrap().remote_room = Some("foreign-room".into());
        assert_eq!(
            direct_user_reference(&foreign_room, account.id, assistant),
            None
        );
        let mut missing_profile = state.clone();
        missing_profile
            .account_mut(account.id)
            .unwrap()
            .remote_profile = None;
        assert_eq!(
            direct_user_reference(&missing_profile, account.id, assistant),
            None
        );
        let mut grouped = state.clone();
        grouped
            .create_owned_room("Group owner", vec![account.id], crate::RoomMode::Manual)
            .unwrap();
        assert_eq!(direct_user_reference(&grouped, account.id, assistant), None);
        let mut foreign_conversation = state.clone();
        foreign_conversation
            .conversations
            .get_mut(&account.id)
            .unwrap()
            .account = Id::new_v4();
        assert_eq!(
            direct_user_reference(&foreign_conversation, account.id, assistant),
            None
        );
        let mut other =
            Account::new("Other", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        other.remote_profile = Some("other-profile".into());
        other.remote_room = Some("other-room".into());
        let mut transplanted = state.clone();
        transplanted.add_account(other.clone()).unwrap();
        for row in state.messages(account.id) {
            transplanted.append(other.id, row.clone()).unwrap();
        }
        assert_eq!(
            direct_user_reference(&transplanted, other.id, assistant),
            None
        );
    }

    fn old_predicate_labels(state: &Snapshot, account: &Account) -> BTreeMap<Id, ReplyDisplay> {
        labels_for_current_room(
            state.messages(account.id),
            account.remote_room.as_deref().unwrap(),
            |remote| state.dot_message_deleted_at(account.id, remote).is_some(),
        )
    }

    fn tombstone(account: &Account, room: &str, remote: &str) -> Value {
        json!({"scope":{
            "account":account.id,
            "profile":account.remote_profile,
            "room":room,
            "workspace":account.dot_account_id
        },"remote_id":remote,"deleted_at_ms":1})
    }

    fn dense_fixture(n: usize, tombstones: usize) -> (Snapshot, Account, Id) {
        let (mut state, account) = state();
        let mut messages = Vec::with_capacity(n);
        for i in 0..n {
            let remote = format!("fixture-{i}");
            let mut m = Message::new(
                Role::Assistant,
                format!("Local row {i}"),
                None,
                Delivery::Accepted,
            )
            .unwrap();
            m.remote_id = Some(remote.clone());
            if i == n - 1 {
                m.dot_observation = crate::dot_observation::parse(
                    &json!({}),
                    None,
                    None,
                    parse(
                        &json!({"reply_to":{"message_id":"fixture-0"}}),
                        "room",
                        &remote,
                    ),
                )
                .unwrap();
            }
            messages.push(m);
        }
        let reply = messages.last().unwrap().id;
        state.conversations.insert(
            account.id,
            crate::Conversation {
                account: account.id,
                messages,
            },
        );
        let rows: Vec<_> = (0..tombstones)
            .map(|n| tombstone(&account, "room", &format!("irrelevant-{n}")))
            .collect();
        state.dot_tombstones = serde_json::from_value(json!({"rows":rows})).unwrap();
        state.validate().unwrap();
        assert!((serde_json::to_vec(&state).unwrap().len() as u64) < crate::store::MAX_STORE_BYTES);
        (state, account, reply)
    }

    #[test]
    fn reply_labels_sparse_threshold_matches_exact_prior_predicate() {
        for n in [2, 3] {
            let (mut state, account, reply) = dense_fixture(n, 4096);
            let compare = |s: &Snapshot| {
                let labels = direct_labels(s, account.id);
                assert_eq!(labels, old_predicate_labels(s, &account));
                labels
            };
            assert_eq!(
                compare(&state).get(&reply),
                Some(&ReplyDisplay::Resolved {
                    kind: ReplyKind::Direct,
                    snippet: "Local row 0".into(),
                })
            );
            state.dot_tombstones = serde_json::from_value(json!({"rows":[
                tombstone(&account, "other-room", "fixture-0"),
            ]}))
            .unwrap();
            assert!(matches!(
                compare(&state).get(&reply),
                Some(ReplyDisplay::Resolved { .. })
            ));
            state.dot_tombstones = serde_json::from_value(json!({"rows":[
                tombstone(&account, "room", "fixture-0"),
            ]}))
            .unwrap();
            assert_eq!(compare(&state).get(&reply), Some(&ReplyDisplay::Unresolved));
            state.dot_tombstones = serde_json::from_value(json!({"rows":[
                tombstone(&account, "room", &format!("fixture-{}", n-1)),
            ]}))
            .unwrap();
            assert!(!compare(&state).contains_key(&reply));
        }
    }

    #[test]
    fn reply_label_index_matches_old_scope_for_dense_history_and_deleted_rows() {
        let (mut state, account, reply) = dense_fixture(512, 512);
        let compare = |s: &Snapshot| {
            let labels = direct_labels(s, account.id);
            assert_eq!(labels, old_predicate_labels(s, &account));
            labels
        };
        assert_eq!(
            compare(&state).get(&reply),
            Some(&ReplyDisplay::Resolved {
                kind: ReplyKind::Direct,
                snippet: "Local row 0".into(),
            })
        );
        let root = row(
            &mut state,
            &account,
            "root-reply",
            "Root",
            json!({
                "reply_to":{"message_id":"fixture-2"},"reply_root_message_id":"fixture-1"
            }),
        );
        let cycle_a = row(
            &mut state,
            &account,
            "cycle-a",
            "A",
            json!({"reply_to":{"message_id":"cycle-b"}}),
        );
        let cycle_b = row(
            &mut state,
            &account,
            "cycle-b",
            "B",
            json!({"reply_to":{"message_id":"cycle-a"}}),
        );
        assert!(matches!(
            compare(&state).get(&root),
            Some(ReplyDisplay::Resolved { .. })
        ));
        assert_eq!(
            compare(&state).get(&cycle_a),
            Some(&ReplyDisplay::Unresolved)
        );
        assert_eq!(
            compare(&state).get(&cycle_b),
            Some(&ReplyDisplay::Unresolved)
        );

        // A same remote ID in a historical, noncurrent room does not delete
        // the current quote target. Exact current source and root do.
        state.dot_tombstones = serde_json::from_value(json!({"rows":[
            tombstone(&account,"other-room","fixture-0"),
            tombstone(&account,"room","fixture-1"),
            tombstone(&account,"room","cycle-a"),
        ]}))
        .unwrap();
        state.validate().unwrap();
        let labels = compare(&state);
        assert!(matches!(
            labels.get(&reply),
            Some(ReplyDisplay::Resolved { .. })
        ));
        assert_eq!(labels.get(&root), Some(&ReplyDisplay::Unresolved));
        assert!(!labels.contains_key(&cycle_a));
        assert_eq!(labels.get(&cycle_b), Some(&ReplyDisplay::Unresolved));

        let mut target_deleted = state.clone();
        target_deleted.dot_tombstones = serde_json::from_value(json!({"rows":[
            tombstone(&account,"room","fixture-0"),
            tombstone(&account,"room","root-reply"),
        ]}))
        .unwrap();
        let labels = compare(&target_deleted);
        assert_eq!(labels.get(&reply), Some(&ReplyDisplay::Unresolved));
        assert!(!labels.contains_key(&root));

        let mut duplicate = state.clone();
        row(
            &mut duplicate,
            &account,
            "fixture-0",
            "duplicate",
            json!({}),
        );
        assert_eq!(
            compare(&duplicate).get(&reply),
            Some(&ReplyDisplay::Unresolved)
        );

        // No reply metadata at all must still return before indexing.
        let mut no_replies = state;
        for message in &mut no_replies
            .conversations
            .get_mut(&account.id)
            .unwrap()
            .messages
        {
            message.dot_observation = None;
        }
        assert!(direct_labels(&no_replies, account.id).is_empty());
    }

    #[test]
    fn reply_parse_never_retains_raw_unobserved_id_or_quote() {
        for v in [
            json!({"reply_to":{"message_id":"self"}}),
            json!({"reply_to":{"message_id":"other","room_id":"foreign"}}),
            json!({"reply_to":{"message_id":"other","quote":"PRIVATE"}}),
            json!({"reply_to":{"message_id":"https://invalid.invalid"}}),
            json!({"reply_to":{"message_id":42}}),
            json!({"reply_to":{"message_id":"other"},"reply_root_message_id":"self"}),
            json!({"reply_to":false,"reply_root_message_id":"other"}),
        ] {
            assert_eq!(
                parse(&v, "room", "self"),
                Some(ReplyObservation::Unresolved)
            );
        }
        let value=parse(&json!({"reply_to":{"message_id":"UNOBSERVED_PRIVATE_TARGET"},"reply_root_message_id":"UNOBSERVED_PRIVATE_ROOT"}),"room","self").unwrap();
        assert!(value.valid());
        let wire = serde_json::to_string(&value).unwrap();
        assert!(!wire.contains("UNOBSERVED") && !wire.contains("self"));
        assert_eq!(parse(&json!({}), "room", "self"), None);
        assert_eq!(
            parse(
                &json!({"reply_to":null,"reply_root_message_id":""}),
                "room",
                "self"
            ),
            Some(ReplyObservation::Cleared)
        );
    }
    #[test]
    fn reply_graph_same_scope_duplicate_cycle_and_root_fences() {
        let (mut s, a) = state();
        let first = row(
            &mut s,
            &a,
            "first",
            "First local message",
            json!({"reply_to":{"message_id":"second"}}),
        );
        let second = row(
            &mut s,
            &a,
            "second",
            "Second local message",
            json!({"reply_to":{"message_id":"first"}}),
        );
        let into_cycle = row(
            &mut s,
            &a,
            "third",
            "Third",
            json!({"reply_to":{"message_id":"first"}}),
        );
        let live = row(&mut s, &a, "live", "Visible \n local content", json!({}));
        let good = row(
            &mut s,
            &a,
            "good",
            "Good reply",
            json!({"reply_to":{"message_id":"live"},"reply_root_message_id":"live"}),
        );
        let root = row(
            &mut s,
            &a,
            "root",
            "Root reply",
            json!({"reply_root_message_id":"live"}),
        );
        let missing_root = row(
            &mut s,
            &a,
            "missing-root",
            "Root not known",
            json!({"reply_to":{"message_id":"live"},"reply_root_message_id":"missing"}),
        );
        let labels = direct_labels(&s, a.id);
        for id in [first, second, into_cycle, missing_root] {
            assert_eq!(labels.get(&id), Some(&ReplyDisplay::Unresolved));
        }
        assert_eq!(
            labels.get(&good),
            Some(&ReplyDisplay::Resolved {
                kind: ReplyKind::Direct,
                snippet: "Visible local content".into()
            })
        );
        assert_eq!(
            labels.get(&root),
            Some(&ReplyDisplay::Resolved {
                kind: ReplyKind::ThreadRoot,
                snippet: "Visible local content".into()
            })
        );
        assert!(!labels.contains_key(&live));
        let mut transplanted = s.clone();
        let foreign = parse(
            &json!({"reply_to":{"message_id":"live"}}),
            "foreign-room",
            "good",
        )
        .unwrap();
        transplanted
            .conversations
            .get_mut(&a.id)
            .unwrap()
            .messages
            .iter_mut()
            .find(|m| m.id == good)
            .unwrap()
            .dot_observation
            .as_mut()
            .unwrap()
            .reply = Some(foreign);
        assert_eq!(
            direct_labels(&transplanted, a.id).get(&good),
            Some(&ReplyDisplay::Unresolved)
        );
        let mut duplicate = s.clone();
        row(&mut duplicate, &a, "live", "Duplicate", json!({}));
        assert_eq!(
            direct_labels(&duplicate, a.id).get(&good),
            Some(&ReplyDisplay::Unresolved)
        );
        let group = s
            .create_owned_room("group", vec![a.id], crate::RoomMode::Manual)
            .unwrap();
        assert!(direct_labels(&s, a.id).is_empty());
        s.remove_owned_member(group, a.id).unwrap();
        assert!(
            direct_labels(&s, a.id)
                .get(&good)
                .unwrap()
                .snippet()
                .is_some()
        );
    }
}
