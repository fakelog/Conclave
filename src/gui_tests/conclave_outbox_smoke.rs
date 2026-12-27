//! Native offscreen local-only Outbox interaction. Synthetic fixture only;
//! never install credentials, invoke a provider action, or fetch history.
use super::{DotPane, Selection, View};
use conclave::{Account, Delivery, Id, Message, Provider, Role, Snapshot, Store};
use gpui_kit::{
    AppContext as _, Bounds, Entity, ScrollDelta, SharedString, WindowBounds, WindowOptions,
    component::{Theme, ThemeMode},
    point, px, size,
    test::TestWindowExt,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[test]
fn native_dot_outbox_offscreen_window() {
    std::thread::Builder::new()
        .name("conclave-outbox-fixture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_outbox)
        .expect("outbox test thread")
        .join()
        .expect("outbox fixture completed");
}

fn account(suffix: &str) -> Account {
    let mut a = Account::new(suffix, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    a.remote_profile = Some(format!("profile-{suffix}"));
    a.remote_room = Some(format!("room-{suffix}"));
    a
}
fn user(text: &str, delivery: Delivery) -> Message {
    Message::new(Role::User, text.into(), None, delivery).unwrap()
}
fn state_id(message: Id, state: &str) -> SharedString {
    SharedString::from(format!("outbox-state-{message}-{state}"))
}
fn button(prefix: &str, id: Id) -> SharedString {
    SharedString::from(format!("{prefix}-{id}"))
}
fn exercise_outbox() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let store = Store::new(path.clone()).lock().unwrap();
    let mut data = Snapshot::default();
    let a = account("first");
    let b = account("second");
    let (aid, bid) = (a.id, b.id);
    data.add_account(a).unwrap();
    data.add_account(b).unwrap();
    let first_unknown = user("Review this uncertain delivery", Delivery::Unknown);
    let second_unknown = user("Switch account while reviewing this", Delivery::Unknown);
    let queued = user("Queued only", Delivery::Pending);
    let sending = user("Synthetic in-flight row", Delivery::Sending);
    let mut accepted = user("Accepted user ACK only", Delivery::Accepted);
    accepted.remote_id = Some("fixture-user-ack".into());
    let mut actual_reply = Message::new(
        Role::Assistant,
        "Actual assistant not in Outbox".into(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    actual_reply.remote_id = Some("fixture-real-reply".into());
    let mut group = user("Group-origin user not in direct Outbox", Delivery::Accepted);
    group.member = Some(aid);
    group.remote_id = Some("fixture-group-ack".into());
    let mut other = user("Different account's uncertain message", Delivery::Unknown);
    other.created_at_ms = 1;
    let other_id = other.id;
    let ids = (
        first_unknown.id,
        second_unknown.id,
        queued.id,
        sending.id,
        accepted.id,
        actual_reply.id,
        group.id,
    );
    for message in [
        first_unknown,
        second_unknown,
        queued,
        sending,
        accepted,
        actual_reply,
        group,
    ] {
        data.append(aid, message).unwrap();
    }
    data.append(bid, other).unwrap();
    store.save(&data).unwrap();
    // Deliberately pass the synthetic live in-memory Sending row to View,
    // not Store::load (which correctly recovers interrupted Sending to Unknown).
    let original = std::fs::read(&path).unwrap();
    let view_cell = Rc::new(RefCell::new(None::<Entity<View>>));
    let view_capture = view_cell.clone();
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
                *view_capture.borrow_mut() = Some(view.clone());
                view
            },
        )
    });
    cx.run_until_parked();
    let handle = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = view_cell.borrow_mut().take().unwrap();
    let mut marker = 0;
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(button("account", aid), cx);
        if window.try_find("dot-pane-Chat").is_none() {
            window.click("workbench-category-Overview", cx);
        }
        crate::open_inspector_section(window, "dot-pane-Chat", cx);
        assert!(view.read(cx).selection == Selection::Account(aid));
        assert!(view.read(cx).dot_pane == DotPane::Chat);
        window.click("dot-outbox-toggle", cx);
        assert!(view.read(cx).dot_outbox_open);
        let expected = [
            (ids.0, "Unknown"),
            (ids.1, "Unknown"),
            (ids.2, "Queued"),
            (ids.3, "Sending"),
            (ids.4, "AcceptedUser"),
        ];
        for (id, state) in expected {
            let target = state_id(id, state);
            assert!(
                window.try_find(target.clone()).is_some(),
                "missing rendered {state}"
            );
            if !window.find(target.clone()).visible() {
                window.scroll(
                    "dot-outbox-records",
                    ScrollDelta::Pixels(point(px(0.), px(-190.))),
                    cx,
                );
            }
            assert!(
                window.find(target).visible(),
                "state never visible: {state}"
            );
        }
        // No status node of any type for assistant, group-origin, or other
        // account rows, even when those messages exist in canonical history.
        for id in [ids.5, ids.6, other_id] {
            for state in [
                "Queued",
                "Sending",
                "Unknown",
                "ArchivedUnknown",
                "AcceptedUser",
                "AcceptedWithoutRemoteId",
                "Failed",
                "Cancelled",
            ] {
                assert!(window.try_find(state_id(id, state)).is_none());
            }
        }
        assert_eq!(std::fs::read(&path).unwrap(), original);
        window.scroll(
            "dot-outbox-records",
            ScrollDelta::Pixels(point(px(0.), px(900.))),
            cx,
        );
        window.click(button("review-outbox", ids.0), cx);
        assert!(
            view.read(cx)
                .dot_outbox_review
                .as_ref()
                .is_some_and(|(a, m)| a.id == aid && *m == ids.0)
        );
        assert!(window.find(button("confirm-outbox", ids.0)).visible());
        assert_eq!(std::fs::read(&path).unwrap(), original);
        window.click(button("confirm-outbox", ids.0), cx);
        assert!(view.read(cx).dot_outbox_review.is_none());
        assert!(
            view.read(cx)
                .status
                .contains("Remote delivery remains unknown")
        );
        let row = view
            .read(cx)
            .data
            .messages(aid)
            .iter()
            .find(|m| m.id == ids.0)
            .unwrap();
        marker = row.outbox_reviewed_at_ms.unwrap();
        assert_eq!(row.delivery, Delivery::Unknown);
        assert!(row.remote_id.is_none());
        assert!(window.try_find(state_id(ids.0, "Unknown")).is_none());
        // Exact durable metadata-only change; not a fabricated ACK, no other
        // row or state changed, including synthetic Sending and accepted user.
        let before: Snapshot = serde_json::from_slice(&original).unwrap();
        let mut expected = before;
        expected
            .conversations
            .get_mut(&aid)
            .unwrap()
            .messages
            .iter_mut()
            .find(|m| m.id == ids.0)
            .unwrap()
            .outbox_reviewed_at_ms = Some(marker);
        let persisted: Snapshot = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            serde_json::to_value(&persisted).unwrap(),
            serde_json::to_value(&expected).unwrap()
        );

        window.click("outbox-archived-toggle", cx);
        assert!(window.find(state_id(ids.0, "ArchivedUnknown")).visible());
        window.click("outbox-archived-toggle", cx);
        assert!(
            window
                .try_find(state_id(ids.0, "ArchivedUnknown"))
                .is_none()
        );
        window.click(button("review-outbox", ids.1), cx);
        assert!(window.find(button("confirm-outbox", ids.1)).visible());
        let saved = std::fs::read(&path).unwrap();
        window.click(button("account", bid), cx);
        assert!(view.read(cx).selection == Selection::Account(bid));
        assert!(view.read(cx).dot_outbox_review.is_none());
        assert!(!view.read(cx).dot_outbox_open);
        assert!(window.try_find(button("confirm-outbox", ids.1)).is_none());
        if window.try_find("dot-pane-Chat").is_none() {
            window.click("workbench-category-Overview", cx);
        }
        crate::open_inspector_section(window, "dot-pane-Chat", cx);
        window.click("dot-outbox-toggle", cx);
        assert!(window.find(state_id(other_id, "Unknown")).visible());
        assert!(window.try_find(state_id(ids.1, "Unknown")).is_none());
        window.click(button("account", aid), cx);
        if window.try_find("dot-pane-Chat").is_none() {
            window.click("workbench-category-Overview", cx);
        }
        crate::open_inspector_section(window, "dot-pane-Chat", cx);
        window.click("dot-outbox-toggle", cx);
        assert!(window.find(button("review-outbox", ids.1)).visible());
        assert!(window.try_find(button("confirm-outbox", ids.1)).is_none());
        assert!(view.read(cx).dot_outbox_review.is_none());
        assert!(
            view.read(cx)
                .data
                .messages(aid)
                .iter()
                .find(|m| m.id == ids.1)
                .unwrap()
                .outbox_reviewed_at_ms
                .is_none()
        );
        assert_eq!(std::fs::read(&path).unwrap(), saved);
        assert!(view.read(cx).credentials.is_empty());
        assert!(view.read(cx).busy.is_empty());
        assert!(view.read(cx).dot_live.is_none());
        assert!(view.read(cx).dot_watch.is_none());
        assert!(view.read(cx).group_watch.is_none());
    })
    .unwrap();
    assert_ne!(marker, 0);
    cx.run_until_parked();
    let output = cx
        .capture_screenshot(handle)
        .expect("real WGPU Outbox frame");
    assert!(output.pixels().any(|p| p.0 != output.get_pixel(0, 0).0));
    if let Some(path) = std::env::var_os("CONCLAVE_OUTBOX_SMOKE_SCREENSHOT") {
        output.save(path).unwrap();
    }
    println!(
        "Native Outbox: queued/sending/unknown/accepted rows visible, assistant/group excluded, local-only durable archive, account switch discards review; no credential"
    );
}
