//! Borrowed, bounded row witnesses for a single Media inspector paint.
//! Never a transport target or a reusable action authorization.
use conclave::{Id, Message, Snapshot, dot_media_rows::MediaRows};
use std::collections::HashMap;

enum Match<'a> {
    Missing,
    Unique(&'a Message),
    Duplicate,
}

pub(super) struct MediaPaintRows<'a> {
    snapshot: &'a Snapshot,
    account: Id,
    rows: HashMap<&'a str, Match<'a>>,
}

impl<'a> MediaPaintRows<'a> {
    pub(super) fn capture(
        snapshot: &'a Snapshot,
        account: Id,
        projected: &MediaRows<'a>,
    ) -> Option<Self> {
        let messages = snapshot.messages(account);
        // Only the large multi-row case produced a material measured win.
        // The ordinary small/singleton path retains its exact simple scan.
        if messages.len() < 1000 {
            return None;
        }
        let mut rows: HashMap<_, _> = projected
            .known
            .iter()
            .map(|(remote, _, _, _)| *remote)
            .chain(projected.parts.iter().map(|(_, remote, _)| *remote))
            .map(|remote| (remote, Match::Missing))
            .collect();
        if rows.len() < 8 {
            return None;
        }
        for message in messages {
            if let Some(witness) = message
                .remote_id
                .as_deref()
                .and_then(|remote| rows.get_mut(remote))
            {
                *witness = match witness {
                    Match::Missing => Match::Unique(message),
                    _ => Match::Duplicate,
                };
            }
        }
        Some(Self {
            snapshot,
            account,
            rows,
        })
    }
}

/// Exact singleton lookup on the current immutable snapshot. The optional
/// witness can only answer for its own account/snapshot and requested remote
/// IDs. For ambiguous remote IDs the pair-based lookup retains its original
/// behavior (the ordinary caller also separately requires a unique core
/// download target). Every action callback passes no paint witness.
pub(super) fn observed_row<'a>(
    snapshot: &'a Snapshot,
    account: Id,
    local: Option<Id>,
    remote: &str,
    paint: Option<&MediaPaintRows<'a>>,
) -> Option<&'a Message> {
    match paint
        .filter(|paint| std::ptr::eq(snapshot, paint.snapshot) && paint.account == account)
        .and_then(|paint| paint.rows.get(remote))
    {
        Some(Match::Missing) => return None,
        Some(Match::Unique(message)) => {
            return local.is_none_or(|id| message.id == id).then_some(*message);
        }
        Some(Match::Duplicate) if local.is_none() => return None,
        _ => {}
    }
    let mut rows = snapshot.messages(account).iter().filter(|row| {
        row.remote_id.as_deref() == Some(remote) && local.is_none_or(|id| row.id == id)
    });
    let row = rows.next()?;
    rows.next().is_none().then_some(row)
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use crate::*;
    use conclave::{dot::RemoteAttachment, dot_media_rows::observed_media_rows};
    use gpui_kit::test::{TestQueryExt, TestWindowExt};
    use std::{cell::RefCell, rc::Rc};

    fn fixture(base: &Snapshot, account: Id, other: Id, count: usize) -> Snapshot {
        let mut data = base.clone();
        let mut messages = Vec::new();
        for i in 0..count {
            let mut m = Message::new(
                if i % 5 == 0 {
                    Role::User
                } else {
                    Role::Assistant
                },
                "Local fixture".into(),
                if i % 11 == 1 { Some(other) } else { None },
                if i % 7 == 2 {
                    Delivery::Unknown
                } else {
                    Delivery::Accepted
                },
            )
            .unwrap();
            m.remote_id = Some(format!("message-{i}"));
            m.dot_attachments = vec![
                RemoteAttachment {
                    file_id: Some(format!("file_{i}")),
                    attachment_id: Some(format!("known-part-{i}")),
                    name: Some("fixture.txt".into()),
                    mime_type: Some("text/plain".into()),
                },
                RemoteAttachment {
                    file_id: Some(format!("CalpicoFile_{i}")),
                    attachment_id: None,
                    name: None,
                    mime_type: None,
                },
                RemoteAttachment {
                    file_id: None,
                    attachment_id: Some(format!("part-{i}")),
                    name: Some("fixture-part.txt".into()),
                    mime_type: None,
                },
            ];
            messages.push(m);
        }
        data.conversations
            .insert(account, conclave::Conversation { account, messages });
        if count > 4 {
            let mut encoded = serde_json::to_value(&data).unwrap();
            let tombstones: Vec<_> = [account,other].into_iter().map(|id| {
                let a=data.account(id).unwrap();
                serde_json::json!({
                    "scope":{"account":id,"profile":a.remote_profile,"room":a.remote_room,"workspace":a.dot_account_id},
                    "remote_id":format!("message-{}",count-5),
                    "deleted_at_ms":1
                })
            }).collect();
            encoded["dot_tombstones"] = serde_json::json!({"rows":tombstones});
            data = serde_json::from_value(encoded).unwrap();
        }
        data.validate().unwrap();
        data
    }
    fn probe(v: &View, id: Id) -> [(usize, usize); 4] {
        let media = observed_media_rows(&v.data, id);
        let paint = MediaPaintRows::capture(&v.data, id, &media);
        [
            v.media_test_preview_equivalence(id, &media, paint.as_ref()),
            v.media_test_room_equivalence(id, &media, paint.as_ref()),
            v.media_test_account_equivalence(id, &media, paint.as_ref()),
            v.media_test_history_equivalence(id, &media, paint.as_ref()),
        ]
    }

    #[::core::prelude::v1::test]
    fn native_media_paint_scope_matches_fresh_long_and_short() {
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(exercise)
            .unwrap()
            .join()
            .unwrap();
    }
    fn exercise() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut base = Snapshot::default();
        let mut ids = Vec::new();
        for i in 0..2 {
            let mut a =
                Account::new("Fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("media-profile-{i}"));
            a.remote_room = Some(format!("media-room-{i}"));
            a.dot_account_id = Some("fixture-workspace".into());
            ids.push(a.id);
            base.add_account(a).unwrap();
        }
        let (id, other) = (ids[0], ids[1]);
        store.save(&base).unwrap();
        let initial = base.clone();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let captured = slot.clone();
        let mut app = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        app.update(gpui_kit::init);
        let opening = app.update(move |cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: size(px(1024.), px(768.)),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                move |w, cx| {
                    let v = cx.new(move |cx| View::new(store, initial, w, cx));
                    *captured.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        app.run_until_parked();
        let handle = app.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.click(SharedString::from(format!("account-{id}")), cx);
            view.update(cx, |v, cx| {
                assert!(v.open_inspector_pane(id, DotPane::Media, w, cx));
                v.inspector = true;
                v.credentials
                    .set(id, "synthetic-fixture-no-provider".into())
                    .unwrap();
                cx.notify();
            });
        })
        .unwrap();
        // Both Media pane paints use actual production buttons. Select a
        // known generic file whose exact fresh scopes are all available.
        for count in [4, 1000] {
            app.update_window(handle, |_, w, cx| {
                view.update(cx, |v, cx| {
                    v.data = fixture(&base, id, other, count);
                    let media = observed_media_rows(&v.data, id);
                    let paint = MediaPaintRows::capture(&v.data, id, &media);
                    assert_eq!(paint.is_some(), count >= 1000);
                    assert!(probe(v, id).iter().all(|(p, e)| *p > 0 && *e > 0));
                    cx.notify();
                });
                w.render_frame(cx);
                let state = view.read(cx);
                let media = observed_media_rows(&state.data, id);
                let (remote, file, _, local) = media.known[0];
                assert!(conclave::dot::account_file_id(file));
                assert_eq!(
                    state.data.messages(id).last().unwrap().remote_id.as_deref(),
                    Some(remote)
                );
                for element in [
                    "dot-download-0".to_owned(),
                    format!("room-file-preview-{local}-{file}"),
                    format!("dot-account-file-{local}-{file}"),
                    format!("history-file-save-{local}-{file}"),
                ] {
                    let button = w.find(SharedString::from(element));
                    assert_ne!(button.disabled(), Some(true));
                }
                let (local, _, att) = media.parts[0];
                let part = att.attachment_id.as_deref().unwrap();
                assert_ne!(
                    w.find(SharedString::from(format!(
                        "history-part-save-{local}-{part}"
                    )))
                    .disabled(),
                    Some(true)
                );
            })
            .unwrap();
            app.run_until_parked();
        }
        app.update_window(handle, |_, _, cx| {
            view.update(cx, |v, cx| {
                let stable = v.data.clone();
                // At 999 rows and at fewer than 8 distinct projected remote
                // IDs the same fresh fallback is used.
                v.data = fixture(&base, id, other, 999);
                let media = observed_media_rows(&v.data, id);
                assert!(MediaPaintRows::capture(&v.data, id, &media).is_none());
                v.data = stable.clone();
                for message in &mut v.data.conversations.get_mut(&id).unwrap().messages[..993] {
                    message.dot_attachments.clear();
                }
                let media = observed_media_rows(&v.data, id);
                assert!(MediaPaintRows::capture(&v.data, id, &media).is_none());
                v.data = stable.clone();
                // Duplicate remote/same pair, duplicate identity and invalid
                // roles in malformed state: no first-row authorization.
                let rows = &mut v.data.conversations.get_mut(&id).unwrap().messages;
                let mut duplicate = rows[998].clone();
                duplicate.id = Id::new_v4();
                rows.push(duplicate);
                rows.push(rows[997].clone());
                let attachment = rows[996].dot_attachments[0].clone();
                rows[996].dot_attachments.push(attachment);
                rows[995].role = Role::System;
                rows[994].remote_id = Some("unsafe bad".into());
                let media = observed_media_rows(&v.data, id);
                let paint = MediaPaintRows::capture(&v.data, id, &media).unwrap();
                let mut other_snapshot = v.data.clone();
                let changed = other_snapshot
                    .conversations
                    .get_mut(&id)
                    .unwrap()
                    .messages
                    .iter_mut()
                    .find(|row| row.remote_id.as_deref() == Some("message-999"))
                    .unwrap();
                changed.id = Id::new_v4();
                let changed_id = changed.id;
                assert_eq!(
                    observed_row(&other_snapshot, id, None, "message-999", Some(&paint))
                        .map(|row| row.id),
                    Some(changed_id)
                );
                // Both pair and remote-only probes equal the fresh lookup
                // even when the same local UUID appears elsewhere.
                for row in &v.data.messages(id)[990..] {
                    if let Some(remote) = row.remote_id.as_deref() {
                        for local in [None, Some(row.id), Some(Id::new_v4())] {
                            assert_eq!(
                                observed_row(&v.data, id, local, remote, Some(&paint))
                                    .map(|row| row.id),
                                observed_row(&v.data, id, local, remote, None).map(|row| row.id)
                            );
                        }
                    }
                }
                assert!(probe(v, id).iter().any(|(p, _)| *p > 0));
                v.data = stable.clone();
                let other_original = v.data.account(other).unwrap().clone();
                let alias_room = v.data.account(id).unwrap().remote_room.clone();
                v.data.account_mut(other).unwrap().remote_room = alias_room;
                let alias = probe(v, id);
                assert_eq!(alias[0], (0, 0));
                assert_eq!(alias[2], (0, 0));
                assert_eq!(alias[3], (0, 0));
                *v.data.account_mut(other).unwrap() = other_original;
                v.data
                    .create_owned_room("Group", vec![id], conclave::RoomMode::Manual)
                    .unwrap();
                assert_eq!(probe(v, id), [(0, 0); 4]);
                v.data = stable.clone();
                // A held exact picker blocks competing actions. Current
                // checks still take the fresh path after credential/route change.
                v.media_test_hold_room_picker(id);
                assert!(v.media_test_room_picker_current());
                assert!(probe(v, id).iter().all(|(_, e)| *e == 0));
                v.credentials
                    .set(id, "replacement-fixture-no-provider".into())
                    .unwrap();
                assert!(!v.media_test_room_picker_current());
                assert!(probe(v, id).iter().all(|(_, e)| *e == 0));
                v.room_file_save_picker = None;
                v.media_test_hold_room_picker(id);
                v.profile_switch_route_generation = Id::new_v4();
                assert!(!v.media_test_room_picker_current());
                v.room_file_save_picker = None;
                v.credentials.remove(id);
                v.data = base;
                cx.notify();
            });
        })
        .unwrap();
        app.run_until_parked();
    }
}
