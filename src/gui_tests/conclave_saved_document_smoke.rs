//! Native local Markdown viewer using only synthetic immutable saved bytes.
//! The real Downloaded pinned-save path is exercised; no live account,
//! credentials, network, path reread, image fetching or link execution.
use super::{DotPane, DotSavedPreview, Selection, View};
use conclave::{
    Account, Id, Provider, Snapshot, Store, dot::downloaded_text_for_desktop_fixture,
    download_preview::SavedPreview, export::PinnedOutput,
};
use gpui_kit::{
    AppContext as _, Bounds, Entity, Role, ScrollDelta, SharedString, WindowBounds, WindowOptions,
    base::test_support::{snapshots, texts},
    component::{Theme, ThemeMode},
    point, px, size,
    test::TestWindowExt,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

const SOURCE: &str = "# Synthetic rollout document\n\n**Offline checklist**\n\n- Validate inventory\n- Verify approved hashes\n\n| Item | Status |\n|---|---|\n| Fixture | Ready |\n\n`literal code`\n\n[Inert link](https://example.invalid/do-not-fetch)\n\n![Inert image](file:///never-open.png)\n\n<script>never_execute()</script>\n";
fn saved(path: &std::path::Path, mime: &str, source: &str) -> SavedPreview {
    let downloaded = downloaded_text_for_desktop_fixture(mime, source.as_bytes().to_vec()).unwrap();
    let output = PinnedOutput::prepare(path).unwrap();
    downloaded
        .save_pinned_with_preview(&output)
        .unwrap()
        .unwrap()
}
#[test]
fn native_saved_markdown_document_offscreen_window() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            for (width, height) in [(1440, 900), (1024, 768)] {
                exercise(width, height);
            }
        })
        .unwrap()
        .join()
        .unwrap();
}
fn button(prefix: &str, id: Id) -> SharedString {
    SharedString::from(format!("{prefix}-{id}"))
}
fn finish_motion(cx: &mut gpui_kit::HeadlessAppContext, handle: gpui_kit::AnyWindowHandle) {
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| w.render_frame(cx))
        .unwrap();
    cx.run_until_parked();
}
fn shot(
    cx: &mut gpui_kit::HeadlessAppContext,
    handle: gpui_kit::AnyWindowHandle,
    mode: &str,
    width: u32,
    height: u32,
) {
    finish_motion(cx, handle);
    let image = cx
        .capture_screenshot(handle)
        .expect("native saved document frame");
    if let Some(dir) = std::env::var_os("CONCLAVE_SAVED_DOCUMENT_SCREENSHOTS") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        image::imageops::resize(&image, width, height, image::imageops::FilterType::Lanczos3)
            .save(dir.join(format!("{mode}-{width}x{height}.png")))
            .unwrap();
    }
    println!(
        "Rendered saved document {mode} at {width}x{height}: {:?}",
        image.dimensions()
    );
}
fn reveal(w: &mut gpui_kit::Window, id: &'static str, cx: &mut gpui_kit::App) {
    for _ in 0..12 {
        if w.try_find(id).is_some_and(|e| e.visible()) {
            return;
        }
        w.scroll(
            "workbench-scroll",
            ScrollDelta::Pixels(point(px(0.), px(-140.))),
            cx,
        );
    }
    assert!(w.find(id).visible());
}
fn assert_copy(w: &mut gpui_kit::Window, cx: &mut gpui_kit::App, source: &str) {
    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
        "SYNTHETIC_COPY_SENTINEL".into(),
    ));
    assert!(w.find("dot-saved-document-copy").visible());
    w.click("dot-saved-document-copy", cx);
    assert_eq!(
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .as_deref(),
        Some(source)
    );
}
fn assert_literal(w: &gpui_kit::Window, source: &str) {
    assert!(w.find("dot-saved-literal-body").visible());
    assert!(w.try_find("dot-saved-document-tabs").is_none());
    assert!(w.try_find("dot-saved-document-rendered-body").is_none());
    let body: gpui_kit::ElementId = "dot-saved-literal-body".into();
    assert!(
        texts(w)
            .iter()
            .any(|t| t.path().contains(&body) && t.text() == source)
    );
    assert!(
        !texts(w)
            .iter()
            .any(|t| t.text().contains("DISK_LITERAL_REPLACEMENT_NEVER_DISPLAY"))
    );
    assert!(
        !snapshots(w).iter().any(
            |e| e.path().contains(&body) && matches!(e.role(), Some(Role::Link | Role::Button))
        )
    );
}
fn exercise(width: u32, height: u32) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let store = Store::new(path.clone()).lock().unwrap();
    let mut data = Snapshot::default();
    let a = Account::new(
        "Synthetic document Dot",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    let b = Account::new("Other Dot", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    let (aid, bid) = (a.id, b.id);
    data.add_account(a).unwrap();
    data.add_account(b).unwrap();
    store.save(&data).unwrap();
    let baseline = std::fs::read(&path).unwrap();
    let markdown_path = dir.path().join("document.bin");
    let plain_path = dir.path().join("plain.md");
    let replacement_path = dir.path().join("new.md");
    let initial = saved(&markdown_path, "text/markdown", SOURCE);
    let plain = saved(&plain_path, "text/plain", SOURCE);
    let csv_source = "name,formula\nfixture,=NOT_EXECUTED()\n";
    let json_source = r#"{"source":"<script>never execute</script>","literal":true}"#;
    let csv_path = dir.path().join("literal-csv.md");
    let json_path = dir.path().join("literal-json.md");
    let csv = saved(&csv_path, "text/csv", csv_source);
    let json = saved(&json_path, "application/json", json_source);
    for path in [&plain_path, &csv_path, &json_path] {
        std::fs::write(path, "DISK_LITERAL_REPLACEMENT_NEVER_DISPLAY").unwrap();
    }
    let replacement = saved(&replacement_path, "text/markdown", "# Replacement snapshot");
    // Replace disk path after the exact pinned saved bytes were captured;
    // rendering must always use the immutable earlier bytes.
    std::fs::write(&markdown_path, "DISK_REPLACEMENT_NEVER_DISPLAY").unwrap();
    let target = data.account(aid).unwrap().clone();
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
                    size: size(px(width as f32), px(height as f32)),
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
        w.click(button("account", aid), cx);
        if w.try_find("dot-pane-Media").is_none() {
            w.click("workbench-category-Pages", cx);
        }
        crate::reveal_inspector_section(w, "dot-pane-Media", cx);
        crate::open_inspector_section(w, "dot-pane-Media", cx);
        assert!(view.read(cx).dot_pane == DotPane::Media);
        view.update(cx, |v, cx| {
            v.dot_saved_preview = Some(DotSavedPreview::new(target.clone(), plain));
            cx.notify();
        });
        w.render_frame(cx);
        // Markdown-looking name and contents do not override receipt MIME.
        assert!(w.try_find("dot-saved-document-open").is_none());
        reveal(w, "dot-saved-text-open", cx);
        w.click("dot-saved-text-open", cx);
        assert_literal(w, SOURCE);
        assert_copy(w, cx, SOURCE);
        w.click("dot-saved-document-close", cx);
        assert!(view.read(cx).saved_document.is_none());
    })
    .unwrap();
    finish_motion(&mut cx, handle);
    for (candidate, source) in [(csv, csv_source), (json, json_source)] {
        cx.update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.dot_saved_preview = Some(DotSavedPreview::new(target.clone(), candidate));
                cx.notify();
            });
            w.render_frame(cx);
            reveal(w, "dot-saved-text-open", cx);
            w.click("dot-saved-text-open", cx);
            assert_literal(w, source);
            assert_copy(w, cx, source);
            w.click("dot-saved-document-close", cx);
            assert!(view.read(cx).saved_document.is_none());
        })
        .unwrap();
        finish_motion(&mut cx, handle);
    }
    // Reopen last exact literal candidate, then change account ownership
    // route using the same navigation path as ordinary chat selection.
    cx.update_window(handle, |_, w, cx| {
        reveal(w, "dot-saved-text-open", cx);
        w.click("dot-saved-text-open", cx);
        assert_literal(w, json_source);
        let (old_handle, old_snapshot, old_sha) = view
            .read(cx)
            .saved_document
            .as_ref()
            .unwrap()
            .copy_test_pin();
        view.update(cx, |v, cx| v.navigate(Selection::Account(bid), w, cx));
        w.render_frame(cx);
        assert!(view.read(cx).saved_document.is_none());
        assert!(view.read(cx).dot_saved_preview.is_none());
        assert!(w.try_find("dot-saved-literal-body").is_none());
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
            "STALE_ROUTE_SENTINEL".into(),
        ));
        view.update(cx, |v, cx| {
            v.copy_saved_source_for_test(old_handle, old_snapshot, &old_sha, cx)
        });
        assert_eq!(
            cx.read_from_clipboard()
                .and_then(|item| item.text())
                .as_deref(),
            Some("STALE_ROUTE_SENTINEL")
        );
    })
    .unwrap();
    finish_motion(&mut cx, handle);
    cx.update_window(handle, |_, w, cx| {
        w.click(button("account", aid), cx);
        if w.try_find("dot-pane-Media").is_none() {
            w.click("workbench-category-Pages", cx);
        }
        crate::reveal_inspector_section(w, "dot-pane-Media", cx);
        crate::open_inspector_section(w, "dot-pane-Media", cx);
        view.update(cx, |v, cx| {
            v.dot_saved_preview = Some(DotSavedPreview::new(target.clone(), initial));
            cx.notify();
        });
        w.render_frame(cx);
        reveal(w, "dot-saved-document-open", cx);
        w.click("dot-saved-document-open", cx);
        assert!(w.find("dot-saved-document-rendered-body").visible());
        assert!(w.try_find("dot-saved-document-source-body").is_none());
        assert!(view.read(cx).saved_document.is_some());
        assert_copy(w, cx, SOURCE);
        let body: gpui_kit::ElementId = "dot-saved-document-rendered-body".into();
        assert!(!snapshots(w).iter().any(
            |e| e.path().contains(&body) && matches!(e.role(), Some(Role::Link | Role::Button))
        ));
    })
    .unwrap();
    shot(&mut cx, handle, "rendered", width, height);
    cx.update_window(handle, |_, w, cx| {
        w.click("dot-saved-document-source", cx);
        assert!(w.find("dot-saved-document-source-body").visible());
        assert!(w.try_find("dot-saved-document-rendered-body").is_none());
        let body: gpui_kit::ElementId = "dot-saved-document-source-body".into();
        assert!(
            texts(w)
                .iter()
                .any(|t| t.path().contains(&body) && t.text() == SOURCE)
        );
        assert!(
            !texts(w)
                .iter()
                .any(|t| t.text().contains("DISK_REPLACEMENT_NEVER_DISPLAY"))
        );
        assert!(view.read(cx).composer.read(cx).value().is_empty());
        assert_copy(w, cx, SOURCE);
    })
    .unwrap();
    shot(&mut cx, handle, "source", width, height);
    cx.update_window(handle, |_, w, cx| {
        w.click("dot-saved-document-close", cx);
        assert!(view.read(cx).saved_document.is_none());
    })
    .unwrap();
    finish_motion(&mut cx, handle);
    let stale_copy_pin = cx
        .update_window(handle, |_, w, cx| {
            reveal(w, "dot-saved-document-open", cx);
            w.click("dot-saved-document-open", cx);
            assert!(w.find("dot-saved-document-rendered-body").visible());
            // A newly saved preview on the same route invalidates the exact
            // generation; no stale modal can reveal/copy the previous contents.
            let (old_handle, old_snapshot, old_sha) = view
                .read(cx)
                .saved_document
                .as_ref()
                .unwrap()
                .copy_test_pin();
            view.update(cx, |v, cx| {
                v.dot_saved_preview = Some(DotSavedPreview::new(target.clone(), replacement));
                cx.notify();
            });
            w.render_frame(cx);
            assert!(view.read(cx).saved_document.is_none());
            assert!(w.try_find("dot-saved-document-rendered-body").is_none());
            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                "STALE_SNAPSHOT_SENTINEL".into(),
            ));
            view.update(cx, |v, cx| {
                v.copy_saved_source_for_test(old_handle, old_snapshot, &old_sha, cx)
            });
            assert_eq!(
                cx.read_from_clipboard()
                    .and_then(|item| item.text())
                    .as_deref(),
                Some("STALE_SNAPSHOT_SENTINEL")
            );
            (old_handle, old_snapshot, old_sha)
        })
        .unwrap();
    finish_motion(&mut cx, handle);
    cx.update_window(handle, |_, w, cx| {
        reveal(w, "dot-saved-document-open", cx);
        w.click("dot-saved-document-open", cx);
        assert!(w.find("dot-saved-document-rendered-body").visible());
        // An old painted callback also cannot copy a different, newly open
        // document on the same account and pane.
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
            "STALE_NEW_DIALOG_SENTINEL".into(),
        ));
        view.update(cx, |v, cx| {
            v.copy_saved_source_for_test(stale_copy_pin.0, stale_copy_pin.1, &stale_copy_pin.2, cx)
        });
        assert_eq!(
            cx.read_from_clipboard()
                .and_then(|item| item.text())
                .as_deref(),
            Some("STALE_NEW_DIALOG_SENTINEL")
        );
        assert_copy(w, cx, "# Replacement snapshot");
        // Programmatic synthetic navigation simulates a late target change
        // while the modal exists, without any real connection.
        view.update(cx, |v, cx| v.navigate(Selection::Account(bid), w, cx));
        w.render_frame(cx);
        assert!(view.read(cx).saved_document.is_none());
        assert!(view.read(cx).dot_saved_preview.is_none());
        assert!(w.try_find("dot-saved-document-rendered-body").is_none());
        assert!(view.read(cx).selection == Selection::Account(bid));
    })
    .unwrap();
    finish_motion(&mut cx, handle);
    cx.update_window(handle, |_, w, cx| {
        w.click(button("account", aid), cx);
        if w.try_find("dot-pane-Library").is_none() {
            w.click("workbench-category-Pages", cx);
        }
        crate::reveal_inspector_section(w, "dot-pane-Library", cx);
        crate::open_inspector_section(w, "dot-pane-Library", cx);
        let saved = saved(&dir.path().join("library.md"), "text/markdown", SOURCE);
        view.update(cx, |v, cx| {
            v.dot_saved_preview = Some(DotSavedPreview::new(target, saved));
            cx.notify();
        });
        w.render_frame(cx);
        reveal(w, "dot-saved-document-open", cx);
        w.click("dot-saved-document-open", cx);
        assert!(w.find("dot-saved-document-rendered-body").visible());
        // Exact credential/route metadata change invalidates without a
        // new provider request; same account UUID is not enough.
        view.update(cx, |v, cx| {
            v.data
                .account_mut(aid)
                .unwrap()
                .set_proxy("http://127.0.0.1:1")
                .unwrap();
            cx.notify();
        });
        w.render_frame(cx);
        assert!(view.read(cx).saved_document.is_none());
        assert!(w.try_find("dot-saved-document-rendered-body").is_none());
    })
    .unwrap();
    finish_motion(&mut cx, handle);
    cx.update_window(handle, |_, w, cx| {
        let current_target = view.read(cx).data.account(aid).unwrap().clone();
        let snapshot = saved(
            &dir.path().join("group-transition.md"),
            "text/markdown",
            SOURCE,
        );
        view.update(cx, |v, cx| {
            v.dot_saved_preview = Some(DotSavedPreview::new(current_target, snapshot));
            cx.notify();
        });
        w.render_frame(cx);
        reveal(w, "dot-saved-document-open", cx);
        w.click("dot-saved-document-open", cx);
        assert!(w.find("dot-saved-document-rendered-body").visible());
        // Changing exclusive ownership while the modal is up must hide
        // direct-only document content, even though account UUID is unchanged.
        let group = view.update(cx, |v, cx| {
            let group = v
                .data
                .create_owned_room(
                    "Synthetic group",
                    vec![aid, bid],
                    conclave::RoomMode::Manual,
                )
                .unwrap();
            cx.notify();
            group
        });
        w.render_frame(cx);
        assert!(view.read(cx).saved_document.is_none());
        assert!(w.try_find("dot-saved-document-rendered-body").is_none());
        assert!(w.try_find("dot-saved-document-open").is_none());
        view.update(cx, |v, cx| v.navigate(Selection::Room(group), w, cx));
        w.render_frame(cx);
        assert!(view.read(cx).dot_saved_preview.is_none());
        assert!(view.read(cx).credentials.is_empty() && view.read(cx).busy.is_empty());
        assert!(
            view.read(cx).data.messages(aid).is_empty()
                && view.read(cx).data.messages(bid).is_empty()
        );
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
    })
    .unwrap();
}
