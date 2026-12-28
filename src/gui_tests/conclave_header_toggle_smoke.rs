//! Actual native header and conditional status feedback at standard/narrow widths.
use super::{DotPane, Selection, View, WorkbenchPage};
use conclave::{Account, Provider, RoomMode, Snapshot, Store};
use gpui_kit::{
    AppContext as _, Bounds, Entity, SharedString, WindowBounds, WindowOptions, px, size,
    test::TestWindowExt,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};
#[test]
fn chat_header_owns_unique_inspector_toggle() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            for (width, height) in [(1440., 900.), (1024., 768.)] {
                exercise(width, height);
            }
        })
        .unwrap()
        .join()
        .unwrap();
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
    ] {
        let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some(format!("fixture-profile-{suffix}"));
        a.remote_room = Some(format!("fixture-room-{suffix}"));
        ids.push(a.id);
        data.add_account(a).unwrap();
    }
    let direct = ids[0];
    let member = ids[1];
    let room = data
        .create_owned_room("Release planning", vec![member], RoomMode::Manual)
        .unwrap();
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
    let header_contains_toggle = |w: &gpui_kit::Window, id: &'static str| {
        assert_eq!(
            w.find_all("toggle-inspector").len(),
            1,
            "only one inspector control"
        );
        let header = w.find(id).bounds();
        let toggle = w.find("toggle-inspector").bounds();
        assert!(w.find("toggle-inspector").visible());
        assert!(
            toggle.origin.x >= header.origin.x
                && toggle.origin.x + toggle.size.width <= header.origin.x + header.size.width,
            "toggle is inside header {width}x{height}: {header:?}, {toggle:?}"
        );
        assert!(
            toggle.origin.y >= header.origin.y
                && toggle.origin.y + toggle.size.height <= header.origin.y + header.size.height
        );
        if id == "conversation-header" {
            let capsule = w.find("conversation-identity-pill").bounds();
            for control in [
                "refresh-room",
                "workbench-export",
                "direct-search-toggle",
                "dot-chat-connect",
                "pin-account",
                "group-members-workbench",
                "stop",
                "native-open-from-chat",
                "toggle-inspector",
            ] {
                if let Some(action) = w.try_find(control) {
                    let bounds = action.bounds();
                    assert!(
                        action.visible(),
                        "header action must be visible at {width}: {control}"
                    );
                    assert!(
                        bounds.origin.x >= capsule.origin.x + capsule.size.width,
                        "no capsule/action overlap at {width}: {control}, capsule={capsule:?}, action={bounds:?}"
                    );
                    assert!(
                        bounds.origin.x + bounds.size.width <= header.origin.x + header.size.width
                    );
                }
            }
        }
    };
    let capture_frame = |cx: &mut gpui_kit::HeadlessAppContext, name: &str| {
        cx.run_until_parked();
        let image = cx
            .capture_screenshot(handle)
            .expect("actual GPUI native frame");
        if let Ok(root) = std::env::var("CONCLAVE_HEADER_SCREENSHOT_DIR") {
            image
                .save(format!(
                    "{root}/header-{}x{}-{name}.png",
                    width as u32, height as u32
                ))
                .unwrap();
        }
    };
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click(SharedString::from(format!("account-{direct}")), cx);
        crate::reveal_inspector_section(w, "dot-pane-Chat", cx);
        crate::open_inspector_section(w, "dot-pane-Chat", cx);
        assert!(view.read(cx).selection == Selection::Account(direct));
        assert!(view.read(cx).inspector);
        header_contains_toggle(w, "conversation-header");
        assert!(w.find("pin-account").visible());
        w.click("pin-account", cx);
        assert!(view.read(cx).data.is_account_pinned(direct));
        assert!(
            view.read(cx)
                .store
                .load()
                .unwrap()
                .is_account_pinned(direct)
        );
        w.click("pin-account", cx);
        assert!(
            !view
                .read(cx)
                .store
                .load()
                .unwrap()
                .is_account_pinned(direct)
        );
        w.click("dismiss-inline-status", cx);
        assert!(
            w.try_find("inline-status").is_none(),
            "idle must not reserve footer"
        );
        w.click("conversation-identity-pill", cx);
        assert!(
            !view.read(cx).inspector,
            "upstream identity capsule closes details"
        );
        // GPUI buttons preserve pointer focus policy; find the real Tab stop.
        for _ in 0..64 {
            if w.find("conversation-identity-pill").focused() == Some(true) {
                break;
            }
            w.press("tab", cx);
        }
        assert_eq!(
            w.find("conversation-identity-pill").focused(),
            Some(true),
            "native Button focus"
        );
        w.press("enter", cx);
        assert!(view.read(cx).inspector, "keyboard Enter reopens details");
        assert_eq!(
            w.find("conversation-identity-pill").focused(),
            Some(true),
            "focus retained across redraw"
        );
        w.click("toggle-inspector", cx);
        assert!(!view.read(cx).inspector);
        assert!(w.try_find("workbench-category-Overview").is_none());
        header_contains_toggle(w, "conversation-header");
        assert!(w.find("pin-account").visible());
        // GPUI buttons preserve pointer focus policy; find the real Tab stop.
        for _ in 0..64 {
            if w.find("toggle-inspector").focused() == Some(true) {
                break;
            }
            w.press("tab", cx);
        }
        assert_eq!(
            w.find("toggle-inspector").focused(),
            Some(true),
            "native toolbar Button focus"
        );
        w.press("space", cx);
        assert!(view.read(cx).inspector, "keyboard Space reopens details");
        view.update(cx, |v, cx| {
            v.status = "Synthetic review requires attention".into();
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.find("inline-status").visible());
        assert!(w.find("inline-status-text").visible());
        assert_eq!(view.read(cx).status, "Synthetic review requires attention");
        w.click("dismiss-inline-status", cx);
        assert!(view.read(cx).status.is_empty());
        assert!(w.try_find("inline-status").is_none());
    })
    .unwrap();
    capture_frame(&mut cx, "direct");
    cx.update_window(handle, |_, w, cx| {
        w.click(SharedString::from(format!("room-{room}")), cx);
        header_contains_toggle(w, "conversation-header");
        assert!(w.try_find("pin-account").is_none());
        w.click("toggle-inspector", cx);
        assert!(!view.read(cx).inspector);
        w.click("group-members-workbench", cx);
        assert!(view.read(cx).inspector);
        assert_eq!(view.read(cx).workbench_page, WorkbenchPage::Chat);
        header_contains_toggle(w, "conversation-header");
    })
    .unwrap();
    capture_frame(&mut cx, "group");
    cx.update_window(handle, |_, w, cx| {
        w.click(SharedString::from(format!("account-{direct}")), cx);
        view.update(cx, |v, cx| {
            v.dot_pane = DotPane::Native;
            cx.notify();
        });
        w.render_frame(cx);
        header_contains_toggle(w, "native-layout-header");
        assert!(w.find("native-details-toggle").visible());
        let details = view.read(cx).native.details_open_for_test();
        w.click("toggle-inspector", cx);
        assert!(!view.read(cx).inspector);
        assert_eq!(
            view.read(cx).native.details_open_for_test(),
            details,
            "thread details independent"
        );
        w.click("toggle-inspector", cx);
        assert!(view.read(cx).inspector);
    })
    .unwrap();
    capture_frame(&mut cx, "native");
    cx.update_window(handle, |_, w, cx| {
        w.click("app-settings-open", cx);
        assert!(w.try_find("toggle-inspector").is_none());
        w.click("app-settings-back", cx);
        w.click("add", cx);
        assert!(view.read(cx).adding);
        assert!(w.find("cancel-add").visible());
        w.click("cancel-add", cx);
        assert!(!view.read(cx).adding);
        w.click(SharedString::from(format!("room-{room}")), cx);
        crate::reveal_inspector_section(
            w,
            SharedString::from(format!("manage-member-{member}")),
            cx,
        );
        w.click(SharedString::from(format!("manage-member-{member}")), cx);
        assert!(view.read(cx).group_management);
        assert!(w.try_find("toggle-inspector").is_none());
        assert!(view.read(cx).credentials.is_empty());
        assert!(view.read(cx).busy.is_empty());
        assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
    })
    .unwrap();
    println!(
        "Unique native header toggle {width}x{height}, no idle footer, inline feedback and dismiss, group/native independent, no credentials/network."
    );
}

#[::core::prelude::v1::test]
fn native_chat_connect_preserves_exact_route_and_drafts() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_chat_connect)
        .unwrap()
        .join()
        .unwrap();
}
fn exercise_chat_connect() {
    use gpui_kit::component::WindowExt as _;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let store = Store::new(path.clone()).lock().unwrap();
    let mut data = Snapshot::default();
    let mut ids = Vec::new();
    for name in ["Connect A fixture", "Connect B fixture"] {
        // Unpinned, synthetic accounts; no transport or sign-in occurs.
        let account = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        ids.push(account.id);
        data.add_account(account).unwrap();
    }
    let (a, b) = (ids[0], ids[1]);
    store.save(&data).unwrap();
    let baseline = std::fs::read(&path).unwrap();
    let slot = Rc::new(RefCell::new(None::<Entity<View>>));
    let capture = slot.clone();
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
                    size: size(px(1440.), px(900.)),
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
    let window = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = slot.borrow_mut().take().unwrap();
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        w.click(SharedString::from(format!("account-{a}")), cx);
        let painted_a = view.update(cx, |v, cx| {
            assert!(v.open_inspector_pane(a, DotPane::Chat, w, cx));
            if v.inspector {
                v.toggle_conversation_details(w, cx);
            }
            v.dot_chat_connect_pin(a).unwrap()
        });
        w.render_frame(cx);
        assert!(w.find("dot-chat-connect").visible());
        assert_eq!(w.find("dot-chat-connect").label(), Some("Connect"));
        w.click(SharedString::from(format!("account-{b}")), cx);
        view.update(cx, |v, cx| {
            assert!(v.selection == Selection::Account(b));
            // Session fixture credential and separate unsubmitted masked
            // draft belong to B; stale Connect(A) must touch neither.
            v.credentials
                .set(b, "synthetic-b-installed".into())
                .unwrap();
            let generation = v.credentials.generation(b);
            v.secret
                .update(cx, |i, cx| i.set_value("synthetic-b-draft", w, cx));
            let pane = v.dot_pane;
            let inspector = v.inspector;
            assert!(!v.open_chat_connect(&painted_a, w, cx));
            assert!(v.selection == Selection::Account(b) && v.dot_pane == pane);
            assert_eq!(v.inspector, inspector);
            assert_eq!(v.credentials.generation(b), generation);
            assert_eq!(
                v.credentials.get(b).unwrap().as_str(),
                "synthetic-b-installed"
            );
            assert_eq!(v.secret.read(cx).value().as_ref(), "synthetic-b-draft");
            // The next step on an installed but unbound account is profile
            // discovery. A replacement draft cannot be silently discarded.
            let choose_b = v.dot_chat_connect_pin(b).unwrap();
            assert!(choose_b.destination == DotPane::Profiles);
            assert!(!v.open_chat_connect(&choose_b, w, cx));
            assert_eq!(v.secret.read(cx).value().as_ref(), "synthetic-b-draft");
            assert!(v.status.contains("credential draft"));
            v.secret.update(cx, |i, cx| i.set_value("", w, cx));
        });
        w.render_frame(cx);
        assert_eq!(
            w.find("dot-chat-connect").label(),
            Some("Choose Dot profile")
        );
        w.click("dot-chat-connect", cx);
        w.render_frame(cx);
        let v = view.read(cx);
        assert!(
            v.selection == Selection::Account(b) && v.dot_pane == DotPane::Profiles && v.inspector
        );
        assert!(w.find("list-dots").visible());
        assert!(v.data.account(b).unwrap().remote_profile.is_none());
        assert!(v.busy.is_empty() && v.dot_watch.is_none() && v.dot_live.is_none());
        assert_eq!(
            v.credentials.get(b).unwrap().as_str(),
            "synthetic-b-installed"
        );
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        w.click(SharedString::from(format!("account-{a}")), cx);
        let current = view.update(cx, |v, cx| {
            assert!(v.open_inspector_pane(a, DotPane::Chat, w, cx));
            if v.inspector {
                v.toggle_conversation_details(w, cx);
            }
            let now = v.dot_chat_connect_pin(a).unwrap();
            assert!(now != painted_a);
            assert!(!v.open_chat_connect(&painted_a, w, cx));
            assert!(v.dot_pane == DotPane::Chat && !v.inspector);
            now
        });
        // A retained handler cannot operate through an unrelated modal.
        let dialog = w.open_dialog(cx, |dialog, _, _| dialog.title("Synthetic overlay"));
        assert!(w.has_active_dialog(cx));
        view.update(cx, |v, cx| {
            assert!(!v.open_chat_connect(&current, w, cx));
            assert!(v.dot_pane == DotPane::Chat && !v.inspector);
        });
        w.close_dialog_by_id(dialog, cx);
        view.update(cx, |v, cx| {
            assert!(v.open_inspector_pane(a, DotPane::Native, w, cx));
        });
        w.render_frame(cx);
        // Type into the actual native composer, rather than accessing the
        // private state directly. Center x, y=24 is within its 32px input.
        let composer = w.find("native-layout-composer").bounds();
        w.click_at(
            "native-layout-composer",
            gpui_kit::point(composer.size.width / 2., px(24.)),
            cx,
        );
        w.input("Preserve this unsent Native draft", cx);
        view.update(cx, |v, cx| {
            assert!(v.native.has_draft(cx));
            let inspector = v.inspector;
            assert!(!v.open_chat_connect(&current, w, cx));
            assert!(v.dot_pane == DotPane::Native && v.native.has_draft(cx));
            assert_eq!(v.inspector, inspector);
            assert!(!v.open_inspector_pane(a, DotPane::Settings, w, cx));
            assert!(v.dot_pane == DotPane::Native && v.native.has_draft(cx));
        });
        w.click("native-clear-draft", cx);
        view.update(cx, |v, cx| {
            assert!(!v.native.has_draft(cx));
            assert!(v.open_inspector_pane(a, DotPane::Chat, w, cx));
            if v.inspector {
                v.toggle_conversation_details(w, cx);
            }
        });
        w.render_frame(cx);
        w.click("dot-chat-connect", cx);
        assert!(view.read(cx).dot_pane == DotPane::Settings && view.read(cx).inspector);
        // Clicking the still-visible Connect button for the exact same
        // account while Settings is open preserves that account's draft.
        view.update(cx, |v, cx| {
            v.secret
                .update(cx, |i, cx| i.set_value("synthetic-a-draft", w, cx));
        });
        w.render_frame(cx);
        w.click("dot-chat-connect", cx);
        let v = view.read(cx);
        assert!(
            v.selection == Selection::Account(a) && v.dot_pane == DotPane::Settings && v.inspector
        );
        assert_eq!(v.secret.read(cx).value().as_ref(), "synthetic-a-draft");
        assert_eq!(
            v.credentials.get(b).unwrap().as_str(),
            "synthetic-b-installed"
        );
        assert!(v.credentials.get(a).is_none() && v.busy.is_empty());
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(std::fs::read(path).unwrap(), baseline);
}
