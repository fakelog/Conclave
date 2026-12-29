//! Bounded local Media inspector rows, not attachment download authority.
use crate::{Delivery, Id, Snapshot, dot::RemoteAttachment};

pub type KnownRow<'a> = (&'a str, &'a str, &'a RemoteAttachment, Id);
pub type PartRow<'a> = (Id, &'a str, &'a RemoteAttachment);

/// The independently capped lists preserve reverse message order and original
/// attachment order. Unknown deliveries can still expose observed known IDs.
/// Click-time route, credential, row and worker checks remain separate.
#[derive(Debug, PartialEq, Eq)]
pub struct MediaRows<'a> {
    pub known: Vec<KnownRow<'a>>,
    pub parts: Vec<PartRow<'a>>,
}

pub fn observed_media_rows(state: &Snapshot, id: Id) -> MediaRows<'_> {
    observed_media_rows_with(state, id, {
        let deleted = std::cell::OnceCell::new();
        move |remote| {
            deleted
                .get_or_init(|| state.dot_direct_deletion_index(id))
                .contains(remote)
        }
    })
}

fn observed_media_rows_with(
    state: &Snapshot,
    id: Id,
    deleted: impl Fn(&str) -> bool,
) -> MediaRows<'_> {
    let mut rows = MediaRows {
        known: Vec::new(),
        parts: Vec::new(),
    };
    for m in state.messages(id).iter().rev() {
        if rows.known.len() == 32 && rows.parts.len() == 32 {
            break;
        }
        if m.dot_attachments.is_empty() {
            continue;
        }
        let Some(remote) = m.remote_id.as_deref() else {
            continue;
        };
        if deleted(remote) {
            continue;
        }
        let eligible_part = m.delivery == Delivery::Accepted && m.member.is_none();
        for att in &m.dot_attachments {
            if let Some(file) = att.file_id.as_deref() {
                if rows.known.len() < 32 && crate::dot::valid_id(file) {
                    rows.known.push((remote, file, att, m.id));
                }
            } else if eligible_part
                && rows.parts.len() < 32
                && att
                    .attachment_id
                    .as_deref()
                    .is_some_and(crate::dot::valid_id)
            {
                rows.parts.push((m.id, remote, att));
            }
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Account, Conversation, Message, Provider, Role, Store};

    // Keep both previous loops as an independent oracle, including the
    // placement of the tombstone checks and per-list eligibility conditions.
    fn legacy(state: &Snapshot, id: Id) -> MediaRows<'_> {
        let known = state
            .messages(id)
            .iter()
            .rev()
            .filter_map(|m| {
                m.remote_id
                    .as_deref()
                    .filter(|remote| state.dot_message_deleted_at(id, remote).is_none())
                    .map(|remote| (remote, m))
            })
            .flat_map(|(remote, m)| {
                m.dot_attachments.iter().filter_map(move |att| {
                    att.file_id
                        .as_deref()
                        .filter(|file| crate::dot::valid_id(file))
                        .map(|file| (remote, file, att, m.id))
                })
            })
            .take(32)
            .collect();
        let parts = state
            .messages(id)
            .iter()
            .rev()
            .filter(|m| m.delivery == Delivery::Accepted && m.member.is_none())
            .filter_map(|m| {
                m.remote_id
                    .as_deref()
                    .filter(|r| state.dot_message_deleted_at(id, r).is_none())
                    .map(|remote| (m, remote))
            })
            .flat_map(|(m, remote)| {
                m.dot_attachments
                    .iter()
                    .filter(|a| {
                        a.file_id.is_none()
                            && a.attachment_id.as_deref().is_some_and(crate::dot::valid_id)
                    })
                    .map(move |a| (m.id, remote, a))
            })
            .take(32)
            .collect();
        MediaRows { known, parts }
    }

    fn fixture(count: usize, markers: usize, sparse: bool) -> (Snapshot, Id) {
        let mut state = Snapshot::default();
        let mut a = Account::new(
            "Media fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        a.remote_profile = Some("media-profile".into());
        a.remote_room = Some("media-room".into());
        a.dot_account_id = Some("media-workspace".into());
        let mut other = Account::new(
            "Other fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        other.remote_profile = Some("other-profile".into());
        other.remote_room = Some("other-room".into());
        state.add_account(a.clone()).unwrap();
        state.add_account(other.clone()).unwrap();
        let mut messages = Vec::new();
        for i in 0..count {
            let has_files = !sparse || i < 4;
            let mut m = Message::new(
                if i % 5 == 0 {
                    Role::User
                } else {
                    Role::Assistant
                },
                "Local fixture".into(),
                if has_files && i % 11 == 1 {
                    Some(other.id)
                } else {
                    None
                },
                if has_files && i % 7 == 2 {
                    Delivery::Unknown
                } else {
                    Delivery::Accepted
                },
            )
            .unwrap();
            m.remote_id = Some(format!("message-{i}"));
            if has_files {
                m.dot_attachments.push(RemoteAttachment {
                    file_id: Some(format!("file_{i}")),
                    attachment_id: Some(format!("part-{i}")),
                    name: Some("fixture.txt".into()),
                    mime_type: Some("text/plain".into()),
                });
                m.dot_attachments.push(RemoteAttachment {
                    file_id: None,
                    attachment_id: Some(format!("part-{i}")),
                    name: Some("fixture-part.txt".into()),
                    mime_type: None,
                });
                m.dot_attachments.push(RemoteAttachment {
                    file_id: Some(format!("CalpicoFile_{i}")),
                    attachment_id: None,
                    name: None,
                    mime_type: None,
                });
            }
            messages.push(m);
        }
        state.conversations.insert(
            a.id,
            Conversation {
                account: a.id,
                messages,
            },
        );
        // Actual persisted tombstone schema, validated and reloaded through Store.
        let tombstones: Vec<_> = [&a, &other]
            .into_iter()
            .flat_map(|account| {
                (0..markers).map(move |i| serde_json::json!({
                "scope": {
                    "account": account.id,
                    "profile": account.remote_profile,
                    "room": account.remote_room,
                    "workspace": account.dot_account_id,
                },
                "remote_id": if i < 2 { format!("message-{i}") } else { format!("unrelated-{i}") },
                "deleted_at_ms": 1,
            }))
            })
            .collect();
        let mut value = serde_json::to_value(state).unwrap();
        value["dot_tombstones"] = serde_json::json!({"rows":tombstones});
        let state: Snapshot = serde_json::from_value(value).unwrap();
        state.validate().unwrap();
        (state, a.id)
    }

    fn round_trip(state: &Snapshot) -> (tempfile::TempDir, Store, Snapshot) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(state).unwrap();
        assert!(std::fs::metadata(store.path()).unwrap().len() <= crate::store::MAX_STORE_BYTES);
        let loaded = store.load().unwrap();
        (dir, store, loaded)
    }

    #[test]
    fn exact_independent_lists_on_persisted_history_and_route_change() {
        for sparse in [false, true] {
            let (state, id) = fixture(60, 5, sparse);
            let (_dir, store, mut loaded) = round_trip(&state);
            let baseline = std::fs::read(store.path()).unwrap();
            let rows = observed_media_rows(&loaded, id);
            assert_eq!(rows, legacy(&loaded, id));
            if !sparse {
                assert_eq!((rows.known.len(), rows.parts.len()), (32, 32));
            } else {
                assert_eq!((rows.known.len(), rows.parts.len()), (4, 1));
            }
            assert!(
                rows.known
                    .iter()
                    .all(|(r, _, _, _)| *r != "message-0" && *r != "message-1")
            );
            assert!(
                rows.parts
                    .iter()
                    .all(|(_, r, _)| *r != "message-0" && *r != "message-1")
            );
            // Current route changed: old scope's markers do not hide current rows.
            loaded.account_mut(id).unwrap().remote_room = Some("new-room".into());
            assert_eq!(observed_media_rows(&loaded, id), legacy(&loaded, id));
            if sparse {
                assert_eq!(observed_media_rows(&loaded, id).known.len(), 8);
            }
            assert_eq!(std::fs::read(store.path()).unwrap(), baseline);
        }
    }
}
