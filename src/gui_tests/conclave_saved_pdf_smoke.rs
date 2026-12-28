//! Native pointer admission witness for the local-only PDF dialog. The Rust
//! test harness cannot enter the production main() worker route: actual
//! sandboxed rendering is tested separately by pdf_worker_e2e. This test
//! deliberately asserts no rendered pixels or successful PDF parse.
use super::{DotPane, DotSavedPreview, View};
use conclave::{
    Account, Credentials, Provider, Snapshot, Store,
    dot::{downloaded_pdf_for_desktop_fixture, normalize_message_for_desktop_fixture},
    download_preview::SavedPreview,
    export::PinnedOutput,
};
use gpui_kit::{
    AppContext as _, Bounds, Entity, ScrollDelta, SharedString, WindowBounds, WindowOptions,
    component::{Theme, ThemeMode},
    point, px, size,
    test::TestWindowExt,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[test]
fn saved_pdf_native_pointer_open_requires_explicit_render_and_closes_stale_scope() {
    // Match the existing saved-image/Markdown native fixture stack. The
    // offscreen GPUI view tree requires more than the libtest default.
    std::thread::Builder::new()
        .name("saved-pdf-native-pointer".into())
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
    let mut account = Account::new(
        "Synthetic PDF Dot",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    account.remote_profile = Some("fixture-dot".into());
    account.remote_room = Some("fixture-room".into());
    let id = account.id;
    data.add_account(account.clone()).unwrap();
    let row = normalize_message_for_desktop_fixture(
        &serde_json::json!({"id":"pdf-message","room_id":"fixture-room","role":"assistant",
            "content":{"attachments":[{"file_id":"fixture-pdf"}]}}),
        "fixture-room",
    )
    .unwrap();
    data.append(id, row).unwrap();
    store.save(&data).unwrap();
    let mut credentials = Credentials::default();
    credentials.set(id, "synthetic-pdf-token".into()).unwrap();
    let target = data
        .dot_download_target(id, "pdf-message", "fixture-pdf")
        .unwrap();
    let scope = target.capture_pdf_scope(&data, &credentials).unwrap();
    let output_path = dir.path().join("immutable.pdf");
    let output = PinnedOutput::prepare(&output_path).unwrap();
    // Only a header-only synthetic candidate: Open must not parse it.
    let downloaded = downloaded_pdf_for_desktop_fixture(
        &target,
        &credentials,
        b"%PDF-1.7\nnot parsed by open\n".to_vec(),
    )
    .unwrap();
    let candidate = downloaded
        .save_pinned_with_pdf_candidate(&output, scope)
        .unwrap()
        .unwrap();
    std::fs::write(&output_path, b"replacement must not be read").unwrap();
    let slot = Rc::new(RefCell::new(None::<Entity<View>>));
    let capture = slot.clone();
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
                    size: size(px(1440.), px(900.)),
                })),
                focus: false,
                show: false,
                ..Default::default()
            },
            cx,
            move |w, cx| {
                let v = cx.new(move |cx| View::new(store, data, w, cx));
                *capture.borrow_mut() = Some(v.clone());
                v
            },
        )
    });
    cx.run_until_parked();
    let handle = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = slot.borrow_mut().take().unwrap();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click(SharedString::from(format!("account-{id}")), cx);
        if w.try_find("dot-pane-Media").is_none() {
            w.click("workbench-category-Pages", cx);
        }
        crate::reveal_inspector_section(w, "dot-pane-Media", cx);
        crate::open_inspector_section(w, "dot-pane-Media", cx);
        assert!(view.read(cx).dot_pane == DotPane::Media);
        view.update(cx, |v, cx| {
            v.credentials = credentials;
            v.dot_saved_preview = Some(DotSavedPreview::new(
                account,
                SavedPreview::Pdf(Box::new(candidate)),
            ));
            cx.notify();
        });
        w.render_frame(cx);
        for _ in 0..12 {
            if w.try_find("dot-saved-pdf-open")
                .is_some_and(|e| e.visible())
            {
                break;
            }
            w.scroll(
                "workbench-scroll",
                ScrollDelta::Pixels(point(px(0.), px(-140.))),
                cx,
            );
        }
        assert!(w.find("dot-saved-pdf-open").visible());
        w.click("dot-saved-pdf-open", cx);
        assert!(w.find("dot-saved-pdf-render").visible());
        assert!(w.try_find("dot-saved-pdf-raster").is_none());
        let dialog = view.read(cx).saved_document.as_ref().unwrap();
        assert_eq!(dialog.pdf_test_state(), Some((false, false, None)));
        // No renderer claimed: actual production executable sandbox e2e is
        // separate. The explicit Render control is visible, but no action
        // has fired and the count is unknown.
        w.click("dot-saved-document-close", cx);
        assert!(view.read(cx).saved_document.is_none());
        w.click("dot-saved-pdf-open", cx);
        assert!(w.find("dot-saved-pdf-render").visible());
        view.update(cx, |v, cx| {
            v.credentials
                .set(id, "replacement-synthetic-token".into())
                .unwrap();
            cx.notify();
        });
        w.render_frame(cx);
        assert!(view.read(cx).saved_document.is_none());
        assert!(w.try_find("dot-saved-pdf-open").is_none());
        assert!(w.try_find("dot-saved-pdf-raster").is_none());
    })
    .unwrap();
}
