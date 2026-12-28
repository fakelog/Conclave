//! Real GPUI synthetic CreateRoom checks. No credentials or network.
use super::{DOT_GROUP_MODE_HINT, Selection, View};
use conclave::{Account, Provider, RoomMode, Snapshot, Store, room_ownership::RoomOwner};
use gpui_kit::{
    AppContext as _, Bounds, Entity, Focusable, Role, ScrollDelta, SharedString, WindowBounds,
    WindowOptions, point, px, size, test::TestWindowExt,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[test]
fn room_form_standard_layout() {
    run(1440., 900., false, false, "CONCLAVE_ROOM_FORM_STANDARD");
}
#[test]
fn room_form_compact_layout() {
    run(1024., 768., false, false, "CONCLAVE_ROOM_FORM_COMPACT");
}
#[test]
fn room_form_empty_add_modal() {
    run(1024., 768., true, false, "CONCLAVE_ROOM_FORM_EMPTY");
}

#[test]
fn room_form_long_scroll() {
    run(1024., 768., false, true, "CONCLAVE_ROOM_FORM_LONG")
}
fn run(width: f32, height: f32, empty: bool, long: bool, screenshot: &'static str) {
    std::thread::Builder::new()
        .name("room-form-fixture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || exercise(width, height, empty, long, screenshot))
        .unwrap()
        .join()
        .unwrap();
}

fn exercise(width: f32, height: f32, empty: bool, long: bool, screenshot: &str) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let mut ids = Vec::new();
    if !empty {
        for (name, suffix, provider, pinned) in [
            ("Architect", "architect", Provider::Dot, true),
            ("Reviewer", "reviewer", Provider::Dot, true),
            ("No route pinned", "not-pinned", Provider::Dot, false),
            ("Already grouped", "grouped", Provider::Dot, true),
        ] {
            let mut a = Account::new(
                name,
                provider,
                provider.default_url(),
                provider.default_model(),
            )
            .unwrap();
            if pinned {
                a.remote_profile = Some(format!("fixture-profile-{suffix}"));
                a.remote_room = Some(format!("fixture-room-{suffix}"));
            }
            ids.push(a.id);
            data.add_account(a).unwrap();
        }
        data.create_owned_room("Existing group", vec![ids[3]], RoomMode::Manual)
            .unwrap();
    }
    if long {
        for i in 0..18 {
            let mut a = Account::new(
                &format!("Extra {i}"),
                Provider::Dot,
                Provider::Dot.default_url(),
                Provider::Dot.default_model(),
            )
            .unwrap();
            a.remote_profile = Some(format!("fixture-profile-extra-{i}"));
            a.remote_room = Some(format!("fixture-room-extra-{i}"));
            ids.push(a.id);
            data.add_account(a).unwrap();
        }
    }
    store.save(&data).unwrap();
    let baseline = std::fs::read(store.path()).unwrap();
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
    let view = cell.borrow_mut().take().unwrap();
    let element = |kind: &str, id| SharedString::from(format!("{kind}-{id}"));
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("new-room", cx);
        w.render_frame(cx);
        assert!(view.read(cx).room_creating && view.read(cx).room_members.is_empty());
        assert_eq!(view.read(cx).room_mode, RoomMode::Manual);
        assert!(w.try_find("room-form-dot-hint").is_none());
        for id in [
            "room-form-chorus",
            "room-form-name",
            "room-form-members",
            "room-form-dispatch",
            "room-form-limits",
            "create-room",
        ] {
            if !long
                || matches!(
                    id,
                    "room-form-chorus" | "room-form-name" | "room-form-members"
                )
            {
                assert!(w.find(id).visible(), "missing {id}");
            }
        }
        let y = |id| w.find(id).bounds().origin.y;
        assert!(
            y("room-form-chorus") < y("room-form-name")
                && y("room-form-name") < y("room-form-members")
                && y("room-form-members") < y("room-form-dispatch")
                && y("room-form-dispatch") < y("create-room")
        );
        if long {
            let last = *ids.last().unwrap();
            assert!(!w.find("create-room").visible());
            for _ in 0..15 {
                if w.find("create-room").visible() && w.find(element("pick-room", last)).visible() {
                    break;
                }
                w.scroll(
                    "room-form-scroll",
                    ScrollDelta::Pixels(point(px(0.), px(-200.))),
                    cx,
                );
                w.render_frame(cx);
            }
            assert!(
                w.find("create-room").visible() && w.find(element("pick-room", last)).visible()
            );
            w.click(element("pick-room", last), cx);
            assert!(view.read(cx).room_members.contains(&last));
            assert_eq!(w.find(element("pick-room", last)).checked(), Some(true));
            // A partly clipped button is not sufficient: scroll to its full extent.
            for _ in 0..5 {
                w.scroll(
                    "room-form-scroll",
                    ScrollDelta::Pixels(point(px(0.), px(-150.))),
                    cx,
                );
                w.render_frame(cx);
            }
            let submit = w.find("create-room").bounds();
            let pane = w.find("room-form-scroll").bounds();
            assert!(
                submit.origin.y >= pane.origin.y
                    && submit.origin.y + submit.size.height <= pane.origin.y + pane.size.height
            );
        } else if empty {
            assert!(w.find("room-form-add-bot").visible());
        } else {
            assert!(w.try_find(element("pick-room", ids[3])).is_none());
            for id in &ids[..3] {
                assert!(w.find(element("pick-room", *id)).visible());
            }
            let a = w.find(element("pick-room", ids[0])).bounds();
            let b = w.find(element("pick-room", ids[1])).bounds();
            assert_eq!(a.origin.y, b.origin.y);
            assert!(a.origin.x < b.origin.x);
            assert!(w.try_find(element("room-form-preview", ids[0])).is_none());
            assert_eq!(
                w.find(element("pick-room", ids[0])).role(),
                Some(Role::CheckBox)
            );
            assert_eq!(w.find(element("pick-room", ids[0])).checked(), Some(false));
            assert_eq!(w.find(element("pick-room", ids[2])).disabled(), Some(true));
            assert_eq!(w.find("manual").role(), Some(Role::RadioButton));
            // Programmatically focus the real name field, then use actual Tab/Space.
            view.read(cx)
                .room_name
                .read(cx)
                .focus_handle(cx)
                .focus(w, cx);
            w.render_frame(cx);
            w.press("tab", cx);
            assert_eq!(w.find(element("pick-room", ids[0])).focused(), Some(true));
            w.press("space", cx);
            assert!(view.read(cx).room_members.contains(&ids[0]));
            assert_eq!(w.find(element("pick-room", ids[0])).checked(), Some(true));
            w.press("space", cx);
            assert!(view.read(cx).room_members.is_empty());
            assert!(w.try_find("room-form-dot-hint").is_none());
            w.click(element("pick-room", ids[2]), cx);
            w.render_frame(cx);
            assert!(view.read(cx).room_members.is_empty());
            w.click(element("pick-room", ids[0]), cx);
            w.click(element("pick-room", ids[1]), cx);
            w.render_frame(cx);
            assert_eq!(view.read(cx).room_members.len(), 2);
            assert!(w.find("room-form-dot-hint").visible());
            assert_eq!(w.find("auto").label(), Some("Bounded relay (sync only)"));
            assert!(
                gpui_kit::base::test_support::texts(w)
                    .iter()
                    .any(|t| t.text() == DOT_GROUP_MODE_HINT)
            );
            assert!(
                w.find(element("room-form-preview", ids[0])).visible()
                    && w.find(element("room-form-preview", ids[1])).visible()
            );
            // Real toggle/deselect and select again.
            w.click(element("pick-room", ids[0]), cx);
            w.render_frame(cx);
            assert!(w.try_find(element("room-form-preview", ids[0])).is_none());
            w.click(element("pick-room", ids[0]), cx);
            w.click("auto", cx);
            assert_eq!(view.read(cx).room_mode, RoomMode::Autonomous);
            w.click("manual", cx);
            assert_eq!(view.read(cx).room_mode, RoomMode::Manual);
            view.update(cx, |v, cx| {
                v.room_name.update(cx, |input, cx| {
                    input.set_value("Fixture collaboration", w, cx)
                })
            });
            w.render_frame(cx);
        }
        assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
        assert!(view.read(cx).busy.is_empty() && view.read(cx).dot_live.is_none());
    })
    .unwrap();
    cx.run_until_parked();
    let frame = cx
        .capture_screenshot(handle)
        .expect("actual WGPU room form");
    assert!(frame.pixels().any(|p| p.0 != frame.get_pixel(0, 0).0));
    if let Some(path) = std::env::var_os(screenshot) {
        frame.save(path).unwrap();
    }
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        if long {
            assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
        } else if empty {
            w.click("room-form-add-bot", cx);
            w.render_frame(cx);
            assert!(w.find("add-bot-dialog").visible());
            assert!(view.read(cx).adding && view.read(cx).add_dialog.is_some());
            assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
        } else {
            // The truthful mode hint can wrap at compact width. Use the
            // existing scroll owner to reveal the full submit hit target.
            let submit = w.find("create-room").bounds();
            let pane = w.find("room-form-scroll").bounds();
            if submit.origin.y + submit.size.height > pane.origin.y + pane.size.height {
                w.scroll(
                    "room-form-scroll",
                    ScrollDelta::Pixels(point(px(0.), px(-120.))),
                    cx,
                );
                w.render_frame(cx);
            }
            w.click("create-room", cx);
            w.render_frame(cx);
            let v = view.read(cx);
            let Selection::Room(room) = v.selection else {
                panic!("creation must route to group")
            };
            assert!(!v.room_creating);
            assert_eq!(v.data.room_owner(ids[0]).unwrap(), RoomOwner::Group(room));
            assert_eq!(v.data.room_owner(ids[1]).unwrap(), RoomOwner::Group(room));
            assert_eq!(v.data.room_owner(ids[2]).unwrap(), RoomOwner::Direct);
            let r = v.data.rooms.iter().find(|r| r.id == room).unwrap();
            assert_eq!(r.name, "Fixture collaboration");
            assert_eq!(r.mode, RoomMode::Manual);
            assert_eq!(r.caps, conclave::room::RelayCaps::default());
            assert!(r.messages.is_empty() && r.queue.is_empty());
        }
        let v = view.read(cx);
        assert!(v.busy.is_empty() && v.dot_live.is_none());
        assert!(
            v.data
                .accounts
                .iter()
                .all(|a| !v.credentials.contains(a.id))
        );
    })
    .unwrap();
    println!(
        "Group form real WGPU {:?}; empty {empty}; hierarchy, explicit local selection/mode/default caps, no network",
        frame.dimensions()
    );
}
