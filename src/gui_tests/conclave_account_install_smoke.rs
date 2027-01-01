//! Synthetic credentials only, no room selected remotely or provider I/O.
use super::{DotPane, Selection, View};
use conclave::{Account, Provider, Snapshot, Store};
use gpui_kit::{
    AppContext as _, Bounds, Entity, Focusable as _, SharedString, WindowBounds, WindowOptions, px,
    size, test::TestWindowExt,
};
use std::{cell::RefCell, rc::Rc, sync::Arc, time::Duration};

#[test]
fn native_account_install_offscreen() {
    std::thread::Builder::new()
        .name("credential-review".into())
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
    let mut ids = Vec::new();
    for name in ["Alpha fixture", "Beta fixture"] {
        let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.set_dot_account_id("fixture-workspace").unwrap();
        ids.push(a.id);
        data.add_account(a).unwrap();
    }
    let (a, b) = (ids[0], ids[1]);
    store.save(&data).unwrap();
    let path = store.path().to_owned();
    let baseline = std::fs::read(&path).unwrap();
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
                    size: size(px(1440.), px(900.)),
                })),
                focus: false,
                show: false,
                ..Default::default()
            },
            cx,
            move |w, cx| {
                let view = cx.new(move |cx| {
                    let mut v = View::new(store, data, w, cx);
                    v.credentials.set(a, "synthetic-old-A".into()).unwrap();
                    v.credentials.set(b, "synthetic-B".into()).unwrap();
                    v.dots.insert(a, Vec::new());
                    v.dots.insert(b, Vec::new());
                    v
                });
                *capture.borrow_mut() = Some(view.clone());
                view
            },
        )
    });
    cx.run_until_parked();
    let handle = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = cell.borrow_mut().take().unwrap();
    let b_generation = cx.update(|app| view.read(app).credentials.generation(b));
    let set_input = |w: &mut gpui_kit::Window, cx: &mut gpui_kit::App, value: &str| {
        view.update(cx, |v, cx| {
            v.secret
                .update(cx, |input, cx| input.set_value(value, w, cx));
            cx.notify();
        });
        w.render_frame(cx);
    };
    let paste_input = |w: &mut gpui_kit::Window, cx: &mut gpui_kit::App, value: &str| {
        let input = view.read(cx).secret.clone();
        input.read(cx).focus_handle(cx).focus(w, cx);
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(value.into()));
        w.press("ctrl-v", cx);
        w.render_frame(cx);
    };
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click(SharedString::from(format!("account-{a}")), cx);
        if w.try_find("dot-pane-Settings").is_none() {
            w.click("workbench-category-Overview", cx);
        }
        super::open_inspector_section(w, "dot-pane-Settings", cx);
        super::reveal_inspector_section(w, "unlock", cx);
        assert_eq!(w.find("unlock").disabled(), Some(true));
        assert_eq!(w.find("unlock").label(), Some("Review credential"));
        assert!(w.try_find("dot-json-import").is_none());
        assert!(w.try_find("dot-session-json-import").is_none());
        set_input(w, cx, "rt_synthetic-fixture");
        w.click("unlock", cx);
        w.render_frame(cx);
        assert!(view.read(cx).install_account_dialog.is_none());
        assert_eq!(
            view.read(cx).credentials.get(a).unwrap().as_str(),
            "synthetic-old-A"
        );
        for invalid in [
            "Bearer\nsynthetic-new-A",
            "synthetic-\tnew-A",
            "{\"accessToken\":\"synthetic-\tnew-A\"}",
        ] {
            paste_input(w, cx, invalid);
            assert!(view.read(cx).secret.read(cx).value().is_empty());
            assert!(view.read(cx).install_account_dialog.is_none());
            assert_eq!(
                view.read(cx).credentials.get(a).unwrap().as_str(),
                "synthetic-old-A"
            );
            assert_eq!(std::fs::read(&path).unwrap(), baseline);
        }
        paste_input(w, cx, " \tBearer synthetic-new-A\r\n");
        assert_eq!(
            view.read(cx).secret.read(cx).value().as_ref(),
            "Bearer synthetic-new-A"
        );
        w.click("unlock", cx);
        w.render_frame(cx);
        assert!(w.find("account-install-confirm").visible());
        assert!(view.read(cx).secret.read(cx).value().is_empty());
        assert_eq!(
            view.read(cx).credentials.get(a).unwrap().as_str(),
            "synthetic-old-A"
        );
        w.click("account-install-cancel", cx);
    })
    .unwrap();
    cx.advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        set_input(w, cx, "synthetic-new-A");
        w.click("unlock", cx);
        w.render_frame(cx);
        view.update(cx, |v, cx| {
            v.credentials.set(a, "synthetic-newer-A".into()).unwrap();
            cx.notify();
        });
        w.render_frame(cx);
        assert_eq!(w.find("account-install-confirm").disabled(), Some(true));
        w.click("account-install-cancel", cx);
    })
    .unwrap();
    cx.advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        paste_input(
            w,
            cx,
            "{\n\t\"accessToken\":\"synthetic-json-A\",\n\t\"chatgptAccountId\":\"fixture-workspace\"\n}",
        );
        super::reveal_inspector_section(w, "unlock", cx);
        w.click("unlock", cx);
    })
    .unwrap();
    cx.advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("account-install-confirm").visible());
        assert!(view.read(cx).secret.read(cx).value().is_empty());
        assert!(
            view.read(cx)
                .status
                .starts_with("Review the credential destination")
        );
        assert_ne!(w.find("account-install-confirm").disabled(), Some(true));
        assert_eq!(
            view.read(cx).credentials.get(a).unwrap().as_str(),
            "synthetic-newer-A"
        );
    })
    .unwrap();
    cx.run_until_parked();
    let image = cx.capture_screenshot(handle).unwrap();
    if let Ok(path) = std::env::var("CONCLAVE_INSTALL_SCREENSHOT") {
        image.save(path).unwrap();
    }
    cx.update_window(handle, |_, w, cx| {
        w.click("account-install-confirm", cx);
        w.render_frame(cx);
        let v = view.read(cx);
        assert_eq!(v.credentials.get(a).unwrap().as_str(), "synthetic-json-A");
        assert_eq!(v.credentials.generation(b), b_generation);
        assert!(v.dots.contains_key(&b));
        assert!(!v.dots.contains_key(&a));
        assert!(v.busy.is_empty() && v.dot_watch.is_none() && v.dot_live.is_none());
        assert!(v.install_account_dialog.is_none());
        assert!(v.status.contains("Remote authentication not checked"));
    })
    .unwrap();
    cx.advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle,|_,w,cx|{
        w.render_frame(cx);
        for (raw, expected) in [
            (r#"{"accessToken":"synthetic-wrong-A","account":{"id":"other-workspace"}}"#, "conflicts"),
            (r#"{"accessToken":"synthetic-forbidden-A","account":{"id":"fixture-workspace"},"sessionToken":"PRIVATE_METADATA"}"#, "session JSON does not match the supported schema"),
        ] {
            set_input(w, cx, raw);
            super::reveal_inspector_section(w, "unlock", cx);
            w.click("unlock", cx);
            w.render_frame(cx);
            let v = view.read(cx);
            assert!(v.install_account_dialog.is_none());
            assert!(v.secret.read(cx).value().is_empty());
            assert!(v.status.contains(expected));
            assert_eq!(v.credentials.get(a).unwrap().as_str(), "synthetic-json-A");
            assert_eq!(v.data.account(a).unwrap().dot_account_id.as_deref(), Some("fixture-workspace"));
            assert_eq!(std::fs::read(&path).unwrap(), baseline);
        }
        set_input(w,cx,r#"{"accessToken":"synthetic-session-A","account":{"id":"fixture-workspace","planType":"private-plan"},"user":{"name":"PRIVATE_METADATA"}}"#);
        super::reveal_inspector_section(w,"unlock",cx);
        w.click("unlock",cx);
        w.render_frame(cx);
        assert!(w.find("account-install-confirm").visible());
        assert!(view.read(cx).secret.read(cx).value().is_empty());
        assert_eq!(view.read(cx).credentials.get(a).unwrap().as_str(),"synthetic-json-A");
    }).unwrap();
    cx.advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert_ne!(w.find("account-install-confirm").disabled(), Some(true));
        w.click("account-install-confirm", cx);
        w.render_frame(cx);
        let v = view.read(cx);
        assert_eq!(
            v.credentials.get(a).unwrap().as_str(),
            "synthetic-session-A"
        );
        assert_eq!(v.credentials.generation(b), b_generation);
        assert!(v.busy.is_empty() && v.dot_watch.is_none() && v.dot_live.is_none());
        assert!(!v.status.contains("PRIVATE_METADATA"));
    })
    .unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), baseline);
    cx.advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    exercise_credential_draft_scope(&mut cx, handle, &view, a, b, &baseline);
}

/// Actual inspector/Settings navigation, masked typing and local route edits.
/// All values and changed routes are synthetic; no provider connection.
fn exercise_credential_draft_scope(
    cx: &mut gpui_kit::HeadlessAppContext,
    handle: gpui_kit::AnyWindowHandle,
    view: &Entity<View>,
    a: conclave::Id,
    b: conclave::Id,
    baseline: &[u8],
) {
    let input = cx.update(|app| view.read(app).secret.clone());
    let generation = cx.update(|app| {
        (
            view.read(app).credentials.generation(a),
            view.read(app).credentials.generation(b),
        )
    });
    let open_connection = |cx: &mut gpui_kit::HeadlessAppContext| {
        cx.update_window(handle, |_, w, app| {
            w.render_frame(app);
            if view.read(app).app_settings_open {
                w.click("app-settings-back", app);
            }
            if view.read(app).selection != Selection::Account(a) || view.read(app).room_creating {
                w.click(SharedString::from(format!("account-{a}")), app);
            }
            if !view.read(app).inspector {
                w.click("conversation-identity-pill", app);
            }
            if w.try_find("dot-pane-Settings").is_none() {
                w.click("workbench-category-Overview", app);
            }
            super::open_inspector_section(w, "dot-pane-Settings", app);
            super::reveal_inspector_section(w, "unlock", app);
            assert!(w.find("unlock").visible());
            assert!(view.read(app).dot_pane == DotPane::Settings);
        })
        .unwrap();
        cx.run_until_parked();
    };
    let type_draft = |w: &mut gpui_kit::Window, app: &mut gpui_kit::App| {
        input.read(app).focus_handle(app).focus(w, app);
        w.input("synthetic-unsubmitted-draft", app);
        assert!(!input.read(app).value().is_empty());
    };
    for exit in [
        "dot-pane-Settings",
        "workbench-category-Memory",
        "workbench-category-Pages",
        "toggle-inspector",
        "close-workbench",
        "app-settings-open",
        "new-room",
    ] {
        open_connection(cx);
        cx.update_window(handle, |_, w, app| {
            assert!(input.read(app).value().is_empty());
            input.read(app).focus_handle(app).focus(w, app);
            w.press("ctrl-z", app);
            assert!(
                input.read(app).value().is_empty(),
                "abandoned credential must not be undoable"
            );
            type_draft(w, app);
            if exit == "dot-pane-Settings" {
                super::reveal_inspector_section(w, exit, app);
            }
            w.click(exit, app);
            assert!(
                input.read(app).value().is_empty(),
                "masked draft survived leaving {exit}"
            );
            view.update(app, |v, cx| {
                // A stale review opener cannot consume invisible input.
                assert!(!v.install_account_route_idle(a, cx));
                v.open_account_install(a, w, cx);
                assert!(v.install_account_dialog.is_none());
            });
        })
        .unwrap();
        cx.run_until_parked();
    }
    open_connection(cx);
    cx.update_window(handle, |_, w, app| {
        type_draft(w, app);
        // Failed/unchanged route edits are not successful scope changes.
        view.update(app, |v, cx| {
            v.edit_proxy
                .update(cx, |i, cx| i.set_value("invalid-proxy", w, cx))
        });
        super::reveal_inspector_section(w, "save-proxy", app);
        w.click("save-proxy", app);
        assert!(!input.read(app).value().is_empty());
        view.update(app, |v, cx| {
            v.edit_proxy
                .update(cx, |i, cx| i.set_value("http://127.0.0.1:18081", w, cx))
        });
        w.click("save-proxy", app);
        assert!(view.read(app).data.account(a).unwrap().proxy.is_some());
        assert!(input.read(app).value().is_empty());
        // Restore the same local fixture's original route explicitly.
        w.click("save-proxy", app);
        assert!(view.read(app).data.account(a).unwrap().proxy.is_none());
        type_draft(w, app);
        view.update(app, |v, cx| {
            v.dot_workspace_id
                .update(cx, |i, cx| i.set_value("fixture-workspace-changed", w, cx))
        });
        super::reveal_inspector_section(w, "dot-workspace-save", app);
        w.click("dot-workspace-save", app);
        assert_eq!(
            view.read(app)
                .data
                .account(a)
                .unwrap()
                .dot_account_id
                .as_deref(),
            Some("fixture-workspace-changed")
        );
        assert!(input.read(app).value().is_empty());
        view.update(app, |v, cx| {
            v.dot_workspace_id
                .update(cx, |i, cx| i.set_value("fixture-workspace", w, cx))
        });
        w.click("dot-workspace-save", app);
        assert_eq!(
            view.read(app)
                .data
                .account(a)
                .unwrap()
                .dot_account_id
                .as_deref(),
            Some("fixture-workspace")
        );
        let v = view.read(app);
        assert_eq!(
            (v.credentials.generation(a), v.credentials.generation(b)),
            generation
        );
        assert!(v.busy.is_empty() && v.dot_watch.is_none() && v.dot_live.is_none());
        assert!(v.install_account_dialog.is_none());
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
    })
    .unwrap();
}
