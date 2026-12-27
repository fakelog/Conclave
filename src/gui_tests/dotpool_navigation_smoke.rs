// Synthetic UI regression: all operations are local click dispatch or draft edits.
use super::{DotPane, Selection, View};
use dotpool::{Account, Provider, Snapshot, Store};
use gpui_kit::{
    AppContext as _, Bounds, Entity, SharedString, WindowBounds, WindowOptions,
    component::{Theme, ThemeMode},
    px, size,
    test::TestWindowExt,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[test]
fn native_dot_navigation_offscreen_window() {
    std::thread::Builder::new()
        .name("dotpool-navigation-fixture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_navigation)
        .expect("navigation test thread")
        .join()
        .expect("navigation fixture completed");
}

fn exercise_navigation() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let mut ids = Vec::new();
    for suffix in ["first", "second"] {
        let a = Account::new(suffix, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        let id = a.id;
        ids.push(id);
        data.add_account(a).unwrap();
        let profile = dotpool::dot::parse_profile(&serde_json::json!({
            "id":format!("fixture-{suffix}"),
            "display_name":suffix,
            "messaging_room_id":format!("fixture-room-{suffix}"),
            "active_root_thread_id":format!("fixture-thread-{suffix}"),
            "is_primary":true
        }))
        .unwrap();
        data.choose_dot(id, &profile).unwrap();
    }
    let first = ids[0];
    let second = ids[1];
    store.save(&data).unwrap();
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
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(SharedString::from(format!("account-{first}")), cx);
        assert!(view.read(cx).selection == Selection::Account(first));
        assert!(view.read(cx).dot_pane == DotPane::Settings);
        assert!(window.try_find("unlock").is_some());

        // This is a placeholder in the masked input, never installed or sent.
        view.update(cx, |v, cx| {
            v.secret.update(cx, |input, cx| {
                input.set_value("fixture-placeholder", window, cx)
            });
            v.composer.update(cx, |input, cx| {
                input.set_value("draft stays on first", window, cx)
            });
        });
        window.render_frame(cx);
        window.click(SharedString::from(format!("account-{second}")), cx);
        assert!(view.read(cx).selection == Selection::Account(first));
        assert_eq!(
            view.read(cx).composer.read(cx).value().as_ref(),
            "draft stays on first"
        );
        assert!(view.read(cx).status.contains("draft"));

        // Palette, workspace and schedule navigation share the same guard.
        for button in ["command-palette", "workspace", "prompt-schedules"] {
            window.click(button, cx);
            assert!(view.read(cx).selection == Selection::Account(first));
            assert_eq!(
                view.read(cx).composer.read(cx).value().as_ref(),
                "draft stays on first"
            );
        }
        view.update(cx, |v, cx| {
            v.composer
                .update(cx, |input, cx| input.set_value("", window, cx));
        });
        window.render_frame(cx);
        window.click(SharedString::from(format!("account-{second}")), cx);
        assert!(view.read(cx).selection == Selection::Account(second));
        assert!(view.read(cx).dot_pane == DotPane::Settings);
        assert!(view.read(cx).secret.read(cx).value().is_empty());
        assert!(!view.read(cx).credentials.contains(first));
        assert!(!view.read(cx).credentials.contains(second));

        // Click actual tab controls and assert the distinctive rendered content.
        // No action buttons invoking an account are pressed.
        for (tab, pane, control) in [
            ("Media", DotPane::Media, "dot-prepare-image"),
            ("Goals", DotPane::Goals, "dot-threads-read"),
            ("Library", DotPane::Library, "dot-library-read"),
            ("Runtime", DotPane::Runtime, "dot-runtime-read"),
            ("Dots", DotPane::Profiles, "list-dots"),
            ("Settings", DotPane::Settings, "unlock"),
        ] {
            window.click(SharedString::from(format!("dot-pane-{tab}")), cx);
            assert!(view.read(cx).dot_pane == pane, "tab {tab}");
            assert!(
                window.try_find(control).is_some(),
                "missing {control} after {tab}"
            );
        }
        // Newer versions may add an account usage pane. Exercise its
        // navigation when present without referencing a future enum variant.
        if window.try_find("dot-pane-Usage").is_some() {
            window.click("dot-pane-Usage", cx);
            assert!(view.read(cx).dot_pane.label() == "Usage");
            assert!(window.try_find("unlock").is_none());
        }
        window.click("dot-pane-Chat", cx);
        assert!(view.read(cx).dot_pane == DotPane::Chat);
        assert!(window.try_find("dot-chat-connect").is_some());
        assert!(view.read(cx).busy.is_empty());
        assert!(view.read(cx).dot_live.is_none());
        assert!(view.read(cx).dot_watch.is_none());
        assert!(view.read(cx).data.schedules.is_empty());
    })
    .unwrap();
    cx.run_until_parked();
    let output = cx.capture_screenshot(handle).expect("real WGPU frame");
    assert!(output.pixels().any(|p| p.0 != output.get_pixel(0, 0).0));
    println!(
        "Native UI navigation: two synthetic accounts, target draft protection, cleared masked input, tabs and disconnected state"
    );
}
