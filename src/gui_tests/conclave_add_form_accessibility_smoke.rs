//! Native AddBot accessibility integration. Synthetic local fixtures only.
use super::{Selection, View};
use conclave::{Provider, Snapshot, Store};
use gpui_kit::{
    AppContext as _, Bounds, Entity, Role, ScrollDelta, WindowBounds, WindowOptions, point, px,
    size,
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
        // All fields have stable author identities and exact semantic names.
        for (id, author, label, role) in [
            (
                "add-account-name",
                "conclave.add-bot.name",
                "Account label",
                Role::TextInput,
            ),
            (
                "add-account-endpoint",
                "conclave.add-bot.endpoint",
                "Endpoint",
                Role::UrlInput,
            ),
            (
                "add-account-model",
                "conclave.add-bot.model",
                "Model (not applicable for Dot)",
                Role::TextInput,
            ),
            (
                "add-account-proxy",
                "conclave.add-bot.proxy",
                "Per-account proxy (optional)",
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
        for id in [
            "add-account-endpoint",
            "add-account-model",
            "add-account-proxy",
            "add-account-credential",
        ] {
            w.press("tab", cx);
            w.render_frame(cx);
            assert_eq!(w.find(id).focused(), Some(true), "Tab focus {id}");
        }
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
        w.click(Provider::Qwen.label(), cx);
        w.render_frame(cx);
        assert_eq!(view.read(cx).new_provider, Provider::Qwen);
        assert_eq!(w.find(Provider::Qwen.label()).selected(), Some(true));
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
    println!(
        "AddBot accessibility WGPU {:?}: native role/author/label, focus/Tab, masked pixels identical and no accessible value, explicit local save/cancel/ESC",
        frame_a.dimensions()
    );
}
