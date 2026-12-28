//! Synthetic structural preview with actual GPUI offscreen pointer events.
use super::{DotPane, Selection, View};
use conclave::{
    Account, Delivery, Message, Provider, Role, RoomMode, Snapshot, Store,
    local_settings::AppearancePreference,
};
use gpui_kit::{
    AppContext as _, Background, Bounds, Entity, SharedString, WindowBounds, WindowOptions,
    component::{ActiveTheme as _, ThemeMode},
    px, size,
    test::TestWindowExt,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[test]
fn source_inspector_hierarchy_offscreen() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            for dark in [false, true] {
                for (width, height) in [(1440., 900.), (1024., 768.)] {
                    exercise(width, height, dark);
                }
            }
        })
        .unwrap()
        .join()
        .unwrap()
}

fn exercise(width: f32, height: f32, dark: bool) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    data.local_settings.appearance = if dark {
        AppearancePreference::Dark
    } else {
        AppearancePreference::Light
    };
    let mut ids = Vec::new();
    for (name, suffix) in [
        ("Research assistant", "research"),
        ("Project coordinator", "coord"),
        ("Code reviewer", "code"),
    ] {
        let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some(format!("fixture-profile-{suffix}"));
        a.remote_room = Some(format!("fixture-room-{suffix}"));
        ids.push(a.id);
        data.add_account(a).unwrap();
    }
    let direct = ids[0];
    let room = data
        .create_owned_room("Release planning", vec![ids[1], ids[2]], RoomMode::Manual)
        .unwrap();
    for (role, body) in [
        (
            Role::User,
            "Please prepare a concise summary of the local review checklist.",
        ),
        (
            Role::Assistant,
            "Here is the draft checklist:\n\n- Verify each input and expected result.\n- Record any unresolved questions.\n- Keep the final review local until you approve sharing.",
        ),
        (
            Role::User,
            "Thanks. Keep the next step focused on the interface.",
        ),
        (
            Role::Assistant,
            "Understood. I will separate navigation, conversation and local tools so the main chat stays readable.",
        ),
    ] {
        data.append(
            direct,
            Message::new(role, body.into(), None, Delivery::Accepted).unwrap(),
        )
        .unwrap();
    }
    store.save(&data).unwrap();
    let before = std::fs::read(store.path()).unwrap();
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
                let view = cx.new(move |cx| View::new(store, data, w, cx));
                *capture.borrow_mut() = Some(view.clone());
                view
            },
        )
    });
    cx.run_until_parked();
    let handle = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = cell.borrow_mut().take().unwrap();
    let capture_frame = |cx: &mut gpui_kit::HeadlessAppContext, suffix: &str| {
        cx.run_until_parked();
        // Settle the native indicator animation before reading the actual
        // painted frame; selection changes in state alone are not enough.
        cx.advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        if let Some(selected) = match suffix {
            "overview" => Some(0usize),
            "memory" => Some(1usize),
            _ => None,
        } {
            cx.update_window(handle, |_, w, app| {
                w.render_frame(app);
                let expected_mode = if dark { ThemeMode::Dark } else { ThemeMode::Light };
                assert_eq!(app.theme().mode, expected_mode);
                let tabs = w.within("workbench-tabs");
                let tab = tabs.find(selected);
                assert_eq!(tab.selected(), Some(true));
                let bounds = tab.bounds();
                let scale = w.scale_factor();
                let primary: Background = app.theme().tokens.primary.into();
                // This is the same painted-quad witness used by the vendored
                // TabBar's own underline test. Require a full selected-tab
                // line, not a text glyph, hover, border or focus ring.
                let indicators: Vec<_> = w.painted_quads().into_iter()
                    .filter(|quad| quad.background == primary)
                    .map(|quad| quad.bounds.map(|value| px(value.0 / scale)))
                    .filter(|line| line.size.height == px(2.) &&
                        (line.bottom() - bounds.bottom()).abs() <= px(2.) &&
                        line.left() >= bounds.left() - px(2.) &&
                        line.right() <= bounds.right() + px(2.) &&
                        line.size.width >= bounds.size.width * 0.8)
                    .collect();
                assert_eq!(indicators.len(), 1, "missing native underline for {suffix} {width}x{height}: {bounds:?} {indicators:?}");
            }).unwrap();
        }
        let image = cx.capture_screenshot(handle).expect("actual GPUI frame");
        assert!(image.pixels().any(|p| p.0 != image.get_pixel(0, 0).0));
        if let Ok(root) = std::env::var("CONCLAVE_INSPECTOR_HIERARCHY_SCREENSHOT_DIR") {
            image
                .save(format!(
                    "{root}/inspector-{}x{}-{}-{suffix}.png",
                    width as u32,
                    height as u32,
                    if dark { "dark" } else { "light" }
                ))
                .unwrap();
        }
        println!(
            "Actual GPUI logical {width}x{height}, screenshot {}x{} ({suffix})",
            image.width(),
            image.height()
        );
    };
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click(SharedString::from(format!("account-{direct}")), cx);
        view.update(cx, |v, cx| {
            v.dot_pane = DotPane::Chat;
            cx.notify()
        });
        w.render_frame(cx);
        assert!(view.read(cx).selection == Selection::Account(direct));
        for id in [
            "workbench-category-Overview",
            "workbench-category-Memory",
            "workbench-category-Pages",
            "close-workbench",
        ] {
            assert!(w.find(id).visible(), "{width}: {id}");
        }
        assert!(w.try_find("workbench-category-Advanced").is_none());
        assert!(w.try_find("workbench-category-Workspace").is_none());
        assert!(w.find("dot-pane-Chat").visible());
        // The native GPUI TabBar owns roving focus. Pointer focus on the
        // stable label reaches the native Tab; Right moves focus without
        // changing the controlled page; Enter commits through owner callback.
        w.click("workbench-category-Overview", cx);
        assert_eq!(
            w.within("workbench-tabs").find(0usize).role(),
            Some(gpui_kit::Role::Tab)
        );
        assert_eq!(
            w.within("workbench-tabs").find(0usize).selected(),
            Some(true)
        );
        assert_eq!(
            w.within("workbench-tabs").find(0usize).focused(),
            Some(true)
        );
        w.press("right", cx);
        assert_eq!(
            w.within("workbench-tabs").find(1usize).focused(),
            Some(true)
        );
        assert_eq!(
            w.within("workbench-tabs").find(0usize).selected(),
            Some(true)
        );
        assert!(view.read(cx).dot_pane == DotPane::Chat);
        w.press("enter", cx);
        assert!(view.read(cx).dot_pane == DotPane::Goals);
        assert_eq!(
            w.within("workbench-tabs").find(1usize).selected(),
            Some(true)
        );
        w.press("left", cx);
        assert_eq!(
            w.within("workbench-tabs").find(0usize).focused(),
            Some(true)
        );
        assert!(view.read(cx).dot_pane == DotPane::Goals);
        w.press("enter", cx);
        assert!(view.read(cx).dot_pane == DotPane::Chat);
        assert_eq!(
            w.within("workbench-tabs").find(0usize).selected(),
            Some(true)
        );
        // The open body sits between its own section heading and the next.
        let head = w.find("dot-pane-Chat").bounds();
        let body = w.find("dot-watch").bounds();
        let next = w.find("dot-pane-Settings").bounds();
        assert!(head.origin.y < body.origin.y && body.origin.y < next.origin.y);
        assert_eq!(w.find("dot-pane-Chat").role(), Some(gpui_kit::Role::Button));
        assert_eq!(w.find("dot-pane-Chat").expanded(), Some(true));
        w.click("dot-pane-Chat", cx);
        assert_eq!(w.find("dot-pane-Chat").expanded(), Some(false));
        assert!(w.try_find("dot-watch").is_none());
        for _ in 0..64 {
            if w.find("dot-pane-Chat").focused() == Some(true) {
                break;
            }
            w.press("tab", cx);
        }
        assert_eq!(w.find("dot-pane-Chat").focused(), Some(true));
        w.press("enter", cx);
        assert_eq!(w.find("dot-pane-Chat").expanded(), Some(true));
        assert!(w.find("dot-watch").visible());
        assert_eq!(w.find("dot-pane-Chat").focused(), Some(true));
        // The compatibility caret alias routes to the very same button.
        w.click("collapse-workbench-section", cx);
        assert_eq!(w.find("dot-pane-Chat").expanded(), Some(false));
        w.click("collapse-workbench-section", cx);
        assert_eq!(w.find("dot-pane-Chat").expanded(), Some(true));
    })
    .unwrap();
    capture_frame(&mut cx, "overview");
    cx.update_window(handle, |_, w, cx| {
        w.click("workbench-category-Memory", cx);
        assert!(w.find("dot-memory-count").visible());
        assert!(w.try_find("dot-watch").is_none());
    })
    .unwrap();
    capture_frame(&mut cx, "memory");
    cx.update_window(handle, |_, w, cx| {
        w.click("workbench-category-Pages", cx);
        assert!(w.find("dot-library-read").visible());
        crate::reveal_inspector_section(w, "dot-pane-Media", cx);
        crate::open_inspector_section(w, "dot-pane-Media", cx);
        crate::reveal_inspector_section(w, "dot-prepare-image", cx);
        assert!(w.find("dot-prepare-image").visible());
        assert!(w.find("workbench-category-Overview").visible());
        w.click("workbench-category-Pages", cx);
        crate::reveal_inspector_section(w, "dot-pane-Library", cx);
        crate::open_inspector_section(w, "dot-pane-Library", cx);
    })
    .unwrap();
    capture_frame(&mut cx, "pages");
    cx.update_window(handle, |_, w, cx| {
        w.click(SharedString::from(format!("room-{room}")), cx);
        assert!(w.find("workbench-category-Overview").visible());
        assert!(w.find("workbench-category-Workspace").visible());
        assert!(w.try_find("workbench-category-Memory").is_none());
        assert_eq!(
            w.within("workbench-tabs").find(0usize).label(),
            Some("Coordination")
        );
        assert_eq!(
            w.within("workbench-tabs").find(1usize).label(),
            Some("Workspace")
        );
        w.click("workbench-category-Overview", cx);
        w.press("right", cx);
        assert_eq!(
            w.within("workbench-tabs").find(1usize).focused(),
            Some(true)
        );
        assert_eq!(
            w.within("workbench-tabs").find(0usize).selected(),
            Some(true)
        );
        w.press("enter", cx);
        assert_eq!(
            w.within("workbench-tabs").find(1usize).selected(),
            Some(true)
        );
        assert!(w.find("workbench-context").visible());
        w.press("left", cx);
        w.press("enter", cx);
        assert_eq!(
            w.within("workbench-tabs").find(0usize).selected(),
            Some(true)
        );
        assert!(w.find("observe-group").visible());
        assert!(w.find("room-dispatch-dot-hint").visible());
        assert!(
            gpui_kit::base::test_support::texts(w)
                .iter()
                .any(|t| t.text() == super::DOT_GROUP_MODE_HINT)
        );
        let dispatch = w.find("room-dispatch-section").bounds();
        let body = w.find("observe-group").bounds();
        let members = w.find("workbench-chat").bounds();
        assert!(dispatch.origin.y < body.origin.y && body.origin.y < members.origin.y);
        assert_eq!(w.find("room-dispatch-section").expanded(), Some(true));
        assert_eq!(w.find("workbench-chat").expanded(), Some(true));
        w.click("room-dispatch-section", cx);
        assert_eq!(w.find("room-dispatch-section").expanded(), Some(false));
        assert_eq!(
            w.find("workbench-chat").expanded(),
            Some(true),
            "independent member fold"
        );
        assert!(w.try_find("observe-group").is_none());
        for _ in 0..64 {
            if w.find("room-dispatch-section").focused() == Some(true) {
                break;
            }
            w.press("tab", cx);
        }
        assert_eq!(w.find("room-dispatch-section").focused(), Some(true));
        w.press("space", cx);
        assert_eq!(w.find("room-dispatch-section").expanded(), Some(true));
        assert!(w.find("observe-group").visible());
        assert!(view.read(cx).busy.is_empty());
        assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), before);
    })
    .unwrap();
    capture_frame(&mut cx, "group");
}
