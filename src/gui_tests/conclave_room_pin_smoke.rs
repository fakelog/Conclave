//! Native local group pin parity, never a provider connection or route change.
use super::{Selection, View};
use conclave::{Account, Id, Provider, RoomMode, Snapshot, Store};
use gpui_kit::{
    AppContext as _, Bounds, Entity, SharedString, WindowBounds, WindowOptions,
    component::{Theme, ThemeMode},
    px, size,
    test::TestWindowExt,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[test]
fn native_group_pin_mixed_grid_collapsed_and_no_direct_viewports() {
    for (width, height) in [(1440., 900.), (1024., 768.)] {
        std::thread::Builder::new()
            .name(format!("group-pin-{width}"))
            .stack_size(64 * 1024 * 1024)
            .spawn(move || exercise(width, height))
            .unwrap()
            .join()
            .unwrap();
    }
}
fn exercise(width: f32, height: f32) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let mut ids = Vec::new();
    for name in ["Pinned direct", "Ordinary direct", "Alpha", "Beta", "Gamma"] {
        let a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        ids.push(a.id);
        data.add_account(a).unwrap();
    }
    let [a, b, c, d, e]: [Id; 5] = ids.try_into().unwrap();
    let group = data
        .create_owned_room("Pinned group", vec![c, d], RoomMode::Manual)
        .unwrap();
    let other = data
        .create_owned_room("Ordinary group", vec![e], RoomMode::Manual)
        .unwrap();
    data.set_account_pinned(a, true).unwrap();
    store.save(&data).unwrap();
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
    let handle = cx.update(|cx| cx.windows().last().copied()).unwrap();
    drop(opening);
    let view = cell.borrow_mut().take().unwrap();
    let account = |id| SharedString::from(format!("account-{id}"));
    let room = |id| SharedString::from(format!("room-{id}"));
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(
            w.within("sidebar-pinned-grid")
                .try_find(room(group))
                .is_none()
        );
        assert!(w.within("sidebar-group-list").find(room(group)).visible());
        assert!(w.within("sidebar-group-list").find(room(other)).visible());
        w.click(room(group), cx);
        assert!(view.read(cx).selection == Selection::Room(group));
        assert!(w.find("pin-room").visible());
        assert_eq!(w.find("pin-room").label(), Some("Pin group"));
        assert_eq!(w.find("pin-room").selected(), Some(false));
        let before = serde_json::to_value(&view.read(cx).data).unwrap();
        w.click("pin-room", cx);
        assert_eq!(w.find("pin-room").label(), Some("Unpin group"));
        assert_eq!(w.find("pin-room").selected(), Some(true));
        let direct = w.within("sidebar-pinned-grid").find(account(a));
        let pinned = w.within("sidebar-pinned-grid").find(room(group));
        assert!(direct.visible() && pinned.visible());
        assert!(direct.bounds().origin.x < pinned.bounds().origin.x);
        assert_eq!(direct.bounds().origin.y, pinned.bounds().origin.y);
        assert_eq!(pinned.label(), Some("Pinned group · 2 members · pinned"));
        assert_eq!(pinned.selected(), Some(true));
        assert!(
            w.within("sidebar-group-list")
                .try_find(room(group))
                .is_none()
        );
        assert!(w.within("sidebar-group-list").find(room(other)).visible());
        assert!(view.read(cx).store.load().unwrap().is_room_pinned(group));
        let mut after = serde_json::to_value(&view.read(cx).data).unwrap();
        assert_eq!(
            after.as_object_mut().unwrap().remove("pinned_rooms"),
            Some(serde_json::json!([group]))
        );
        assert_eq!(after, before);
        view.update(cx, |v, cx| {
            let bytes = std::fs::read(v.store.path()).unwrap();
            v.toggle_room_pin(group, false, w, cx);
            assert!(v.data.is_room_pinned(group));
            assert_eq!(std::fs::read(v.store.path()).unwrap(), bytes);
        });
        w.click("sidebar-collapse", cx);
        let direct = w.within("sidebar-direct-list").find(account(a));
        let pinned = w.within("sidebar-direct-list").find(room(group));
        let ordinary = w.within("sidebar-direct-list").find(account(b));
        assert!(direct.visible() && pinned.visible() && ordinary.visible());
        assert!(
            direct.bounds().origin.y < pinned.bounds().origin.y
                && pinned.bounds().origin.y < ordinary.bounds().origin.y
        );
        assert!(
            w.within("sidebar-group-list")
                .try_find(room(group))
                .is_none()
        );
        assert!(w.within("sidebar-group-list").find(room(other)).visible());
        w.click(room(other), cx);
        assert!(view.read(cx).selection == Selection::Room(other));
        view.update(cx, |v, cx| {
            let bytes = std::fs::read(v.store.path()).unwrap();
            v.toggle_room_pin(group, true, w, cx);
            assert!(v.data.is_room_pinned(group) && !v.data.is_room_pinned(other));
            assert_eq!(std::fs::read(v.store.path()).unwrap(), bytes);
        });
        w.click(room(group), cx);
        assert!(view.read(cx).selection == Selection::Room(group));
        w.click("sidebar-expand", cx);
        w.click("pin-room", cx);
        assert!(!view.read(cx).data.is_room_pinned(group));
        assert!(
            w.within("sidebar-pinned-grid")
                .try_find(room(group))
                .is_none()
        );
        assert!(w.within("sidebar-group-list").find(room(group)).visible());
        // Re-pin and group every remaining direct bot: the mixed grid must
        // remain visible even when no direct routes are currently available.
        w.click("pin-room", cx);
        view.update(cx, |v, cx| {
            v.data.add_owned_member(group, a).unwrap();
            v.data.add_owned_member(group, b).unwrap();
            v.store.save(&v.data).unwrap();
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.try_find(account(a)).is_none() && w.try_find(account(b)).is_none());
        assert!(w.within("sidebar-pinned-grid").find(room(group)).visible());
        view.update(cx, |v, cx| {
            v.data.remove_owned_member(group, a).unwrap();
            v.store.save(&v.data).unwrap();
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.within("sidebar-pinned-grid").find(account(a)).visible());
        assert!(w.within("sidebar-pinned-grid").find(room(group)).visible());
        assert!(view.read(cx).data.is_account_pinned(a));
        // Archived local room remains independently pinnable.
        w.click(room(other), cx);
        view.update(cx, |v, cx| {
            v.data.remove_owned_member(other, e).unwrap();
            v.store.save(&v.data).unwrap();
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.find("pin-room").visible());
        w.click("pin-room", cx);
        assert!(view.read(cx).data.is_room_pinned(other));
        assert!(
            view.read(cx)
                .data
                .rooms
                .iter()
                .find(|r| r.id == other)
                .unwrap()
                .members
                .is_empty()
        );
        assert!(w.within("sidebar-pinned-grid").find(room(other)).visible());
        let v = view.read(cx);
        assert!(v.credentials.is_empty() && v.busy.is_empty());
        assert!(
            v.data
                .rooms
                .iter()
                .all(|r| r.messages.is_empty() && r.queue.is_empty() && r.active.is_none())
        );
    })
    .unwrap();
    cx.run_until_parked();
}
