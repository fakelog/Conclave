//! Synthetic structural preview with actual GPUI offscreen pointer events.
use super::{DotPane, Selection, View, WorkbenchPage};
use conclave::{Account, Delivery, Message, Provider, Role, RoomMode, Snapshot, Store};
use gpui_kit::{
    AppContext as _, Bounds, Entity, ScrollDelta, SharedString, WindowBounds, WindowOptions, point,
    px, size, test::TestWindowExt,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[test]
fn responsive_workbench_layout_offscreen() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            for (width, height) in [(1440., 900.), (1024., 768.)] {
                exercise(width, height);
            }
        })
        .unwrap()
        .join()
        .unwrap()
}

fn exercise(width: f32, height: f32) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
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
    let local = Account::new(
        "Deferred provider",
        Provider::Hermes,
        Provider::Hermes.default_url(),
        Provider::Hermes.default_model(),
    )
    .unwrap();
    let local_id = local.id;
    data.add_account(local).unwrap();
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
        let image = cx.capture_screenshot(handle).expect("actual GPUI frame");
        assert!(image.pixels().any(|p| p.0 != image.get_pixel(0, 0).0));
        if let Ok(root) = std::env::var("CONCLAVE_LAYOUT_SCREENSHOT_DIR") {
            image
                .save(format!(
                    "{root}/layout-{}x{}-{suffix}.png",
                    width as u32, height as u32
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
        assert_eq!(view.read(cx).workbench_page, WorkbenchPage::Chat);
        for id in [
            "dot-pane-Chat",
            "workbench-category-Overview",
            "workbench-category-Memory",
            "workbench-category-Pages",
            "workbench-category-Workspace",
            "workbench-category-Advanced",
            "app-settings-open",
            "dot-chat-connect",
            "direct-search-toggle",
            "toggle-inspector",
        ] {
            assert!(w.find(id).visible(), "{width}: {id}");
        }
        for id in [
            "workbench-prompts",
            "workbench-context",
            "workbench-export",
            "read-context",
            "review-transcript-html",
            "vault-open",
            "appearance-dark",
        ] {
            assert!(w.try_find(id).is_none(), "{width}: hidden {id}");
        }
    })
    .unwrap();
    capture_frame(&mut cx, "chat");
    cx.update_window(handle, |_, w, cx| {
        w.click("collapse-workbench-section", cx);
        assert!(w.try_find("refresh-room").is_none());
        w.click("collapse-workbench-section", cx);
        assert!(w.find("refresh-room").visible());
        w.click("workbench-category-Memory", cx);
        assert!(w.find("dot-memory-count").visible());
        assert!(w.try_find("refresh-room").is_none());
        w.click("workbench-category-Pages", cx);
        assert!(w.find("dot-library-read").visible());
        w.click("workbench-category-Advanced", cx);
        assert!(
            w.try_find("dot-prepare-image").is_some(),
            "Media section exists"
        );
        let mut scroll_steps = 0;
        while !w.find("dot-prepare-image").visible() && scroll_steps < 12 {
            w.scroll(
                "workbench-scroll",
                ScrollDelta::Pixels(point(px(0.), px(-180.))),
                cx,
            );
            scroll_steps += 1;
        }
        assert!(
            w.find("dot-prepare-image").visible(),
            "Media prepare is reachable by actual scroll"
        );
        assert!(
            w.find("workbench-category-Overview").visible(),
            "category header stays fixed when body scrolls"
        );
        println!(
            "Media prepare reached at {width}x{height} after {scroll_steps} actual scroll steps"
        );
        if scroll_steps > 0 {
            w.scroll(
                "workbench-scroll",
                ScrollDelta::Pixels(point(px(0.), px(2160.))),
                cx,
            );
        }
    })
    .unwrap();
    cx.update_window(handle, |_, w, cx| {
        if w.try_find("workbench-prompts").is_none() {
            w.click("workbench-category-Workspace", cx);
        }
        w.click("workbench-prompts", cx);
        assert!(w.find("prompt-save-local").visible());
        assert!(w.try_find("vault-open").is_none());
        if w.try_find("workbench-context").is_none() {
            w.click("workbench-category-Workspace", cx);
        }
        w.click("workbench-context", cx);
        assert!(w.find("read-context").visible());
        if w.try_find("workbench-export").is_none() {
            w.click("workbench-category-Workspace", cx);
        }
        w.click("workbench-export", cx);
        assert!(w.find("review-transcript-html").visible());
        assert!(w.try_find("read-context").is_none());
    })
    .unwrap();
    capture_frame(&mut cx, "export");
    cx.update_window(handle, |_, w, cx| {
        w.click("app-settings-open", cx);
        assert!(w.find("vault-open").visible());
        assert!(w.find("appearance-dark").visible());
        assert!(w.try_find("review-transcript-html").is_none());
    })
    .unwrap();
    capture_frame(&mut cx, "settings");
    cx.update_window(handle, |_, w, cx| {
        w.click("app-settings-back", cx);
        assert!(!view.read(cx).app_settings_open);
        w.click(SharedString::from(format!("room-{room}")), cx);
        assert_eq!(view.read(cx).workbench_page, WorkbenchPage::Chat);
        assert!(w.find("group-members-workbench").visible());
        assert!(w.find("observe-group").visible());
        assert!(w.try_find("workbench-category-Memory").is_none());
        assert!(w.try_find("workbench-category-Advanced").is_none());
        assert!(w.try_find("vault-open").is_none());
        assert!(view.read(cx).busy.is_empty());
        assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), before);
    })
    .unwrap();
    capture_frame(&mut cx, "group");
    // Visibility-only regressions. No action here contacts any provider.
    cx.update_window(handle, |_, w, cx| {
        w.click(SharedString::from(format!("account-{direct}")), cx);
        // Simulate the already-open Native surface to check the target
        // transition independently from advanced category navigation.
        view.update(cx, |v, cx| {
            v.dot_pane = DotPane::Native;
            cx.notify();
        });
        w.render_frame(cx);
        w.click(SharedString::from(format!("account-{local_id}")), cx);
        assert!(view.read(cx).dot_pane == DotPane::Chat);
        assert!(view.read(cx).selection == Selection::Account(local_id));
        assert_eq!(view.read(cx).workbench_page, WorkbenchPage::Chat);
        w.click("app-settings-open", cx);
        w.click("add", cx);
        assert!(!view.read(cx).app_settings_open && view.read(cx).adding);
        assert!(w.find("cancel-add").visible());
        assert!(
            w.try_find("unlock").is_none(),
            "previous credential target hidden"
        );
        view.update(cx, |v, cx| {
            v.secret.update(cx, |i, cx| {
                i.set_value("synthetic new-account draft", w, cx)
            })
        });
        w.click("cancel-add", cx);
        assert!(view.read(cx).secret.read(cx).value().is_empty());
        // A same-selection sidebar click also cancels and sanitizes the form.
        w.click("add", cx);
        view.update(cx, |v, cx| {
            v.secret
                .update(cx, |i, cx| i.set_value("synthetic draft two", w, cx))
        });
        w.click(SharedString::from(format!("account-{local_id}")), cx);
        assert!(!view.read(cx).adding);
        assert!(view.read(cx).secret.read(cx).value().is_empty());
        w.click("app-settings-open", cx);
        w.click("new-room", cx);
        assert!(!view.read(cx).app_settings_open && view.read(cx).room_creating);
        assert!(w.find("create-room").visible());
        assert!(w.try_find("unlock").is_none());
        w.click(SharedString::from(format!("account-{local_id}")), cx);
        assert!(!view.read(cx).room_creating);
        // Add with old auxiliary page and hidden inspector: new account must
        // get its own default connection pane and visible workbench.
        view.update(cx, |v, cx| {
            v.workbench_page = WorkbenchPage::Export;
            v.inspector = false;
            cx.notify();
        });
        w.click("add", cx);
        view.update(cx, |v, cx| {
            v.choose_provider(Provider::Dot, w, cx);
            v.name
                .update(cx, |i, cx| i.set_value("Local only new account", w, cx));
        });
        w.click("save-account", cx);
        assert!(!view.read(cx).adding && view.read(cx).inspector);
        assert_eq!(view.read(cx).workbench_page, WorkbenchPage::Chat);
        assert!(view.read(cx).dot_pane == DotPane::Settings);
        assert!(view.read(cx).busy.is_empty());
        assert!(view.read(cx).secret.read(cx).value().is_empty());
    })
    .unwrap();
}
