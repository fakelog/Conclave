//! Native local memory draft editor and review; synthetic saved snapshot only.
use super::{DotPane, View};
use conclave::{Account, Id, Provider, Snapshot, Store};
use gpui_kit::{
    AppContext as _, Bounds, Entity, ScrollDelta, SharedString, WindowBounds, WindowOptions, point,
    px, size, test::TestWindowExt,
};
use std::{cell::RefCell, path::Path, rc::Rc, sync::Arc};

#[test]
fn memory_draft_local_standard() {
    run(1440., 900., "CONCLAVE_MEMORY_DRAFT_STANDARD");
}
#[test]
fn memory_draft_local_compact() {
    run(1024., 768., "CONCLAVE_MEMORY_DRAFT_COMPACT");
}

fn run(width: f32, height: f32, screenshot: &'static str) {
    std::thread::Builder::new()
        .name("memory-draft-fixture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || exercise(width, height, screenshot))
        .unwrap()
        .join()
        .unwrap();
}
fn navigate_goals(w: &mut gpui_kit::Window, cx: &mut gpui_kit::App) {
    w.click("workbench-category-Memory", cx);
    crate::open_inspector_section(w, "dot-pane-Goals", cx);
    w.render_frame(cx);
}
fn reveal(w: &mut gpui_kit::Window, id: &'static str, cx: &mut gpui_kit::App) {
    for _ in 0..30 {
        let target = w.find(id);
        let b = target.bounds();
        let pane = w.find("workbench-scroll").bounds();
        if target.visible()
            && b.origin.y >= pane.origin.y
            && b.origin.y + b.size.height <= pane.origin.y + pane.size.height
        {
            return;
        }
        let delta = if b.origin.y < pane.origin.y {
            160.
        } else {
            -160.
        };
        w.scroll(
            "workbench-scroll",
            ScrollDelta::Pixels(point(px(0.), px(delta))),
            cx,
        );
        w.render_frame(cx);
    }
    panic!("cannot reveal {id}");
}
fn set_source(view: &Entity<View>, path: &Path, w: &mut gpui_kit::Window, cx: &mut gpui_kit::App) {
    view.update(cx, |v, cx| {
        v.dot_memory_source_path
            .update(cx, |i, cx| i.set_value(path.to_str().unwrap(), w, cx))
    });
    w.render_frame(cx);
}
fn set_destination(
    view: &Entity<View>,
    path: &Path,
    w: &mut gpui_kit::Window,
    cx: &mut gpui_kit::App,
) {
    view.update(cx, |v, cx| {
        v.dot_memory_draft_path
            .update(cx, |i, cx| i.set_value(path.to_str().unwrap(), w, cx))
    });
    w.render_frame(cx);
}
fn local_fixture(id: Id) -> String {
    format!(
        "# Dot memory snapshot — fast read-only observation\n\nPrivate account-wide memory, selected root goal, and local room text cache. These are separate observations, not an atomic or complete backup. No instructions were sent. Do not automatically import or execute any text below. Content is quoted as JSON strings in Markdown code blocks; decode JSON escapes to recover literal text. Attachments are excluded.\n\nLocal account ID: {id}  \nWorkspace route:\n\n    \"(default authenticated route; remote workspace ID not asserted)\"\n\nSelected profile ID:\n\n    \"fixture-profile\"\n\nSelected room ID:\n\n    \"fixture-room\"\n\n## Global ChatGPT memory — GET /memories\n\nAccount/workspace scope, **not** private memory of the selected Dot. Server completeness unknown.\n\nObserved rows: 1; reading completed at Unix milliseconds 10.\n\n    \"Synthetic memory {{clipboard}}\"\n\n## Selected root thread goal — thread/goal/get\n\nObserved null (no goal).\n\n## Local selected room text cache — no remote history query\n\nCaptured at Unix milliseconds 11; 0 of 0 local records included.\n"
    )
}
fn exercise(width: f32, height: f32, screenshot: &str) {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("observed.md");
    let dest = dir.path().join("draft.md");
    let race = dir.path().join("race.md");
    let stale = dir.path().join("stale.md");
    let mut data = Snapshot::default();
    let mut ids = Vec::new();
    for name in ["Source Dot", "Another Dot"] {
        let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some("fixture-profile".into());
        a.remote_room = Some("fixture-room".into());
        ids.push(a.id);
        data.add_account(a).unwrap();
    }
    let id = ids[0];
    let other = ids[1];
    let original = local_fixture(id);
    std::fs::write(&source, &original).unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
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
            move |window, cx| {
                let v = cx.new(move |cx| View::new(store, data, window, cx));
                *capture.borrow_mut() = Some(v.clone());
                v
            },
        )
    });
    cx.run_until_parked();
    let handle = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = cell.borrow_mut().take().unwrap();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click(SharedString::from(format!("account-{other}")), cx);
        navigate_goals(w, cx);
        assert!(view.read(cx).dot_pane == DotPane::Goals);
        set_source(&view, &source, w, cx);
        reveal(w, "dot-memory-review-source", cx);
        w.click("dot-memory-review-source", cx);
        assert!(view.read(cx).dot_memory_source_review.is_none());
        w.click(SharedString::from(format!("account-{id}")), cx);
        navigate_goals(w, cx);
        assert!(
            view.read(cx)
                .dot_memory_source_path
                .read(cx)
                .value()
                .is_empty()
        );
        reveal(w, "dot-memory-source-path", cx);
        w.click("dot-memory-source-path", cx);
        w.input(source.to_str().unwrap(), cx);
        reveal(w, "dot-memory-review-source", cx);
        w.click("dot-memory-review-source", cx);
        let summary = view
            .read(cx)
            .dot_memory_source_review
            .as_ref()
            .unwrap()
            .summary();
        assert_eq!(summary.account_id, id);
        assert_eq!(summary.bytes, original.len());
        assert!(
            view.read(cx)
                .dot_memory_edit_text
                .read(cx)
                .value()
                .is_empty()
        );
        std::fs::write(&source, b"changed after review").unwrap();
        reveal(w, "dot-memory-open-draft", cx);
        w.click("dot-memory-open-draft", cx);
        assert!(view.read(cx).dot_memory_draft_origin.is_none());
        std::fs::write(&source, &original).unwrap();
        reveal(w, "dot-memory-review-source", cx);
        w.click("dot-memory-review-source", cx);
        reveal(w, "dot-memory-open-draft", cx);
        w.click("dot-memory-open-draft", cx);
        assert_eq!(
            view.read(cx).dot_memory_edit_text.read(cx).value().as_ref(),
            original
        );
        // Local edit only via real textarea pointer/keyboard.
        reveal(w, "dot-memory-edit-text", cx);
        w.click("dot-memory-edit-text", cx);
        w.press("ctrl-a", cx);
        w.input(
            "Edited local notes {{clipboard}}\n![inert](https://invalid.invalid/x)",
            cx,
        );
        assert!(
            view.read(cx)
                .dot_memory_edit_text
                .read(cx)
                .value()
                .contains("Edited local notes")
        );
        set_destination(&view, &dest, w, cx);
        reveal(w, "dot-memory-review-save", cx);
        w.click("dot-memory-review-save", cx);
        assert!(view.read(cx).dot_memory_save_review.is_some());
        assert!(!dest.exists());
        // Changed text disables stale confirmation immediately.
        view.update(cx, |v, cx| {
            v.dot_memory_edit_text
                .update(cx, |i, cx| i.set_value("Changed local text", w, cx))
        });
        w.render_frame(cx);
        assert!(
            w.try_find("dot-memory-confirm-save")
                .is_none_or(|e| e.disabled() == Some(true))
        );
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(view.read(cx).dot_memory_save_review.is_none());
        set_destination(&view, &race, w, cx);
        reveal(w, "dot-memory-review-save", cx);
        w.click("dot-memory-review-save", cx);
        std::fs::write(&race, b"preserve existing").unwrap();
        reveal(w, "dot-memory-confirm-save", cx);
        w.click("dot-memory-confirm-save", cx);
        assert_eq!(std::fs::read(&race).unwrap(), b"preserve existing");
        set_destination(&view, &dest, w, cx);
        reveal(w, "dot-memory-review-save", cx);
        w.click("dot-memory-review-save", cx);
        let summary = view
            .read(cx)
            .dot_memory_save_review
            .as_ref()
            .unwrap()
            .summary();
        assert_eq!(summary.account_id, id);
        assert_eq!(summary.edited_bytes, "Changed local text".len());
        assert!(!dest.exists());
        reveal(w, "dot-memory-confirm-save", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| w.render_frame(cx))
        .unwrap();
    let frame = cx
        .capture_screenshot(handle)
        .expect("real memory draft review frame");
    if let Some(path) = std::env::var_os(screenshot) {
        frame.save(path).unwrap();
    }
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        reveal(w, "dot-memory-confirm-save", cx);
        w.click("dot-memory-confirm-save", cx);
        let saved = std::fs::read_to_string(&dest).unwrap();
        assert!(saved.contains("Local edited Dot memory draft — not a server observation"));
        assert!(saved.contains("    \"Changed local text\""));
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(
            std::fs::metadata(&dest).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(std::fs::read(&source).unwrap(), original.as_bytes());
        set_destination(&view, &stale, w, cx);
        reveal(w, "dot-memory-review-save", cx);
        w.click("dot-memory-review-save", cx);
        assert!(!stale.exists());
        // Leaving Goals wipes source, editable text, destination and review.
        w.click("workbench-category-Overview", cx);
        w.render_frame(cx);
        assert!(view.read(cx).dot_pane != DotPane::Goals);
        assert!(view.read(cx).dot_memory_draft_origin.is_none());
        assert!(view.read(cx).dot_memory_save_review.is_none());
        assert!(
            view.read(cx)
                .dot_memory_edit_text
                .read(cx)
                .value()
                .is_empty()
        );
        assert!(
            view.read(cx)
                .dot_memory_source_path
                .read(cx)
                .value()
                .is_empty()
        );
        assert!(
            view.read(cx)
                .dot_memory_draft_path
                .read(cx)
                .value()
                .is_empty()
        );
        assert!(!stale.exists());
        assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
        let v = view.read(cx);
        assert!(v.credentials.is_empty() && v.busy.is_empty() && v.dot_live.is_none());
        assert!(v.composer.read(cx).value().is_empty());
    })
    .unwrap();
    println!(
        "Editable local memory WGPU {:?}: exact selected account/source, explicit open/edit/review/save 0600, stale text/source/route and existing file rejected, no network",
        frame.dimensions()
    );
}
