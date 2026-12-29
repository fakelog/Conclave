//! Actual native GPUI passive observation labels. Raw synthetic provider
//! payload goes through the desktop-smoke-only pure parser; no provider
//! account, credential, HTTP/WebSocket or executable widget is involved.
use super::{DotPane, Selection, View};
use conclave::{
    Account, Delivery, Id, Message, Provider, Role, Snapshot, Store,
    dot::verified_message_for_desktop_fixture,
    dot_celsius::{CelsiusEvent, CelsiusObservation},
    room::RoomMode,
    room_async_projection::RoomProjection,
};
use gpui_kit::{
    AppContext as _, Bounds, Entity, SharedString, WindowBounds, WindowOptions,
    base::test_support::{snapshots, texts},
    component::{Theme, ThemeMode},
    px, size,
    test::TestWindowExt,
};
use serde_json::json;
use std::{cell::RefCell, rc::Rc, sync::Arc};

const DIRECT_TEXT: &str = "Synthetic direct observation, text only.";
const GROUP_TEXT: &str = "Synthetic group observation, text only.";
const DIRECT_LABELS: [&str; 3] = [
    "Observed turn trigger: aeon_transplant",
    "Observed thread turn ID: turn-fixture-direct",
    "Unsupported widget attachment entries: 1 (not rendered)",
];
const NEVER_RENDER: [&str; 10] = [
    "NEVER_RENDER_WIDGET_HTML",
    "NEVER_RENDER_WIDGET_ACTION",
    "NEVER_RENDER_RICH_HTML",
    "NEVER_RENDER_OPTION",
    "NEVER_RENDER_REACTION",
    "NEVER_RENDER_TOOL",
    "file-widget-fixture",
    "NEVER_RENDER_CARD_VALUE",
    "NEVER_RENDER_CARD_REQUEST",
    "NEVER_RENDER_CARD_META",
];

#[test]
fn native_dot_observation_metadata_offscreen_window() {
    std::thread::Builder::new()
        .name("conclave-dot-observation-fixture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_observation)
        .unwrap()
        .join()
        .unwrap();
}
fn account(suffix: &str) -> Account {
    let mut a = Account::new(suffix, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    a.remote_profile = Some(format!("profile-{suffix}"));
    a.remote_room = Some(format!("room-{suffix}"));
    a
}
fn observed(a: &Account, text: &str, trigger: &str, turn: &str) -> Message {
    let room = a.remote_room.as_deref().unwrap();
    let raw = json!({
        "id":format!("observation-{}",a.name),"room_id":room,"role":"user","account_user_id":"fixture-dot-member",
        "message_metadata":{"turn_trigger":trigger,"thread_turn_id":turn},
        "content":{
            "text":text,
            "attachments":[{"type":"widget","attachment_id":"widget-fixture","file_id":"file-widget-fixture",
                "html":"<script>NEVER_RENDER_WIDGET_HTML</script>",
                "action":"NEVER_RENDER_WIDGET_ACTION","url":"https://invalid.invalid/widget"}],
            "richWidgets":[{"kind":"html","html":"NEVER_RENDER_RICH_HTML"}],
            "options":[{"label":"NEVER_RENDER_OPTION","command":"no"}],
            "reactions":[{"label":"NEVER_RENDER_REACTION"}],
            "tools":[{"name":"NEVER_RENDER_TOOL"}],
            "elicitation":{
                "request_id":"NEVER_RENDER_CARD_REQUEST","thread_id":"fixture-thread","status":"pending",
                "params":{"threadId":"fixture-thread","mode":"form","message":format!("Choose display option for {}?",a.name),
                    "_meta":{"reason":"NEVER_RENDER_CARD_META"},
                    "requestedSchema":{"type":"object","properties":{"choice":{"type":"string",
                        "enum":["NEVER_RENDER_CARD_VALUE","https://invalid.invalid/hidden"],"enumNames":["First label","Second label"]}}}}
            }
        }
    });
    let m = verified_message_for_desktop_fixture(a, &raw).unwrap();
    assert_eq!(m.role, Role::Assistant);
    assert_eq!(m.delivery, Delivery::Accepted);
    assert!(!m.final_deliverable);
    assert!(m.dot_attachments.is_empty());
    assert_eq!(
        m.dot_observation
            .as_ref()
            .unwrap()
            .unsupported_widget_entries,
        Some(1)
    );
    let encoded = serde_json::to_string(&m).unwrap();
    for excluded in NEVER_RENDER {
        assert!(!encoded.contains(excluded));
    }
    assert!(!encoded.contains("invalid.invalid"));
    m
}
fn node(message: Id, index: usize) -> SharedString {
    SharedString::from(format!("dot-observation-label-{message}-{index}"))
}
fn button(prefix: &str, id: Id) -> SharedString {
    SharedString::from(format!("{prefix}-{id}"))
}
// Fresh Direct navigation opens at the latest rows. Explicitly reveal
// the exact older local fixture through the existing unfiltered Find path.
fn reveal_old_row(
    view: &Entity<View>,
    account: Id,
    target: Id,
    query: &str,
    w: &mut gpui_kit::Window,
    cx: &mut gpui_kit::App,
) {
    view.update(cx, |v, cx| {
        assert!(v.direct_search.is_none());
        v.toggle_direct_search(account, w, cx);
        v.direct_search_query
            .update(cx, |input, cx| input.set_value(query.to_owned(), w, cx));
        v.direct_search_changed(cx);
        assert_eq!(v.direct_search.as_ref().unwrap().selected, Some(target));
    });
    w.render_frame(cx);
    view.update(cx, |v, cx| v.toggle_direct_search(account, w, cx));
    w.render_frame(cx);
    assert!(w.find(button("chat-message", target)).visible());
}
fn exercise_observation() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let store = Store::new(path.clone()).lock().unwrap();
    let mut data = Snapshot::default();
    let a = account("direct");
    let b = account("group");
    let (aid, bid) = (a.id, b.id);
    data.add_account(a.clone()).unwrap();
    data.add_account(b.clone()).unwrap();
    let direct = observed(&a, DIRECT_TEXT, "aeon_transplant", "turn-fixture-direct");
    let mid = direct.id;
    data.append(aid, direct).unwrap();
    let owner = data
        .create_owned_room("Synthetic group", vec![bid], RoomMode::Manual)
        .unwrap();
    let joined = data.rooms[0].member_epoch(bid).unwrap().joined_at_ms;
    let pin = RoomProjection::capture(&data, bid, owner, joined).unwrap();
    let mut group_source = observed(
        &b,
        GROUP_TEXT,
        "group_fixture_trigger",
        "turn-fixture-group",
    );
    group_source.created_at_ms = joined + 1;
    let source_id = group_source.id;
    let event = CelsiusObservation {
        account: bid,
        profile: b.remote_profile.clone().unwrap(),
        room: b.remote_room.clone().unwrap(),
        event: CelsiusEvent::Message {
            message: Box::new(group_source),
            update: false,
        },
    };
    assert_eq!(pin.merge_celsius(&mut data, event).unwrap().group.added, 1);
    let group_id = data.rooms[0].messages[0].id;
    assert!(data.messages(bid)[0].dot_observation.is_some());
    assert!(data.rooms[0].messages[0].dot_observation.is_none());
    store.save(&data).unwrap();
    let durable = std::fs::read(&path).unwrap();

    let view_cell = Rc::new(RefCell::new(None::<Entity<View>>));
    let capture = view_cell.clone();
    let mut cx = gpui_kit::HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(gpui_kit::assets::Assets),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(gpui_kit::init);
    cx.update(|cx| Theme::change(ThemeMode::Light, None, cx));
    let opening = cx.update(move |cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Default::default(),
                    size: size(px(1400.), px(1000.)),
                })),
                focus: false,
                show: false,
                ..Default::default()
            },
            cx,
            move |window, cx| {
                let view = cx.new(move |cx| View::new(store, data, window, cx));
                *capture.borrow_mut() = Some(view.clone());
                view
            },
        )
    });
    cx.run_until_parked();
    let handle = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = view_cell.borrow_mut().take().unwrap();
    cx.update_window(handle, |_, window, cx| {
        // Force a newly painted frame rather than GPUI-fast retained text.
        window.set_view_retention(false);
        window.render_frame(cx);
        window.click(button("account", aid), cx);
        if window.try_find("dot-pane-Chat").is_none() {
            window.click("workbench-category-Overview", cx);
        }
        crate::reveal_inspector_section(window, "dot-pane-Chat", cx);
        crate::open_inspector_section(window, "dot-pane-Chat", cx);
        assert!(view.read(cx).selection == Selection::Account(aid));
        assert!(view.read(cx).dot_pane == DotPane::Chat);
        assert!(window.find(button("chat-message", mid)).visible());
        window.render_frame(cx);
        let painted = texts(window);
        for (i, label) in DIRECT_LABELS.into_iter().enumerate() {
            let target = node(mid, i);
            let element = window.find(target.clone());
            assert!(element.visible());
            assert!(
                element.role().is_none(),
                "metadata label became interactive: {element:?}"
            );
            assert!(element.focused().is_none());
            assert!(
                painted.iter().any(|t| t.visible()
                    && !t.is_alternative()
                    && t.text() == label
                    && t.path().contains(&target.clone().into())),
                "missing exact painted label {label}: {painted:?}"
            );
        }
        assert!(window.try_find(node(mid, 3)).is_none());
        let card = window.find(button("dot-elicitation", mid));
        assert!(card.visible());
        assert!(card.role().is_none());
        assert!(card.focused().is_none());
        for expected in [
            "Single-choice request • reported pending (read only)",
            "Choose display option for direct?",
            "Option: First label",
            "Option: Second label",
            "No response or action can be submitted here. Use ChatGPT.",
        ] {
            assert!(
                painted
                    .iter()
                    .any(|t| t.text() == expected && t.path().starts_with(card.path())),
                "missing passive card label: {expected}"
            );
        }

        for forbidden in NEVER_RENDER {
            assert!(!painted.iter().any(|t| t.text().contains(forbidden)));
        }
        assert!(
            !painted
                .iter()
                .any(|t| t.text().contains("invalid.invalid/widget"))
        );
        let bubble = window.find(button("chat-message", mid));
        // All observed descendants of this direct message are passive, not
        // buttons/links/chips. No hidden widget controls were instantiated.
        assert!(
            snapshots(window)
                .iter()
                .filter(|e| e.path().starts_with(bubble.path()))
                .all(|e| e.role().is_none())
        );
        let status = view.read(cx).status.clone();
        window.click(node(mid, 2), cx);
        window.click(button("dot-elicitation", mid), cx);
        assert!(view.read(cx).selection == Selection::Account(aid));
        assert_eq!(view.read(cx).status, status);
        assert!(view.read(cx).busy.is_empty());
        assert_eq!(std::fs::read(&path).unwrap(), durable);
        // A synthetic unsupported observation is a fixed inert label, not
        // fallback options or a control. Restore the original local view.
        let saved=view.read(cx).data.clone();
        view.update(cx,|v,cx|{
            v.data.conversations.get_mut(&aid).unwrap().messages[0]
                .dot_observation.as_mut().unwrap().elicitation=Some(conclave::dot_elicitation::PassiveElicitation::Unsupported);
            cx.notify();
        });
        window.render_frame(cx);
        let painted=texts(window);
        assert!(painted.iter().any(|t|t.text()=="Unsupported interactive request (not rendered; use ChatGPT)."));
        assert!(!painted.iter().any(|t|t.text()=="Option: First label"));
        assert!(window.find(button("dot-elicitation",mid)).role().is_none());
        assert!(view.read(cx).busy.is_empty());
        view.update(cx,|v,cx|{v.data=saved;cx.notify();});
        window.render_frame(cx);

        window.click(button("room", owner), cx);
        assert!(view.read(cx).selection == Selection::Room(owner));
        assert!(window.find(button("chat-message", group_id)).visible());
        assert!(window.try_find(button("chat-message", source_id)).is_none());
        assert!(
            window
                .try_find(button("dot-elicitation", group_id))
                .is_none()
        );
        assert!(
            window
                .try_find(button("dot-elicitation", source_id))
                .is_none()
        );
        window.render_frame(cx);
        let painted = texts(window);
        assert!(
            painted
                .iter()
                .any(|t| t.visible() && t.text() == GROUP_TEXT),
            "group body text not painted: {painted:?}"
        );
        for i in 0..3 {
            assert!(window.try_find(node(group_id, i)).is_none());
            assert!(window.try_find(node(source_id, i)).is_none());
        }
        for forbidden in NEVER_RENDER.into_iter().chain([
            "Observed turn trigger:",
            "Observed thread turn ID:",
            "Unsupported widget attachment entries:",
            "group_fixture_trigger",
            "turn-fixture-group",
            "Choose display option for group?",
            "Option: First label",
            "Single-choice request",
        ]) {
            assert!(!painted.iter().any(|t| t.text().contains(forbidden)));
        }
        assert!(
            view.read(cx).data.rooms[0].messages[0]
                .dot_observation
                .is_none()
        );
        assert!(
            view.read(cx).data.messages(bid)[0]
                .dot_observation
                .is_some()
        );
        assert!(view.read(cx).data.rooms[0].queue.is_empty());
        assert!(view.read(cx).data.rooms[0].active.is_none());
        assert!(view.read(cx).credentials.is_empty());
        assert!(view.read(cx).busy.is_empty());
        assert!(view.read(cx).dot_watch.is_none());
        assert!(view.read(cx).dot_live.is_none());
        assert_eq!(std::fs::read(&path).unwrap(), durable);

        // Capture the actual direct label view, not a mock or generated image.
        window.click(button("account", aid), cx);
        if window.try_find("dot-pane-Chat").is_none() {
            window.click("workbench-category-Overview", cx);
        }
        crate::reveal_inspector_section(window, "dot-pane-Chat", cx);
        crate::open_inspector_section(window, "dot-pane-Chat", cx);
        assert!(window.find(node(mid, 2)).visible());
        assert!(view.read(cx).group_watch.is_none());
    })
    .unwrap();
    cx.run_until_parked();
    let output = cx
        .capture_screenshot(handle)
        .expect("real WGPU passive observation frame");
    assert!(output.pixels().any(|p| p.0 != output.get_pixel(0, 0).0));
    if let Some(path) = std::env::var_os("CONCLAVE_OBSERVATION_SMOKE_SCREENSHOT") {
        output.save(path).unwrap();
    }
    println!(
        "Native direct Dot observation: exact painted passive labels, raw widgets/actions absent, pointer click inert, group copy strips hints; no credentials or provider connection"
    );
}

#[test]
fn native_remote_deletion_current_transcripts_offscreen() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_remote_deletion)
        .unwrap()
        .join()
        .unwrap();
}
fn exercise_remote_deletion() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let a = account("direct-deleted");
    let b = account("group-deleted");
    let c = account("group-peer");
    let (aid, bid, cid) = (a.id, b.id, c.id);
    for account in [&a, &b, &c] {
        data.add_account(account.clone()).unwrap();
    }
    let mut direct = observed(
        &a,
        "Secret direct tombstone fixture",
        "secret-direct-trigger",
        "direct-fixture-turn",
    );
    direct
        .dot_attachments
        .push(conclave::dot::RemoteAttachment {
            attachment_id: Some("fixture-attachment".into()),
            file_id: Some("file_fixture-deleted".into()),
            name: Some("PRIVATE-attachment.txt".into()),
            mime_type: Some("text/plain".into()),
        });
    let mid = direct.id;
    data.append(aid, direct.clone()).unwrap();
    for n in 0..(super::virtual_direct::VIRTUAL_THRESHOLD + 1) {
        data.append(
            aid,
            Message::new(
                Role::Assistant,
                format!("Fixture filler {n}"),
                None,
                Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
    }
    let owner = data
        .create_owned_room("Deleted group fixture", vec![bid, cid], RoomMode::Manual)
        .unwrap();
    let joined = data.rooms[0].member_epoch(bid).unwrap().joined_at_ms;
    let pin = RoomProjection::capture(&data, bid, owner, joined).unwrap();
    let mut source = observed(
        &b,
        "Secret group tombstone fixture",
        "secret-group-trigger",
        "group-fixture-turn",
    );
    source.created_at_ms = joined + 1;
    let event = CelsiusObservation {
        account: bid,
        profile: b.remote_profile.clone().unwrap(),
        room: b.remote_room.clone().unwrap(),
        event: CelsiusEvent::Message {
            message: Box::new(source.clone()),
            update: false,
        },
    };
    assert_eq!(pin.merge_celsius(&mut data, event).unwrap().group.added, 1);
    let group_id = data.rooms[0].messages[0].id;
    store.save(&data).unwrap();
    let mut encoded = serde_json::to_value(&data).unwrap();
    encoded["dot_tombstones"] = json!({"rows":[
        {"scope":{"account":aid,"profile":a.remote_profile,"room":a.remote_room,"workspace":null},"remote_id":direct.remote_id,"deleted_at_ms":joined+2},
        {"scope":{"account":bid,"profile":b.remote_profile,"room":b.remote_room,"workspace":null},"remote_id":source.remote_id,"deleted_at_ms":joined+2}
    ]});
    let updated: Snapshot = serde_json::from_value(encoded).unwrap();
    assert!(
        updated
            .dot_message_deleted_at(aid, direct.remote_id.as_deref().unwrap())
            .is_some()
    );
    assert!(
        updated
            .dot_group_message_deleted_at(owner, group_id)
            .is_some()
    );
    let cell = Rc::new(RefCell::new(None::<Entity<View>>));
    let capture = cell.clone();
    let mut cx = gpui_kit::HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(gpui_kit::assets::Assets),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(gpui_kit::init);
    cx.update(|cx| Theme::change(ThemeMode::Light, None, cx));
    let opening = cx.update(move |cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Default::default(),
                    size: size(px(1400.), px(1000.)),
                })),
                focus: false,
                show: false,
                ..Default::default()
            },
            cx,
            move |w, cx| {
                let v = cx.new(move |cx| View::new(store, data, w, cx));
                *capture.borrow_mut() = Some(v.clone());
                v
            },
        )
    });
    cx.run_until_parked();
    let handle = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = cell.borrow_mut().take().unwrap();
    cx.update_window(handle, |_, w, cx| {
        w.set_view_retention(false);
        w.render_frame(cx);
        w.click(button("account", aid), cx);
        assert!(view.read(cx).virtual_direct.is_some());
        w.render_frame(cx);
        reveal_old_row(&view, aid, mid, "Secret direct tombstone fixture", w, cx);
        assert!(w.find(button("chat-message", mid)).visible());
        assert!(w.try_find(button("dot-elicitation", mid)).is_some());
        assert!(w.try_find(button("direct-copy-message", mid)).is_some());
        assert!(w.try_find(button("direct-share-message", mid)).is_some());
        let copy_pin = view.update(cx, |v, cx| {
            let action = v.direct_copy_action(aid, cx).unwrap();
            action
                .pin(v.data.messages(aid).iter().find(|m| m.id == mid).unwrap())
                .unwrap()
        });
        assert!(
            texts(w)
                .iter()
                .any(|t| t.text().contains("Secret direct tombstone fixture"))
        );
        view.update(cx, |v, cx| {
            v.data = updated;
            cx.notify();
        });
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
            "deletion-copy sentinel".into(),
        ));
        view.update(cx, |v, cx| {
            assert!(!v.copy_direct_message(&copy_pin, w, cx))
        });
        assert_eq!(
            cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
            Some("deletion-copy sentinel")
        );
        for disabled in [false, true] {
            view.update(cx, |v, cx| {
                v.virtual_direct_disabled = disabled;
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.find(button("chat-message", mid)).visible());
            let painted = texts(w);
            assert!(
                painted
                    .iter()
                    .any(|t| t.text().contains("Remote message deleted"))
            );
            assert!(!painted.iter().any(|t| {
                t.text().contains("Secret direct tombstone fixture")
                    || t.text().contains("secret-direct-trigger")
                    || t.text().contains("PRIVATE-attachment.txt")
                    || t.text()
                        .contains("Choose display option for direct-deleted?")
                    || t.text().contains("Option: First label")
            }));
            assert!(w.try_find(button("dot-elicitation", mid)).is_none());
            assert!(w.try_find(button("direct-copy-message", mid)).is_none());
            assert!(w.try_find(button("direct-share-message", mid)).is_none());
            assert!(
                super::current_direct_message_hits(
                    &view.read(cx).data,
                    aid,
                    "Secret direct tombstone fixture"
                )
                .is_empty()
            );
        }
        assert!(
            view.read(cx)
                .data
                .dot_download_target(aid, "observation-direct-deleted", "file_fixture-deleted")
                .is_err()
        );
        w.click(button("room", owner), cx);
        w.render_frame(cx);
        let painted = texts(w);
        assert!(w.find(button("chat-message", group_id)).visible());
        assert!(
            painted
                .iter()
                .any(|t| t.text().contains("Remote message deleted"))
        );
        assert!(
            !painted
                .iter()
                .any(|t| t.text().contains("Secret group tombstone fixture"))
        );
        assert!(w.try_find(button("group-copy-reply", group_id)).is_none());
        assert!(
            w.try_find(SharedString::from(format!("forward-{group_id}-{cid}")))
                .is_none()
        );
        assert_eq!(
            view.read(cx).data.messages(aid)[0].text,
            "Secret direct tombstone fixture"
        );
        assert_eq!(
            view.read(cx).data.rooms[0].messages[0].text,
            "Secret group tombstone fixture"
        );
        assert!(view.read(cx).credentials.is_empty());
        assert!(view.read(cx).busy.is_empty());
    })
    .unwrap();
}

#[test]
fn native_verified_reply_quote_scope_and_tombstone() {
    std::thread::Builder::new()
        .name("reply-quote-smoke".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_reply_quote)
        .unwrap()
        .join()
        .unwrap();
}
fn exercise_reply_quote() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let store = Store::new(path.clone()).lock().unwrap();
    let mut data = Snapshot::default();
    let a = account("reply-direct");
    let b = account("reply-group");
    let aid = a.id;
    let bid = b.id;
    data.add_account(a.clone()).unwrap();
    data.add_account(b.clone()).unwrap();
    let target=verified_message_for_desktop_fixture(&a,&json!({"id":"target-local","room_id":a.remote_room,"account_user_id":"fixture-human","text":"Exact local target phrase"})).unwrap();
    let source=verified_message_for_desktop_fixture(&a,&json!({"id":"reply-local","room_id":a.remote_room,"account_user_id":"fixture-dot-member","text":"Visible assistant reply","reply_to":{"message_id":"target-local"}})).unwrap();
    let target_id = target.id;
    let source_id = source.id;
    data.append(aid, target).unwrap();
    data.append(aid, source).unwrap();
    for n in 0..=super::virtual_direct::VIRTUAL_THRESHOLD {
        data.append(
            aid,
            Message::new(
                Role::Assistant,
                format!("Synthetic filler {n}"),
                None,
                Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
    }
    let group = data
        .create_owned_room("Group reply fixture", vec![bid], RoomMode::Manual)
        .unwrap();
    let joined = data.rooms[0].member_epoch(bid).unwrap().joined_at_ms;
    let group_target=verified_message_for_desktop_fixture(&b,&json!({"id":"target-local","room_id":b.remote_room,"account_user_id":"fixture-human","text":"Private group target phrase"})).unwrap();
    data.append(bid, group_target).unwrap();
    let mut group_source=verified_message_for_desktop_fixture(&b,&json!({"id":"group-reply","room_id":b.remote_room,"account_user_id":"fixture-dot-member","text":"Group visible reply","reply_to":{"message_id":"target-local"}})).unwrap();
    group_source.created_at_ms = joined + 1;
    let projected = RoomProjection::capture(&data, bid, group, joined).unwrap();
    let event = CelsiusObservation {
        account: bid,
        profile: b.remote_profile.clone().unwrap(),
        room: b.remote_room.clone().unwrap(),
        event: CelsiusEvent::Message {
            message: Box::new(group_source),
            update: false,
        },
    };
    assert_eq!(
        projected
            .merge_celsius(&mut data, event)
            .unwrap()
            .group
            .added,
        1
    );
    let group_id = data.rooms[0].messages[0].id;
    assert!(data.rooms[0].messages[0].dot_observation.is_none());
    store.save(&data).unwrap();
    let durable = std::fs::read(&path).unwrap();
    let cell = Rc::new(RefCell::new(None::<Entity<View>>));
    let capture = cell.clone();
    let mut cx = gpui_kit::HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(gpui_kit::assets::Assets),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(gpui_kit::init);
    let opening = cx.update(move |cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Default::default(),
                    size: size(px(1400.), px(1000.)),
                })),
                focus: false,
                show: false,
                ..Default::default()
            },
            cx,
            move |w, cx| {
                let v = cx.new(move |cx| View::new(store, data, w, cx));
                *capture.borrow_mut() = Some(v.clone());
                v
            },
        )
    });
    cx.run_until_parked();
    let handle = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = cell.borrow_mut().take().unwrap();
    cx.update_window(handle,|_,w,cx|{
        w.set_view_retention(false);w.render_frame(cx);
        w.click(button("account",aid),cx);w.render_frame(cx);
        assert!(view.read(cx).virtual_direct.is_some());
        reveal_old_row(&view, aid, source_id, "Visible assistant reply", w, cx);
        let reply=button("dot-reply",source_id);
        let card=w.find(reply.clone());
        assert!(card.visible()&&card.role().is_none()&&card.focused().is_none());
        let quote_text=|w:&gpui_kit::Window,text:&str|texts(w).iter().any(|t|t.text()==text&&t.path().contains(&reply.clone().into()));
        assert!(quote_text(w,"Reply to a local message"));
        assert!(quote_text(w,"Exact local target phrase"));
        let before=view.read(cx).status.clone();w.click(reply.clone(),cx);
        assert_eq!(view.read(cx).status,before);
        assert!(view.read(cx).busy.is_empty());
        // Exact target changes while source stays byte-identical: virtual
        // row must be remeasured/repainted with new derived local quote.
        view.update(cx,|v,cx|{
            v.data.conversations.get_mut(&aid).unwrap().messages.iter_mut().find(|m|m.id==target_id).unwrap().text="Revised local target phrase".into();
            cx.notify();
        });
        w.render_frame(cx);
        assert!(quote_text(w,"Revised local target phrase"));
        assert!(!quote_text(w,"Exact local target phrase"));
        let mut encoded=serde_json::to_value(&view.read(cx).data).unwrap();
        let marker=|remote:&str|json!({"scope":{"account":aid,"profile":a.remote_profile,"room":a.remote_room,"workspace":null},"remote_id":remote,"deleted_at_ms":joined+2});
        encoded["dot_tombstones"]=json!({"rows":[marker("target-local")]});
        let updated:Snapshot=serde_json::from_value(encoded.clone()).unwrap();updated.validate().unwrap();
        view.update(cx,|v,cx|{v.data=updated;cx.notify();});
        for disabled in [false,true]{
            view.update(cx,|v,cx|{v.virtual_direct_disabled=disabled;cx.notify();});
            w.render_frame(cx);
            assert!(quote_text(w,"Reply target unavailable in this local chat"));
            assert!(!quote_text(w,"Revised local target phrase"));
        }
        encoded["dot_tombstones"]["rows"].as_array_mut().unwrap().push(marker("reply-local"));
        let removed:Snapshot=serde_json::from_value(encoded).unwrap();removed.validate().unwrap();
        view.update(cx,|v,cx|{v.data=removed;cx.notify();});
        for disabled in [false,true]{
            view.update(cx,|v,cx|{v.virtual_direct_disabled=disabled;cx.notify();});
            w.render_frame(cx);
            assert!(w.find(button("chat-message",source_id)).visible());
            assert!(w.try_find(reply.clone()).is_none());
        }
        w.click(button("room",group),cx);w.render_frame(cx);
        assert!(w.find(button("chat-message",group_id)).visible());
        assert!(w.try_find(button("dot-reply",group_id)).is_none());
        assert!(texts(w).iter().all(|text|!text.text().contains("Private group target phrase")));
        assert!(view.read(cx).credentials.is_empty()&&view.read(cx).busy.is_empty());
        assert_eq!(std::fs::read(&path).unwrap(),durable);
    }).unwrap();
}

#[test]
fn native_dot_reply_selection_cancel_and_plain_send_fences() {
    for (width, height) in [(1440., 900.), (1024., 768.)] {
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(move || exercise_reply_selection(width, height))
            .unwrap()
            .join()
            .unwrap();
    }
}
fn exercise_reply_selection(width: f32, height: f32) {
    use gpui_kit::{EntityInputHandler as _, Focusable as _, component::WindowExt as _};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let store = Store::new(path.clone()).lock().unwrap();
    let mut data = Snapshot::default();
    let a = account("reply-selection");
    let b = account("other-selection");
    let aid = a.id;
    let bid = b.id;
    data.add_account(a.clone()).unwrap();
    data.add_account(b).unwrap();
    let retained = width < 1200.;
    let actor = if retained {
        "fixture-dot-member"
    } else {
        "fixture-human"
    };
    let message=verified_message_for_desktop_fixture(&a,&json!({"id":"target-live","room_id":a.remote_room,"account_user_id":actor,"text":"Exact reply target preview"})).unwrap();
    let target = message.id;
    data.append(aid, message).unwrap();
    for n in 0..if retained {
        super::virtual_direct::VIRTUAL_THRESHOLD + 1
    } else {
        0
    } {
        data.append(
            aid,
            Message::new(
                Role::Assistant,
                format!("Filler {n}"),
                None,
                Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
    }
    store.save(&data).unwrap();
    let before = std::fs::read(&path).unwrap();
    let cell = Rc::new(RefCell::new(None::<Entity<View>>));
    let capture = cell.clone();
    let mut cx = gpui_kit::HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(gpui_kit::assets::Assets),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(gpui_kit::init);
    let opening = cx.update(move |cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Default::default(),
                    size: size(px(width), px(height)),
                })),
                focus: false,
                show: false,
                ..Default::default()
            },
            cx,
            move |w, cx| {
                let v = cx.new(move |cx| View::new(store, data, w, cx));
                *capture.borrow_mut() = Some(v.clone());
                v
            },
        )
    });
    cx.run_until_parked();
    let handle = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = cell.borrow_mut().take().unwrap();
    cx.update_window(handle, |_, w, cx| {
        w.set_view_retention(false);
        w.render_frame(cx);
        w.click(button("account", aid), cx);
        w.render_frame(cx);
        assert_eq!(view.read(cx).virtual_direct.is_some(), retained);
        view.update(cx, |v, _| v.reply_test_forbid_dispatch = true);
        if retained {
            reveal_old_row(&view, aid, target, "Exact reply target preview", w, cx);
        }
        assert!(w.find(button("chat-message", target)).visible());
        let action = button("reply-to", target);
        assert!(w.try_find(action.clone()).is_none());
        // Local fake credential only. No enabled remote send is clicked.
        view.update(cx, |v, cx| {
            v.credentials
                .set(aid, "synthetic-local-reply-credential".into())
                .unwrap();
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.find(action.clone()).visible());
        assert_ne!(w.find(action.clone()).disabled(), Some(true));
        // Exact painted row: same UUID mutation, credential rotation,
        // a filter hiding the row, and route ABA all reject old callbacks.
        let (old_pin, old_generation) = view.update(cx, |v, cx| {
            let row = &v.data.messages(aid)[0];
            let pin = v
                .direct_copy_action(aid, cx)
                .unwrap()
                .reply_pin(row)
                .unwrap();
            (pin, v.credentials.generation(aid).unwrap())
        });
        view.update(cx, |v, cx| {
            let row = &mut v.data.conversations.get_mut(&aid).unwrap().messages[0];
            row.text = "Different text, same UUID".into();
            v.begin_dot_reply(&old_pin, old_generation, w, cx);
            assert!(!v.reply_intent_pending());
            v.data.conversations.get_mut(&aid).unwrap().messages[0].text =
                "Exact reply target preview".into();
            v.credentials
                .set(aid, "changed-local-reply-credential".into())
                .unwrap();
            v.begin_dot_reply(&old_pin, old_generation, w, cx);
            assert!(!v.reply_intent_pending());
            let generation = v.credentials.generation(aid).unwrap();
            v.toggle_direct_search(aid, w, cx);
            v.direct_search_query.update(cx, |input, cx| {
                input.set_value("No such fixture text", w, cx)
            });
            v.direct_search_changed(cx);
            v.toggle_direct_search_filter(cx);
            v.begin_dot_reply(&old_pin, generation, w, cx);
            assert!(!v.reply_intent_pending());
            v.toggle_direct_search(aid, w, cx);
            v.navigate(Selection::Account(bid), w, cx);
            v.navigate(Selection::Account(aid), w, cx);
            v.begin_dot_reply(&old_pin, generation, w, cx);
            assert!(!v.reply_intent_pending());
            cx.notify();
        });
        w.render_frame(cx);
        // The route ABA is a fresh navigation, not a retained reader anchor.
        if retained {
            reveal_old_row(&view, aid, target, "Exact reply target preview", w, cx);
        }
        w.click(action.clone(), cx);
        w.render_frame(cx);
        assert_eq!(
            view.read(cx).dot_reply_draft.as_ref().unwrap().target_id(),
            target
        );
        assert!(w.find("dot-reply-composer").visible());
        assert!(w.find(action.clone()).disabled() == Some(true));
        w.input("My unsent reply", cx);
        w.render_frame(cx);
        assert_eq!(
            view.read(cx).composer.read(cx).value().as_ref(),
            "My unsent reply"
        );
        assert_eq!(w.find("send").disabled(), Some(true));
        assert_eq!(w.find("queue-locally").disabled(), Some(true));
        assert_eq!(w.find("chat-attach-image").disabled(), Some(true));
        assert!(view.read(cx).composer_drop_pin(aid, cx).is_none());
        assert_ne!(w.find("dot-reply-send").disabled(), Some(true));
        assert!(
            texts(w)
                .iter()
                .any(|t| t.text() == "Exact reply target preview"
                    && t.path().contains(&"dot-reply-preview".into()))
        );
        // Even old handler invocations cannot bypass reviewed reply intent.
        view.update(cx, |v, cx| {
            v.send_account(aid, w, cx);
            v.enqueue_unsent(aid, w, cx);
        });
        assert!(view.read(cx).busy.is_empty());
        assert_eq!(std::fs::read(&path).unwrap(), before);
        w.click(button("account", bid), cx);
        assert!(view.read(cx).selection == Selection::Account(aid));
        let old_review = view.read(cx).dot_reply_review;
        let old_caption = super::reply_send::reply_caption_digest("My unsent reply");
        w.click("dot-reply-cancel", cx);
        w.render_frame(cx);
        assert!(!view.read(cx).reply_intent_pending());
        assert_eq!(
            view.read(cx).composer.read(cx).value().as_ref(),
            "My unsent reply"
        );
        assert_ne!(w.find("send").disabled(), Some(true));
        w.click(action.clone(), cx);
        w.render_frame(cx);
        view.update(cx, |v, cx| {
            let review = v.dot_reply_review;
            assert_ne!(review, old_review); // even the same target and caption
            assert!(v.reply_confirmation_current(aid, review, old_caption, cx));
            v.cancel_dot_reply(old_review, w, cx);
            assert!(!v.keyboard_cancel_dot_reply(aid, old_review.unwrap(), w, cx));
            v.send_dot_reply(aid, old_review, old_caption, w, cx);
            assert_eq!(v.dot_reply_review, review);
            assert!(v.reply_intent_pending());
            v.composer
                .update(cx, |input, cx| input.set_value("Edited after paint", w, cx));
            v.send_dot_reply(aid, review, old_caption, w, cx);
            assert_eq!(v.dot_reply_review, review);
            assert_eq!(v.composer.read(cx).value().as_ref(), "Edited after paint");
            assert!(v.busy.is_empty());
            v.composer
                .update(cx, |input, cx| input.set_value("My unsent reply", w, cx));
            v.toggle_direct_search(aid, w, cx);
            assert!(!v.keyboard_cancel_dot_reply(aid, review.unwrap(), w, cx));
            cx.notify();
        });
        w.render_frame(cx);
        // Find owns Escape when its query has focus, not the reply composer.
        assert!(view.read(cx).direct_search.is_some());
        w.press("escape", cx);
        w.render_frame(cx);
        assert!(view.read(cx).direct_search.is_none());
        assert!(view.read(cx).reply_intent_pending());
        let review = view.read(cx).dot_reply_review.unwrap();

        // An actual covering Kit dialog owns the key and the old composer
        // action cannot cancel its underlying reply.
        let covering = w.open_dialog(cx, |dialog, _, _| dialog.title("Synthetic covering dialog"));
        view.update(cx, |v, cx| {
            assert!(!v.keyboard_cancel_dot_reply(aid, review, w, cx));
        });
        w.render_frame(cx);
        w.press("escape", cx);
        w.render_frame(cx);
        assert!(view.read(cx).reply_intent_pending());
        w.close_dialog_by_id(covering, cx);

        // Multiline stock Textarea supports extra cursors. The first Escape
        // collapses them, never the quote.
        view.update(cx, |v, cx| {
            v.composer.read(cx).focus_handle(cx).focus(w, cx);
            v.composer.update(cx, |input, cx| {
                input.set_selections(vec![(0..0, false), (3..3, false)], cx);
                assert_eq!(input.selections().len(), 2);
            });
            cx.notify();
        });
        w.render_frame(cx);
        w.press("escape", cx);
        w.render_frame(cx);
        assert_eq!(view.read(cx).composer.read(cx).selections().len(), 1);
        assert_eq!(view.read(cx).dot_reply_review, Some(review));
        w.press("escape", cx);
        w.render_frame(cx);
        assert!(!view.read(cx).reply_intent_pending());
        assert_eq!(
            view.read(cx).composer.read(cx).value().as_ref(),
            "My unsent reply"
        );
        w.click(action.clone(), cx);
        w.render_frame(cx);
        let review = view.read(cx).dot_reply_review.unwrap();

        // First Escape with marked text belongs to stock Input. Reuse the
        // identical literal text so IME cancellation cannot change the draft.
        view.update(cx, |v, cx| {
            v.composer.read(cx).focus_handle(cx).focus(w, cx);
            let text = "My unsent reply";
            v.composer.update(cx, |input, cx| {
                input.replace_and_mark_text_in_range(
                    Some(0..text.len()),
                    text,
                    Some(0..text.len()),
                    w,
                    cx,
                );
                assert!(input.is_composing());
            });
            cx.notify();
        });
        w.render_frame(cx);
        w.press("escape", cx);
        w.render_frame(cx);
        assert!(!view.read(cx).composer.read(cx).is_composing());
        assert_eq!(view.read(cx).dot_reply_review, Some(review));
        assert_eq!(
            view.read(cx).composer.read(cx).value().as_ref(),
            "My unsent reply"
        );
        w.press("escape", cx);
        w.render_frame(cx);
        assert!(!view.read(cx).reply_intent_pending());
        assert_eq!(
            view.read(cx).composer.read(cx).value().as_ref(),
            "My unsent reply"
        );
        assert!(view.read(cx).busy.is_empty());
        assert_eq!(std::fs::read(&path).unwrap(), before);

        // A stale quote can still be explicitly cancelled, without requiring
        // current send admission or falling through to plain Send.
        w.click(action, cx);
        w.render_frame(cx);
        view.update(cx, |v, cx| {
            v.credentials
                .set(aid, "replacement-fixture-token".into())
                .unwrap();
            cx.notify();
        });
        w.render_frame(cx);
        assert!(view.read(cx).reply_intent_pending());
        assert_eq!(w.find("dot-reply-send").disabled(), Some(true));
        assert_eq!(w.find("send").disabled(), Some(true));
        assert!(w.try_find("dot-reply-preview").is_none());
        view.update(cx, |v, cx| {
            v.composer.read(cx).focus_handle(cx).focus(w, cx)
        });
        w.press("escape", cx);
        w.render_frame(cx);
        assert!(!view.read(cx).reply_intent_pending());
        assert_eq!(
            view.read(cx).composer.read(cx).value().as_ref(),
            "My unsent reply"
        );
        assert!(view.read(cx).busy.is_empty());
        assert_eq!(std::fs::read(&path).unwrap(), before);
    })
    .unwrap();
}
