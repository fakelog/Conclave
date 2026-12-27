//! Synthetic local preference fixture using the real GPUI window and buttons.
use super::{Selection, View, appearance_dark};
use conclave::{
    Account, Delivery, Message, Provider, Role, Snapshot, Store,
    local_settings::{AppearancePreference, LocalSettings},
};
use gpui_kit::{
    App, AppContext as _, Bounds, Entity, Hsla, Pixels, SharedString, WindowBounds, WindowOptions,
    component::{Theme, ThemeColor, ThemeMode, ThemeTokens},
    px, size,
    test::TestWindowExt,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

type Palette = (ThemeColor, ThemeTokens, gpui_kit::base::ColorTokens);

fn current_palette(cx: &App) -> Palette {
    let theme = Theme::global(cx);
    (
        theme.colors,
        theme.tokens,
        gpui_kit::base::Theme::global(cx).tokens.colors,
    )
}

/// Independent stock witness: sample both library-registered modes before
/// constructing any Conclave View. No app color constants or RGB expectations.
fn stock_palettes(cx: &mut App) -> [Palette; 2] {
    Theme::change(ThemeMode::Light, None, cx);
    let light = current_palette(cx);
    Theme::change(ThemeMode::Dark, None, cx);
    let dark = current_palette(cx);
    Theme::change(ThemeMode::Light, None, cx);
    assert_ne!(light, dark);
    [light, dark]
}

fn assert_stock(cx: &App, palettes: &[Palette; 2], dark: bool) {
    assert_eq!(Theme::global(cx).is_dark(), dark);
    assert_eq!(
        current_palette(cx),
        palettes[usize::from(dark)],
        "Conclave must not mutate the GPUI Kit stock palette"
    );
}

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
    let palettes = cx.update(stock_palettes);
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
        assert_stock(cx, &palettes, true);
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
        assert_stock(cx, &palettes, false);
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
        assert_stock(cx, &palettes, true);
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
        assert_stock(cx, &palettes, actual);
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

/// Offscreen painted witness, not a recreation of app geometry. Only counts
/// pixels inside actual registered element bounds, using the stock colors
/// sampled before the app view. The tolerance allows WGPU color rounding.
fn count_token(image: &image::RgbaImage, bounds: Bounds<Pixels>, scale: f32, token: Hsla) -> usize {
    let color = token.to_rgb();
    assert!(color.a > 0.99, "pixel witness needs an opaque stock token");
    let rgb = [color.r, color.g, color.b].map(|value| (255. * value).round() as u8);
    let x0 = (f32::from(bounds.origin.x) * scale).max(0.) as u32;
    let y0 = (f32::from(bounds.origin.y) * scale).max(0.) as u32;
    let x1 =
        (f32::from(bounds.origin.x + bounds.size.width) * scale).min(image.width() as f32) as u32;
    let y1 =
        (f32::from(bounds.origin.y + bounds.size.height) * scale).min(image.height() as f32) as u32;
    (y0..y1)
        .map(|y| {
            (x0..x1)
                .filter(|&x| {
                    image.get_pixel(x, y).0[..3]
                        .iter()
                        .zip(rgb)
                        .all(|(a, b)| a.abs_diff(b) <= 4)
                })
                .count()
        })
        .sum()
}

fn contrast(a: Hsla, b: Hsla) -> f32 {
    fn luminance(c: Hsla) -> f32 {
        let c = c.to_rgb();
        let [r, g, b] = [c.r, c.g, c.b].map(|v| {
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[test]
fn stock_chat_palette_native_offscreen_window() {
    std::thread::Builder::new()
        .name("conclave-stock-palette".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_chat_palette)
        .unwrap()
        .join()
        .unwrap();
}

fn exercise_chat_palette() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let mut a = Account::new(
        "Palette fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    a.remote_profile = Some("fixture-profile".into());
    a.remote_room = Some("fixture-room".into());
    let account = a.id;
    data.add_account(a).unwrap();
    let user = Message::new(
        Role::User,
        "Opaque user text witness".into(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    let assistant = Message::new(
        Role::Assistant,
        "Opaque assistant text witness".into(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    let (user_id, assistant_id) = (user.id, assistant.id);
    data.append(account, user).unwrap();
    data.append(account, assistant).unwrap();
    store
        .save_local_settings(
            &mut data,
            LocalSettings {
                appearance: AppearancePreference::Dark,
                ..LocalSettings::default()
            },
        )
        .unwrap();
    let view_cell = Rc::new(RefCell::new(None::<Entity<View>>));
    let capture = view_cell.clone();
    let mut cx = gpui_kit::HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(gpui_kit::assets::Assets),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(gpui_kit::init);
    let palettes = cx.update(stock_palettes);
    let opening = cx.update(move |cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Default::default(),
                    size: size(px(1440.), px(1000.)),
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
    let mut frames = Vec::new();
    for dark in [true, false] {
        let (bounds, scale) = cx
            .update_window(handle, |_, window, app| {
                window.render_frame(app);
                if !dark {
                    window.click("app-settings-open", app);
                    crate::app_settings::click_settings_page(window, "General & Security", app);
                    window.click("appearance-light", app);
                    assert_stock(app, &palettes, false);
                    window.click("app-settings-back", app);
                    window.render_frame(app);
                }
                if view.read(app).selection != Selection::Account(account) {
                    window.click(SharedString::from(format!("account-{account}")), app);
                }
                assert!(view.read(app).selection == Selection::Account(account));
                if !view.read(app).inspector {
                    window.click("conversation-identity-pill", app);
                }
                view.update(app, |v, cx| {
                    v.composer.update(cx, |i, cx| {
                        i.set_value("Opaque composer text witness", window, cx)
                    });
                    cx.notify();
                });
                window.render_frame(app);
                assert_stock(app, &palettes, dark);
                assert!(
                    window
                        .find(SharedString::from(format!("account-{account}")))
                        .selected()
                        == Some(true)
                );
                assert_eq!(window.find("send").disabled(), Some(true));
                assert!(view.read(app).credentials.is_empty());
                assert!(view.read(app).busy.is_empty());
                // Move the pointer away from the selected row; don't sample a
                // hover variant in place of its persistent selected token.
                window.hover("conversation-composer", app);
                window.render_frame(app);
                let ids = [
                    SharedString::from("sidebar-direct-list"),
                    SharedString::from(format!("account-{account}")),
                    SharedString::from(format!("chat-message-{user_id}")),
                    SharedString::from(format!("chat-message-{assistant_id}")),
                    SharedString::from("conversation-composer"),
                    SharedString::from("conversation-composer-frame"),
                    SharedString::from("workbench-scroll"),
                    SharedString::from("app-settings-open"),
                ];
                let bounds = ids.map(|id| {
                    let element = window.find(id.clone());
                    assert!(element.visible(), "missing visible {id}");
                    element.bounds()
                });
                (bounds, window.scale_factor())
            })
            .unwrap();
        cx.run_until_parked();
        let image = cx
            .capture_screenshot(handle)
            .expect("actual GPUI-fast WGPU palette frame");
        let key = if dark {
            "CONCLAVE_STOCK_DARK_SMOKE_SCREENSHOT"
        } else {
            "CONCLAVE_STOCK_LIGHT_SMOKE_SCREENSHOT"
        };
        if let Some(path) = std::env::var_os(key) {
            image.save(path).unwrap();
        }
        cx.update(|app| assert_stock(app, &palettes, dark));
        let (colors, _, _) = &palettes[usize::from(dark)];
        // The same stock roles are checked in both modes, never guessed by
        // sampling light or dark app literals. The text/paint contrast check
        // measures actual opaque pixels and validates stock text pair contrast.
        let witnesses = [
            (0, "sidebar fill", colors.sidebar, 80),
            (1, "selected row fill", colors.button_primary, 80),
            (1, "selected row text", colors.button_primary_foreground, 8),
            (2, "user bubble fill", colors.secondary, 80),
            (2, "user bubble text", colors.secondary_foreground, 8),
            (2, "user bubble border", colors.border, 16),
            (3, "assistant bubble fill", colors.popover, 80),
            (3, "assistant bubble text", colors.popover_foreground, 8),
            (3, "assistant bubble border", colors.border, 16),
            (4, "chat surface", colors.background, 80),
            (5, "composer fill", colors.popover, 80),
            (5, "composer text", colors.popover_foreground, 8),
            (5, "composer border", colors.border, 16),
            (6, "inspector fill", colors.sidebar, 80),
            (6, "inspector text", colors.sidebar_foreground, 8),
            (6, "inspector card border", colors.border, 16),
            (7, "settings profile fill", colors.button_secondary, 100),
            (
                7,
                "settings profile text",
                colors.button_secondary_foreground,
                8,
            ),
        ];
        for (index, name, token, min) in witnesses {
            let pixels = count_token(&image, bounds[index], scale, token);
            assert!(
                pixels >= min,
                "{name} stock color absent in {} theme: {pixels} < {min}",
                if dark { "dark" } else { "light" }
            );
        }
        assert_ne!(
            colors.button_secondary, colors.sidebar,
            "profile fill must visibly differ from sidebar"
        );
        assert!(
            contrast(colors.button_secondary, colors.sidebar) > 1.08,
            "profile fill must be distinguishable without custom colors"
        );
        for (name, bg, fg) in [
            ("chat", colors.background, colors.foreground),
            ("user", colors.secondary, colors.secondary_foreground),
            (
                "assistant/composer",
                colors.popover,
                colors.popover_foreground,
            ),
            ("sidebar", colors.sidebar, colors.sidebar_foreground),
            (
                "settings profile",
                colors.button_secondary,
                colors.button_secondary_foreground,
            ),
            (
                "selected",
                colors.button_primary,
                colors.button_primary_foreground,
            ),
        ] {
            let ratio = contrast(bg, fg);
            assert!(ratio >= 4.5, "{name} stock text contrast {ratio:.2}");
        }
        frames.push(image);
    }
    assert_ne!(
        frames[0].as_raw(),
        frames[1].as_raw(),
        "actual palette must visibly switch"
    );
    cx.update_window(handle, |_, _, app| {
        let v = view.read(app);
        assert_eq!(v.data.messages(account).len(), 2);
        assert!(v.credentials.is_empty());
        assert!(v.busy.is_empty());
    })
    .unwrap();
    println!(
        "Stock palette witness: startup/toggle palette equality; real dark/light WGPU sidebar, selected row, user/assistant, composer fill/text/borders and inspector fill; no credentials/network."
    );
}
