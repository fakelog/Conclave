//! Actual native GPUI passive observation labels. Raw synthetic provider
//! payload goes through the desktop-smoke-only pure parser; no provider
//! account, credential, HTTP/WebSocket or executable widget is involved.
use super::{DotPane, Selection, View};
use conclave::{
    Account, Delivery, Id, Message, Provider, Role, Snapshot, Store,
    dot::normalize_message_for_desktop_fixture,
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
const NEVER_RENDER: [&str; 7] = [
    "NEVER_RENDER_WIDGET_HTML",
    "NEVER_RENDER_WIDGET_ACTION",
    "NEVER_RENDER_RICH_HTML",
    "NEVER_RENDER_OPTION",
    "NEVER_RENDER_REACTION",
    "NEVER_RENDER_TOOL",
    "file-widget-fixture",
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
        "id":format!("observation-{}",a.name),"room_id":room,"role":"assistant",
        "message_metadata":{"turn_trigger":trigger,"thread_turn_id":turn},
        "content":{
            "text":text,
            "attachments":[{"type":"widget","attachment_id":"widget-fixture","file_id":"file-widget-fixture",
                "html":"<script>NEVER_RENDER_WIDGET_HTML</script>",
                "action":"NEVER_RENDER_WIDGET_ACTION","url":"https://invalid.invalid/widget"}],
            "richWidgets":[{"kind":"html","html":"NEVER_RENDER_RICH_HTML"}],
            "options":[{"label":"NEVER_RENDER_OPTION","command":"no"}],
            "reactions":[{"label":"NEVER_RENDER_REACTION"}],
            "tools":[{"name":"NEVER_RENDER_TOOL"}]
        }
    });
    let m = normalize_message_for_desktop_fixture(&raw, room).unwrap();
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
        assert!(view.read(cx).selection == Selection::Account(aid));
        assert_eq!(view.read(cx).status, status);
        assert!(view.read(cx).busy.is_empty());
        assert_eq!(std::fs::read(&path).unwrap(), durable);

        window.click(button("room", owner), cx);
        assert!(view.read(cx).selection == Selection::Room(owner));
        assert!(window.find(button("chat-message", group_id)).visible());
        assert!(window.try_find(button("chat-message", source_id)).is_none());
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
