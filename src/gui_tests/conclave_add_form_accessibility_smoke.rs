//! Native AddBot accessibility integration. Synthetic local fixtures only.
use super::{Selection, View};
use conclave::{Provider, Snapshot, Store};
use gpui_kit::{
    AppContext as _, Bounds, Entity, Focusable as _, Role, ScrollDelta, WindowBounds,
    WindowOptions, point, px, size,
    test::{TestQueryExt, TestWindowExt},
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[test]
fn add_form_accessibility_standard() {
    run(1440., 900., "CONCLAVE_ADD_FORM_STANDARD");
}
#[test]
fn add_form_accessibility_compact() {
    run(1024., 768., "CONCLAVE_ADD_FORM_COMPACT");
}

fn run(width: f32, height: f32, screenshot: &'static str) {
    std::thread::Builder::new()
        .name("add-form-accessibility-fixture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || exercise(width, height, screenshot))
        .unwrap()
        .join()
        .unwrap();
}
fn exercise(width: f32, height: f32, screenshot: &str) {
    const MOCK_A: &str = "FAKE-FIXTURE-AAAAAAAA";
    const MOCK_Z: &str = "FAKE-FIXTURE-ZZZZZZZZ";
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let data = Snapshot::default();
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
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("add", cx);
        w.render_frame(cx);
        assert!(w.find("add-bot-dialog").visible());
        let dot = w.find(Provider::Dot.label());
        assert_eq!(dot.role(), Some(Role::Button));
        assert_eq!(dot.selected(), Some(true));
        assert_eq!(dot.author_id(), Some("conclave.add-bot.provider.Dot"));
        // Default Dot form contains name, format and masked credential only.
        for id in [
            "add-account-endpoint",
            "add-account-model",
            "add-account-proxy",
            "add-dot-workspace",
        ] {
            assert!(w.try_find(id).is_none(), "unexpected default field {id}");
        }
        for id in [
            "add-dot-format-raw",
            "add-dot-format-minimal",
            "add-dot-format-session",
        ] {
            assert!(
                w.try_find(id).is_none(),
                "format selector should not be required"
            );
        }
        for (id, author, label, role) in [
            (
                "add-account-name",
                "conclave.add-bot.name",
                "Account label",
                Role::TextInput,
            ),
            (
                "add-account-credential",
                "conclave.add-bot.credential",
                "New account session credential (optional)",
                Role::PasswordInput,
            ),
        ] {
            let snap = w.find(id);
            assert_eq!(snap.role(), Some(role), "role {id}");
            assert_eq!(snap.author_id(), Some(author), "author {id}");
            assert_eq!(snap.label(), Some(label), "label {id}");
        }
        // Advanced network configuration remains explicit; Dot never needs Model.
        w.click("add-dot-advanced", cx);
        w.render_frame(cx);
        for (id, author, label, role) in [
            (
                "add-account-endpoint",
                "conclave.add-bot.endpoint",
                "Endpoint",
                Role::UrlInput,
            ),
            (
                "add-account-proxy",
                "conclave.add-bot.proxy",
                "Per-account proxy (optional)",
                Role::TextInput,
            ),
            (
                "add-dot-workspace",
                "conclave.add-bot.dot-workspace",
                "ChatGPT workspace ID (optional)",
                Role::TextInput,
            ),
        ] {
            let snap = w.find(id);
            assert_eq!(snap.role(), Some(role), "role {id}");
            assert_eq!(snap.author_id(), Some(author), "author {id}");
            assert_eq!(snap.label(), Some(label), "label {id}");
        }
        assert!(w.try_find("add-account-model").is_none());
        w.click("add-dot-advanced", cx);
        w.render_frame(cx);
        assert!(w.try_find("add-account-endpoint").is_none());
        // Actual pointer focus on first input then sequential keyboard
        // traversal; the modal's sole body scroll reveals lower fields.
        if !w.find("add-account-name").visible() {
            w.scroll(
                "add-bot-dialog",
                ScrollDelta::Pixels(point(px(0.), px(-150.))),
                cx,
            );
        }
        w.click("add-account-name", cx);
        assert_eq!(w.find("add-account-name").focused(), Some(true));
        w.input("Synthetic bot", cx);
        for _ in 0..8 {
            w.press("tab", cx);
            w.render_frame(cx);
            if w.find("add-account-credential").focused() == Some(true) {
                break;
            }
        }
        assert_eq!(
            w.find("add-account-credential").focused(),
            Some(true),
            "keyboard reaches masked credential"
        );
        w.input(MOCK_A, cx);
        assert_eq!(view.read(cx).add_secret.read(cx).value().as_ref(), MOCK_A);
        assert!(view.read(cx).add_secret.read(cx).presentation().is_masked());
        assert_eq!(w.find("add-account-credential").value(), None);
        assert!(w.elements().iter().all(|e| {
            [e.label(), e.description(), e.value()]
                .into_iter()
                .flatten()
                .all(|v| !v.contains(MOCK_A))
        }));
        w.press("tab", cx);
        w.render_frame(cx);
        assert_ne!(w.find("add-account-credential").focused(), Some(true));
        for _ in 0..5 {
            let field = w.find("add-account-credential").bounds();
            let pane = w.find("add-bot-dialog").bounds();
            if field.origin.y + field.size.height <= pane.origin.y + pane.size.height {
                break;
            }
            w.scroll(
                "add-bot-dialog",
                ScrollDelta::Pixels(point(px(0.), px(-120.))),
                cx,
            );
            w.render_frame(cx);
        }
        let field = w.find("add-account-credential").bounds();
        let pane = w.find("add-bot-dialog").bounds();
        assert!(
            field.origin.y >= pane.origin.y
                && field.origin.y + field.size.height <= pane.origin.y + pane.size.height
        );
        assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
    })
    .unwrap();
    // Complete entrance animation on headless virtual time. Accessibility
    // exists from the first frame, but opacity may still be zero there.
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    let field_bounds = cx
        .update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            for _ in 0..5 {
                let field = w.find("add-account-credential").bounds();
                let pane = w.find("add-bot-dialog").bounds();
                if field.origin.y >= pane.origin.y
                    && field.origin.y + field.size.height <= pane.origin.y + pane.size.height
                {
                    break;
                }
                w.scroll(
                    "add-bot-dialog",
                    ScrollDelta::Pixels(point(px(0.), px(-120.))),
                    cx,
                );
            }
            let field = w.find("add-account-credential").bounds();
            let pane = w.find("add-bot-dialog").bounds();
            assert!(
                field.origin.y >= pane.origin.y
                    && field.origin.y + field.size.height <= pane.origin.y + pane.size.height
            );
            field
        })
        .unwrap();
    let frame_a = cx.capture_screenshot(handle).expect("masked WGPU frame A");
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            v.add_secret.update(cx, |i, cx| i.set_value(MOCK_Z, w, cx))
        });
        w.render_frame(cx);
        assert_eq!(w.find("add-account-credential").value(), None);
        assert!(w.elements().iter().all(|e| {
            [e.label(), e.description(), e.value()]
                .into_iter()
                .flatten()
                .all(|v| !v.contains(MOCK_Z))
        }));
        assert_eq!(w.find("add-account-credential").bounds(), field_bounds);
        assert!(view.read(cx).add_secret.read(cx).presentation().is_masked());
    })
    .unwrap();
    cx.run_until_parked();
    let frame_z = cx.capture_screenshot(handle).expect("masked WGPU frame Z");
    // Different equal-length plaintext must produce identical pixels in the
    // credential field when unfocused. Compare the interior, not animation shadows.
    let sx = frame_a.width() as f32 / width;
    let sy = frame_a.height() as f32 / height;
    let x = (field_bounds.origin.x.as_f32() * sx).ceil() as u32 + 4;
    let y = (field_bounds.origin.y.as_f32() * sy).ceil() as u32 + 4;
    let fw = (field_bounds.size.width.as_f32() * sx).floor() as u32 - 8;
    let fh = (field_bounds.size.height.as_f32() * sy).floor() as u32 - 8;
    assert!(fw > 10 && fh > 10);
    assert_eq!(
        image::imageops::crop_imm(&frame_a, x, y, fw, fh).to_image(),
        image::imageops::crop_imm(&frame_z, x, y, fw, fh).to_image(),
        "masked pixels depend on plaintext"
    );
    if let Some(path) = std::env::var_os(screenshot) {
        frame_z.save(path).unwrap();
    }
    // A matching background crop would also compare equal if the modal
    // were transparent. Prove the filled mask is visibly different from an
    // empty field, while A and Z above produce the same displayed pixels.
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            v.add_secret.update(cx, |i, cx| i.set_value("", w, cx))
        });
        w.render_frame(cx);
        assert_eq!(w.find("add-account-credential").bounds(), field_bounds);
    })
    .unwrap();
    let frame_empty = cx
        .capture_screenshot(handle)
        .expect("empty field WGPU frame");
    assert_ne!(
        image::imageops::crop_imm(&frame_z, x, y, fw, fh).to_image(),
        image::imageops::crop_imm(&frame_empty, x, y, fw, fh).to_image(),
        "filled mask was not visibly rendered"
    );
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            v.add_secret.update(cx, |i, cx| i.set_value(MOCK_A, w, cx))
        });
        w.render_frame(cx);
        w.click("cancel-add", cx);
        assert!(view.read(cx).add_secret.read(cx).value().is_empty());
        assert!(view.read(cx).data.accounts.is_empty());
        assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
    })
    .unwrap();
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("add", cx);
        w.render_frame(cx);
        // Provider choice explicitly updates scratch fields as before.
        w.click(Provider::Dot.label(), cx);
        w.render_frame(cx);
        w.click(Provider::Qwen.label(), cx);
        w.render_frame(cx);
        assert_eq!(view.read(cx).new_provider, Provider::Qwen);
        assert_eq!(w.find(Provider::Qwen.label()).selected(), Some(true));
        assert!(w.try_find(Provider::Dot.label()).is_none());
        w.click(Provider::Qwen.label(), cx);
        w.render_frame(cx);
        assert_eq!(w.find(Provider::Dot.label()).selected(), Some(false));
        assert!(view.read(cx).add_secret.read(cx).value().is_empty());
        view.update(cx, |v, cx| {
            v.add_secret.update(cx, |i, cx| i.set_value(MOCK_Z, w, cx))
        });
        w.press("escape", cx);
        assert!(view.read(cx).add_dialog.is_none());
        assert!(view.read(cx).add_secret.read(cx).value().is_empty());
    })
    .unwrap();
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("add", cx);
        w.render_frame(cx);
        w.click("add-account-name", cx);
        w.input("Synthetic saved bot", cx);
        w.click("save-account", cx);
        w.render_frame(cx);
        let v = view.read(cx);
        assert!(v.add_dialog.is_none() && v.add_secret.read(cx).value().is_empty());
        assert_eq!(v.data.accounts.len(), 1);
        assert!(matches!(v.selection, Selection::Account(_)));
        assert!(v.busy.is_empty() && v.dot_live.is_none() && v.credentials.is_empty());
    })
    .unwrap();
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    exercise_reviewed_dot_creation(&mut cx, handle, &view);
    println!(
        "AddBot accessibility WGPU {:?}: native role/author/label, focus/Tab, masked pixels identical and no accessible value, explicit local save/cancel/ESC",
        frame_a.dimensions()
    );
}

fn exercise_reviewed_dot_creation(
    cx: &mut gpui_kit::HeadlessAppContext,
    handle: gpui_kit::AnyWindowHandle,
    view: &Entity<View>,
) {
    let baseline = cx.update(|app| std::fs::read(view.read(app).store.path()).unwrap());
    let (old_id, old_count) = cx.update(|app| {
        let v = view.read(app);
        (v.data.accounts[0].id, v.data.accounts.len())
    });
    let enter = |cx: &mut gpui_kit::HeadlessAppContext| {
        cx.update_window(handle, |_, w, app| {
            w.render_frame(app);
            w.click("add", app);
            w.render_frame(app);
            w.click("add-account-name", app);
            w.input("Reviewed Dot fixture", app);
        })
        .unwrap();
        cx.run_until_parked();
    };
    let type_secret = |w: &mut gpui_kit::Window, app: &mut gpui_kit::App, value: &str| {
        let input = view.read(app).add_secret.clone();
        input.read(app).focus_handle(app).focus(w, app);
        w.input(value, app);
        assert!(!input.read(app).value().is_empty());
    };
    let paste_secret = |w: &mut gpui_kit::Window, app: &mut gpui_kit::App, value: &str| {
        let input = view.read(app).add_secret.clone();
        input.read(app).focus_handle(app).focus(w, app);
        app.write_to_clipboard(gpui_kit::ClipboardItem::new_string(value.into()));
        w.press("ctrl-v", app);
        w.render_frame(app);
    };
    enter(cx);
    cx.update_window(handle, |_, w, app| {
        type_secret(w, app, "rt_fixture-refresh-not-real");
        w.click("save-account", app);
        assert!(view.read(app).add_review.is_none());
        assert!(view.read(app).add_error.is_some());
        assert!(view.read(app).add_secret.read(app).value().is_empty());
        let handle = view.read(app).add_dialog.unwrap();
        view.update(app, |v, cx| {
            v.add_account(handle, Provider::Dot, true, w, cx)
        });
        assert_eq!(
            std::fs::read(view.read(app).store.path()).unwrap(),
            baseline
        );
        w.click("add-dot-advanced", app);
        w.render_frame(app);
        view.update(app, |v, cx| {
            v.add_dot_workspace.update(cx, |i, cx| i.set_value("explicit-fixture-workspace", w, cx));
        });
        type_secret(
            w,
            app,
            r#"{"accessToken":"fixture-secret-wrong","chatgptAccountId":"other-workspace"}"#,
        );
        w.click("save-account", app);
        assert!(view.read(app).add_review.is_none());
        assert!(view.read(app).add_secret.read(app).value().is_empty());
        assert_eq!(
            std::fs::read(view.read(app).store.path()).unwrap(),
            baseline
        );
        assert!(view.read(app).add_error.as_deref().unwrap().contains("conflicts"));
        view.update(app, |v, cx| {
            v.add_dot_workspace.update(cx, |i, cx| i.set_value("", w, cx));
        });
        w.render_frame(app);
        w.click("add-dot-advanced", app);
        w.render_frame(app);
        assert!(w.try_find("add-dot-workspace").is_none());
        // The actual single-line Paste event must not silently normalize
        // invalid credential bytes into a different valid token/JSON.
        for invalid in [
            "Bearer\nfixture-token",
            "fixture-\ttoken",
            "{\"accessToken\":\"fixture-\ttoken\"}",
        ] {
            paste_secret(w, app, invalid);
            assert!(view.read(app).add_secret.read(app).value().is_empty());
            assert!(view.read(app).add_error.is_some());
            assert!(view.read(app).add_review.is_none());
            assert_eq!(
                std::fs::read(view.read(app).store.path()).unwrap(),
                baseline
            );
        }
        type_secret(w, app, "partial");
        paste_secret(w, app, "fixture-token\n");
        assert_eq!(
            view.read(app).add_secret.read(app).value().as_ref(),
            "partial"
        );
        w.press("ctrl-a", app);
        paste_secret(
            w,
            app,
            "{\n\t\"access_token\":\"fixture-minimal-not-real\",\n\t\"chatgpt_account_id\":\"fixture-minimal-workspace\"\n}",
        );
        assert!(
            view.read(app)
                .add_secret
                .read(app)
                .value()
                .contains("fixture-minimal-not-real")
        );
        w.click("save-account", app);
        assert!(w.find("add-dot-review").visible());
        assert!(
            gpui_kit::base::test_support::texts(w)
                .iter()
                .any(|t| t.text() == "Single access-token JSON record")
        );
        let labels = gpui_kit::base::test_support::texts(w);
        assert!(labels.iter().any(|t| t.visible() && t.text() == "Workspace from credential JSON (unverified)"));
        assert!(labels.iter().any(|t| t.visible() && t.text() == "fixture-minimal-workspace"));
        assert!(view.read(app).add_dot_workspace.read(app).value().is_empty());
        assert!(view.read(app).credentials.is_empty());
        assert_eq!(std::fs::read(view.read(app).store.path()).unwrap(), baseline);
        w.click("back-add-dot-review", app);
        assert!(view.read(app).add_secret.read(app).value().is_empty());
        paste_secret(w, app, " \tBearer fixture-raw-not-real\r\n");
        assert_eq!(
            view.read(app).add_secret.read(app).value().as_ref(),
            "Bearer fixture-raw-not-real"
        );
        w.click("save-account", app);
        assert!(w.find("add-dot-review").visible());
        assert_eq!(w.find("back-add-dot-review").focused(), Some(true));
        assert!(w.try_find("add-account-credential").is_none());
        assert!(view.read(app).add_secret.read(app).value().is_empty());
        assert_eq!(view.read(app).data.accounts.len(), old_count);
        assert!(view.read(app).credentials.is_empty());
        assert_eq!(
            std::fs::read(view.read(app).store.path()).unwrap(),
            baseline
        );
        assert!(w.elements().iter().all(|e| {
            [e.label(), e.description(), e.value()]
                .into_iter()
                .flatten()
                .all(|v| !v.contains("fixture-raw-not-real"))
        }));
        let old_review = view.read(app).add_dot_review_id().unwrap();
        w.click("back-add-dot-review", app);
        assert_eq!(w.find("add-account-credential").focused(), Some(true));
        assert!(view.read(app).add_review.is_none());
        assert!(view.read(app).add_secret.read(app).value().is_empty());
        let input = view.read(app).add_secret.clone();
        input.read(app).focus_handle(app).focus(w, app);
        w.press("ctrl-z", app);
        assert!(input.read(app).value().is_empty());
        type_secret(w, app, "fixture-stale-not-real");
        w.click("save-account", app);
        let dialog = view.read(app).add_dialog.unwrap();
        let current_review = view.read(app).add_dot_review_id().unwrap();
        assert_ne!(current_review, old_review);
        view.update(app, |v, cx| v.confirm_add_dot(dialog, old_review, w, cx));
        assert_eq!(view.read(app).add_dot_review_id(), Some(current_review));
        // A hidden form mutation cannot rebind the reviewed credential.
        view.update(app, |v, cx| {
            v.name
                .update(cx, |i, cx| i.set_value("Changed invisible form", w, cx))
        });
        w.render_frame(app);
        assert_eq!(w.find("confirm-add-dot").disabled(), Some(true));
        view.update(app, |v, cx| {
            v.confirm_add_dot(dialog, current_review, w, cx)
        });
        assert!(view.read(app).add_review.is_none());
        assert_eq!(
            std::fs::read(view.read(app).store.path()).unwrap(),
            baseline
        );
        w.click("cancel-add", app);
    })
    .unwrap();
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    // Opening from Settings binds exact native page/query/generation, not just
    // the same workspace boolean. Simulate delayed navigation while modal open.
    cx.update_window(handle, |_, w, app| {
        w.click("app-settings-open", app);
        crate::app_settings::click_settings_page(w, "Bot Connections", app);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, app| {
        w.click("app-settings-new-bot", app);
        w.render_frame(app);
        w.click("add-account-name", app);
        w.input("Stale settings fixture", app);
        type_secret(w, app, "fixture-settings-not-real");
        w.click("save-account", app);
        assert!(w.find("add-dot-review").visible());
        let state = view.read(app).app_settings_state.clone();
        state.update(app, |state, cx| state.set_query("Vault", w, cx));
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, app| {
        let state = view.read(app).app_settings_state.clone();
        state.update(app, |state, cx| {
            state.set_query("", w, cx);
            state.set_selected_index(
                gpui_kit::component::setting::SelectIndex {
                    page_ix: 1,
                    group_ix: None,
                },
                cx,
            );
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, app| {
        w.render_frame(app);
        assert_eq!(w.find("confirm-add-dot").disabled(), Some(true));
        let dialog = view.read(app).add_dialog.unwrap();
        let review_id = view.read(app).add_dot_review_id().unwrap();
        view.update(app, |v, cx| v.confirm_add_dot(dialog, review_id, w, cx));
        assert!(view.read(app).add_review.is_none());
        assert_eq!(
            std::fs::read(view.read(app).store.path()).unwrap(),
            baseline
        );
        w.click("cancel-add", app);
        w.click("app-settings-back", app);
    })
    .unwrap();
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    enter(cx);
    cx.update_window(handle, |_, w, app| {
        const SESSION: &str = r#"{"accessToken":"fixture-json-not-real","account":{"id":"fixture-workspace","planType":"plus"},"user":{"name":"Fixture discarded user"},"expires":"Fixture discarded expiry","authProvider":"fixture"}"#;
        assert!(w.try_find("add-dot-workspace").is_none());
        // Explicit nonmatching advanced workspace is rejected, never
        // silently replaced by the account.id from pasted session JSON.
        w.click("add-dot-advanced", app);
        w.render_frame(app);
        let input = view.read(app).add_dot_workspace.clone();
        input.read(app).focus_handle(app).focus(w, app);
        w.input("wrong-workspace", app);
        paste_secret(w, app, SESSION);
        w.click("save-account", app);
        assert!(view.read(app).add_review.is_none());
        assert!(view.read(app).add_error.as_deref().unwrap().contains("conflicts"));
        assert!(view.read(app).add_secret.read(app).value().is_empty());
        assert_eq!(std::fs::read(view.read(app).store.path()).unwrap(), baseline);
        view.update(app, |v, cx| {
            v.add_dot_workspace.update(cx, |i, cx| i.set_value("", w, cx));
        });
        // Collapse optional fields, paste the full session directly into
        // the single default credential field. The candidate is shown only
        // in the explicit review; nothing has been saved or installed.
        w.render_frame(app);
        w.click("add-dot-advanced", app);
        w.render_frame(app);
        assert!(w.try_find("add-dot-workspace").is_none());
        paste_secret(w, app, SESSION);
        w.click("save-account", app);
        assert!(w.find("add-dot-review").visible());
        let labels = gpui_kit::base::test_support::texts(w);
        assert!(labels.iter().any(|t| t.visible() && t.text() == "Workspace from session (unverified)"));
        assert!(labels.iter().any(|t| t.visible() && t.text() == "fixture-workspace"));
        assert!(view.read(app).add_dot_workspace.read(app).value().is_empty());
        assert!(view.read(app).credentials.is_empty());
        assert_eq!(view.read(app).data.accounts.len(), old_count);
        assert_ne!(w.find("confirm-add-dot").disabled(), Some(true));
        assert_eq!(
            std::fs::read(view.read(app).store.path()).unwrap(),
            baseline
        );
        w.click("confirm-add-dot", app);
        let v = view.read(app);
        assert!(v.add_dialog.is_none() && v.add_review.is_none());
        assert!(v.add_secret.read(app).value().is_empty());
        assert_eq!(v.data.accounts.len(), old_count + 1);
        let Selection::Account(id) = v.selection else {
            panic!("new Dot not selected");
        };
        let account = v.data.account(id).unwrap();
        assert_eq!(account.dot_account_id.as_deref(), Some("fixture-workspace"));
        assert_eq!(
            v.credentials.get(id).unwrap().as_str(),
            "fixture-json-not-real"
        );
        assert!(!v.credentials.contains(old_id));
        assert!(v.busy.is_empty() && v.dot_live.is_none());
        let saved = std::fs::read_to_string(v.store.path()).unwrap();
        assert!(!saved.contains("fixture-json-not-real"));
        assert!(!saved.contains("Fixture discarded user"));
        assert!(!saved.contains("Fixture discarded expiry"));
        assert_eq!(v.store.load().unwrap().account(id).unwrap(), account);
    })
    .unwrap();
}
