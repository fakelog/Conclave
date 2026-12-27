//! Synthetic local preference fixture using the real GPUI window and buttons.
use super::{View, appearance_dark};
use conclave::{
    Snapshot, Store,
    local_settings::{AppearancePreference, LocalSettings},
};
use gpui_kit::{
    AppContext as _, Bounds, Entity, WindowBounds, WindowOptions, component::Theme, px, size,
    test::TestWindowExt,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[test]
fn persistent_appearance_native_offscreen_window() {
    std::thread::Builder::new()
        .name("conclave-appearance-fixture".into())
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
    let mut data = Snapshot::default();
    store
        .save_local_settings(
            &mut data,
            LocalSettings {
                appearance: AppearancePreference::Dark,
                ..LocalSettings::default()
            },
        )
        .unwrap();
    let data = store.load().unwrap();
    let view_cell = Rc::new(RefCell::new(None::<Entity<View>>));
    let capture = view_cell.clone();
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
                    size: size(px(1400.), px(1200.)),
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
        window.render_frame(cx);
        assert!(view.read(cx).dark, "saved dark must apply at startup");
        assert!(
            Theme::global(cx).is_dark(),
            "GPUI theme matches application surfaces"
        );
        assert_eq!(
            view.read(cx).data.local_settings.appearance,
            AppearancePreference::Dark
        );
        window.click("app-settings-open", cx);
        crate::app_settings::click_settings_page(window, "General & Security", cx);
        for button in ["appearance-light", "appearance-dark", "appearance-system"] {
            assert!(window.find(button).visible(), "appearance button {button}");
        }
        assert!(!view.read(cx).data.local_settings.dot_live_notifications);
        assert_eq!(
            window.find("settings-notification-test").disabled(),
            Some(true)
        );
        window
            .within("settings-dot-notifications")
            .click("check", cx);
        assert!(
            view.read(cx)
                .store
                .load()
                .unwrap()
                .local_settings
                .dot_live_notifications
        );
        assert_ne!(
            window.find("settings-notification-test").disabled(),
            Some(true)
        );
        // Do not click the test button on a real OS backend; the separate
        // TestAppContext fixture verifies its generic payload without showing it.
        window
            .within("settings-dot-notifications")
            .click("check", cx);
        assert!(
            !view
                .read(cx)
                .store
                .load()
                .unwrap()
                .local_settings
                .dot_live_notifications
        );
        window.click("appearance-light", cx);
        assert!(!view.read(cx).dark);
        assert!(!Theme::global(cx).is_dark());
        assert_eq!(
            view.read(cx)
                .store
                .load()
                .unwrap()
                .local_settings
                .appearance,
            AppearancePreference::Light
        );
        window.click("appearance-dark", cx);
        assert!(view.read(cx).dark);
        assert!(Theme::global(cx).is_dark());
        assert_eq!(
            view.read(cx)
                .store
                .load()
                .unwrap()
                .local_settings
                .appearance,
            AppearancePreference::Dark
        );
        window.click("appearance-system", cx);
        let actual = appearance_dark(AppearancePreference::System, window.appearance());
        assert_eq!(view.read(cx).dark, actual);
        assert_eq!(Theme::global(cx).is_dark(), actual);
        assert_eq!(
            view.read(cx)
                .store
                .load()
                .unwrap()
                .local_settings
                .appearance,
            AppearancePreference::System
        );
        assert!(view.read(cx).data.accounts.is_empty());
        assert!(view.read(cx).busy.is_empty());
    })
    .unwrap();
    cx.run_until_parked();
    let output = cx
        .capture_screenshot(handle)
        .expect("offscreen actual appearance frame");
    assert!(output.pixels().any(|p| p.0 != output.get_pixel(0, 0).0));
    println!(
        "Conclave local appearance: saved Dark at startup; actual GPUI Light/Dark/System button selections applied and persisted; System follows observed window appearance; no account/network."
    );
}
