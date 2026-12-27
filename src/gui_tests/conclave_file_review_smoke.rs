//! Actual GPUI pointer/renderer fixture. Only synthetic files and local input
//! states are used; no credentials, provider connections or uploads.
use super::{DotPane, Selection, View};
use conclave::{Account, Provider, Snapshot, Store};
use gpui_kit::{
    AppContext as _, Bounds, Entity, SharedString, WindowBounds, WindowOptions,
    base::test_support::texts,
    component::{Theme, ThemeMode},
    px, size,
    test::TestWindowExt,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[test]
fn native_multifile_review_offscreen_window() {
    std::thread::Builder::new()
        .name("conclave-multifile-fixture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(|| exercise_multifile("Review these two synthetic documents."))
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn native_file_only_review_offscreen_window() {
    std::thread::Builder::new()
        .name("conclave-file-only-fixture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(|| exercise_multifile(""))
        .unwrap()
        .join()
        .unwrap();
}

fn exercise_multifile(prompt: &'static str) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let first_file = dir.path().join("fixture-a.txt");
    let second_file = dir.path().join("fixture-b.csv");
    let payload_a = b"synthetic-file-one\n";
    let payload_b = b"label,value\nalpha,1\n";
    std::fs::write(&first_file, payload_a).unwrap();
    std::fs::write(&second_file, payload_b).unwrap();
    let hash = |b: &[u8]| {
        ring::digest::digest(&ring::digest::SHA256, b)
            .as_ref()
            .iter()
            .map(|v| format!("{v:02x}"))
            .collect::<String>()
    };
    let hash_a = hash(payload_a);
    let hash_b = hash(payload_b);
    let root = dir.path().display().to_string();
    let rows = format!(
        "{} | alpha.txt | text/plain\n{} | beta.csv | text/csv",
        first_file.display(),
        second_file.display()
    );
    let mut data = Snapshot::default();
    let mut ids = Vec::new();
    for suffix in ["first", "second"] {
        let a = Account::new(
            format!("Fixture {suffix}").as_str(),
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let id = a.id;
        ids.push(id);
        data.add_account(a).unwrap();
        let profile = conclave::dot::parse_profile(&serde_json::json!({
            "id":format!("fixture-profile-{suffix}"),
            "display_name":suffix,
            "messaging_room_id":format!("fixture-room-{suffix}"),
            "active_root_thread_id":format!("fixture-thread-{suffix}"),
            "is_primary":true
        }))
        .unwrap();
        data.choose_dot(id, &profile).unwrap();
    }
    let first = ids[0];
    let second = ids[1];
    store.save(&data).unwrap();
    let baseline = std::fs::read(store.path()).unwrap();
    let view_cell = Rc::new(RefCell::new(None::<Entity<View>>));
    let capture = view_cell.clone();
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
                    size: size(px(1400.), px(1600.)),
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
        window.click(SharedString::from(format!("account-{first}")), cx);
        assert!(view.read(cx).selection == Selection::Account(first));
        if window.try_find("dot-pane-Media").is_none() {
            window.click("workbench-category-Pages", cx);
        }
        crate::reveal_inspector_section(window, "dot-pane-Media", cx);
        crate::open_inspector_section(window, "dot-pane-Media", cx);
        assert!(view.read(cx).dot_pane == DotPane::Media);
        view.update(cx, |v, cx| {
            v.workspace_root
                .update(cx, |i, cx| i.set_value(root.clone(), window, cx));
            v.dot_files_input
                .update(cx, |i, cx| i.set_value(rows.clone(), window, cx));
            v.composer
                .update(cx, |i, cx| i.set_value(prompt, window, cx));
            cx.notify();
        });
        window.render_frame(cx);
        assert_ne!(window.find("dot-files-review").disabled(), Some(true));
        assert!(window.find("dot-files-review").visible());
        assert!(window.try_find("dot-files-send").is_none());
        window.click("dot-files-review", cx);
    })
    .unwrap();
    // Execute the actual asynchronous local preparation, then render the result.
    cx.run_until_parked();
    let mut approval = String::new();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let v = view.read(cx);
        let draft = v
            .dot_files
            .as_ref()
            .unwrap_or_else(|| panic!("preparation failed: {}", v.status));
        assert!(v.busy.is_empty());
        assert!(v.status.contains("No upload"));
        assert_eq!(draft.journal.files.len(), 2);
        assert_eq!(draft.journal.files[0].sha256, hash_a);
        assert_eq!(draft.journal.files[1].sha256, hash_b);
        assert_eq!(draft.journal.files[0].bytes, payload_a.len() as u64);
        assert_eq!(draft.journal.files[1].bytes, payload_b.len() as u64);
        assert!(draft.matches(v.data.account(first).unwrap(), &root, &rows, prompt));
        approval = draft.journal.approval_sha256.clone();
        assert_eq!(window.find("dot-files-send").disabled(), Some(true));
        let painted = texts(window);
        for expected in [
            format!("alpha.txt • text/plain • {} bytes", payload_a.len()),
            format!("beta.csv • text/csv • {} bytes", payload_b.len()),
            format!("SHA-256: {hash_a}"),
            format!("SHA-256: {hash_b}"),
            format!("Approval SHA-256: {approval}"),
            if prompt.is_empty() {
                "No caption (files only)".into()
            } else {
                prompt.into()
            },
        ] {
            assert!(
                painted.iter().any(|t| t.visible() && t.text() == expected),
                "missing visible review text: {expected}"
            );
        }
        if prompt.is_empty() {
            // Consuming a separately prepared review locally proves no
            // fabricated caption enters the actual typed Message. The
            // visible Send remains disabled; no network or journal write.
            assert_eq!(draft.prompt, "");
            let (row, approved) = super::DotFilesDraft::open(
                v.data.account(first).unwrap(),
                root.clone(),
                rows.clone(),
                String::new(),
            )
            .unwrap()
            .approve(v.data.account(first).unwrap())
            .unwrap();
            assert_eq!(row.text, "");
            assert!(row.dot_file_upload.is_some());
            drop(approved);
        }
        assert!(!v.credentials.contains(first));
        assert!(!v.credentials.contains(second));
        assert!(v.data.messages(first).is_empty());
    })
    .unwrap();
    let capture_screen = |cx: &mut gpui_kit::HeadlessAppContext, key: &str| {
        cx.run_until_parked();
        let image = cx
            .capture_screenshot(handle)
            .expect("actual WGPU offscreen frame");
        assert!(image.pixels().any(|p| p.0 != image.get_pixel(0, 0).0));
        if let Some(path) = std::env::var_os(key) {
            image.save(path).unwrap();
        }
        image.dimensions()
    };
    let dimensions = capture_screen(&mut cx, "CONCLAVE_FILE_REVIEW_SMOKE_SCREENSHOT");
    // Rewriting the on-disk source does not change the already reviewed bytes.
    std::fs::write(&first_file, b"changed-on-disk").unwrap();
    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |v, cx| {
            v.composer.update(cx, |i, cx| {
                i.set_value("Edited prompt, must review again", window, cx)
            });
            v.dot_files_input.update(cx, |i, cx| {
                i.set_value(rows.replace("alpha.txt", "edited.txt"), window, cx)
            });
            cx.notify();
        });
        window.render_frame(cx);
        let v = view.read(cx);
        let draft = v.dot_files.as_ref().unwrap();
        assert_eq!(draft.journal.files[0].sha256, hash_a);
        assert_eq!(draft.journal.approval_sha256, approval);
        assert!(!draft.matches(
            v.data.account(first).unwrap(),
            &root,
            &v.dot_files_input.read(cx).value(),
            &v.composer.read(cx).value()
        ));
        assert!(
            texts(window)
                .iter()
                .any(|t| t.visible() && t.text() == "Inputs changed; review again before sending.")
        );
        assert_eq!(window.find("dot-files-send").disabled(), Some(true));
        assert!(v.data.messages(first).is_empty());
    })
    .unwrap();
    capture_screen(&mut cx, "CONCLAVE_FILE_EDITED_SMOKE_SCREENSHOT");
    cx.update_window(handle, |_, window, cx| {
        window.click(SharedString::from(format!("account-{second}")), cx);
        assert!(
            view.read(cx).selection == Selection::Account(first),
            "unsent composer must remain on original target"
        );
        view.update(cx, |v, cx| {
            v.composer.update(cx, |i, cx| i.set_value("", window, cx));
            cx.notify();
        });
        window.render_frame(cx);
        window.click(SharedString::from(format!("account-{second}")), cx);
        assert!(view.read(cx).selection == Selection::Account(second));
        if window.try_find("dot-pane-Media").is_none() {
            window.click("workbench-category-Pages", cx);
        }
        crate::reveal_inspector_section(window, "dot-pane-Media", cx);
        crate::open_inspector_section(window, "dot-pane-Media", cx);
        window.render_frame(cx);
        let v = view.read(cx);
        assert!(v.dot_files.is_none());
        assert!(v.dot_files_input.read(cx).value().is_empty());
        assert!(window.try_find("dot-files-send").is_none());
        assert!(!v.credentials.contains(first) && !v.credentials.contains(second));
        assert!(v.busy.is_empty() && v.dot_live.is_none() && v.dot_watch.is_none());
        assert!(v.data.messages(first).is_empty() && v.data.messages(second).is_empty());
        assert_eq!(
            std::fs::read(v.store.path()).unwrap(),
            baseline,
            "review must not alter persisted workspace"
        );
    })
    .unwrap();
    capture_screen(&mut cx, "CONCLAVE_FILE_CLEARED_SMOKE_SCREENSHOT");
    println!(
        "Native multi-file Media: actual review click, two visible SHA/name/MIME/size rows, pinned prompt and approval digest, edited input invalidation, offline Send disabled, target switch clears; physical {dimensions:?}; no credentials/network/storage mutation."
    );
}
