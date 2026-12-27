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

#[test]
fn native_path_picker_multiple_selection_cancel_and_stale_route() {
    // View is large in debug builds. Use the same explicit 64 MiB test
    // stack as the offscreen UI fixtures, without a global RUST_MIN_STACK.
    std::thread::Builder::new()
        .name("native-picker-context".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let dispatcher = gpui_kit::TestDispatcher::new(0);
            let mut cx = gpui_kit::TestAppContext::build(dispatcher, Some("native-picker-context"));
            exercise_native_picker_context(&mut cx);
            cx.run_until_parked();
            cx.quit();
            cx.run_until_parked();
        })
        .unwrap()
        .join()
        .unwrap();
}
fn exercise_native_picker_context(cx: &mut gpui_kit::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("picker.json")).lock().unwrap();
    let mut data = Snapshot::default();
    let mut ids = Vec::new();
    for suffix in ["one", "two"] {
        let mut a = Account::new(suffix, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some(format!("profile-{suffix}"));
        a.remote_room = Some(format!("room-{suffix}"));
        ids.push(a.id);
        data.add_account(a).unwrap();
    }
    store.save(&data).unwrap();
    let before = std::fs::read(store.path()).unwrap();
    let path = dir.path().join("chosen.txt");
    let second = dir.path().join("table.csv");
    let selected = vec![path.clone(), second.clone()];
    let id = ids[0];
    let other = ids[1];
    cx.update(gpui_kit::init);
    let window = cx.add_window(move |w, cx| View::new(store, data, w, cx));
    window
        .update(cx, |v, w, cx| {
            v.navigate(Selection::Account(id), w, cx);
            v.choose_dot_files(id, w, cx);
        })
        .unwrap();
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && !options.directories && options.multiple);
        None
    });
    cx.run_until_parked();
    window
        .update(cx, |v, w, cx| {
            assert!(v.picked_dot_files.is_none() && v.dot_picker_request.is_none());
            v.choose_dot_files(id, w, cx);
        })
        .unwrap();
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|options| {
        assert!(options.multiple);
        Some(selected.clone())
    });
    cx.run_until_parked();
    window
        .update(cx, |v, w, cx| {
            // No files yet exist, so the successful picker handoff proves
            // metadata-only selection: no read, journal or upload occurred.
            assert_eq!(v.picked_dot_files.as_ref().unwrap().paths, selected);
            assert!(v.dot_files.is_none() && v.busy.is_empty());
            assert!(
                v.dot_files_input
                    .read(cx)
                    .value()
                    .contains("chosen.txt | text/plain")
            );
            assert_eq!(std::fs::read(v.store.path()).unwrap(), before);
            // Revoking a picker grant must not reinterpret the existing
            // rows as manual paths, even if a broad root were typed.
            v.invalidate_picker_grant(Some(id));
            assert!(v.picked_dot_files.as_ref().unwrap().paths.is_empty());
            assert!(!v.dot_files_input.read(cx).value().is_empty());
            v.workspace_root.update(cx, |i, cx| i.set_value("/", w, cx));
            v.prepare_dot_files(id, cx);
            assert!(v.busy.is_empty() && v.dot_files.is_none());
            assert!(v.status.contains("selection invalidated"));
            v.discard_dot_files(w, cx);
            v.choose_dot_files(id, w, cx);
            v.navigate(Selection::Account(other), w, cx);
        })
        .unwrap();
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|_| Some(vec![path]));
    cx.run_until_parked();
    window
        .update(cx, |v, _, cx| {
            assert!(v.selection == Selection::Account(other));
            assert!(v.dot_picker_request.is_none() && v.picked_dot_files.is_none());
            assert!(v.dot_files_input.read(cx).value().is_empty());
            assert!(v.data.messages(id).is_empty() && v.data.messages(other).is_empty());
            assert_eq!(std::fs::read(v.store.path()).unwrap(), before);
        })
        .unwrap();
    let image_path = dir.path().join("chosen-image.png");
    window
        .update(cx, |v, w, cx| v.choose_dot_files(other, w, cx))
        .unwrap();
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|_| Some(vec![image_path.clone(), second.clone()]));
    cx.run_until_parked();
    window
        .update(cx, |v, w, cx| {
            assert!(v.picked_dot_files.is_none());
            assert!(v.status.contains("do not mix"));
            v.choose_dot_files(other, w, cx);
        })
        .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![image_path.clone()]));
    cx.run_until_parked();
    window
        .update(cx, |v, _, cx| {
            assert_eq!(v.picked_image().unwrap().paths, vec![image_path.clone()]);
            assert!(v.dot_image.is_none() && v.busy.is_empty());
            assert!(v.dot_files_input.read(cx).value().is_empty());
            assert!(v.generic_files_pending(cx));
        })
        .unwrap();
    // Bytes do not exist until after native chooser selection, proving the
    // selection itself is metadata-only and needs the same explicit preview.
    image::RgbImage::from_pixel(3, 2, image::Rgb([50, 100, 150]))
        .save(&image_path)
        .unwrap();
    window
        .update(cx, |v, _, cx| v.prepare_dot_image(other, cx))
        .unwrap();
    cx.run_until_parked();
    window
        .update(cx, |v, _, cx| {
            let receipt = v.dot_image.as_ref().unwrap().image.receipt();
            assert_eq!((receipt.width, receipt.height), (3, 2));
            assert!(v.status.contains("No upload"));
            v.invalidate_picker_grant(Some(other));
            assert!(v.picked_image().unwrap().paths.is_empty() && v.dot_image.is_none());
            v.prepare_dot_image(other, cx);
            assert!(v.busy.is_empty() && v.dot_image.is_none());
            assert!(v.status.contains("grant invalidated"));
            assert_eq!(std::fs::read(v.store.path()).unwrap(), before);
        })
        .unwrap();
}

#[test]
fn native_picker_image_preview_offscreen_window() {
    std::thread::Builder::new()
        .name("conclave-image-picker-wgpu".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_image_picker_preview)
        .unwrap()
        .join()
        .unwrap();
}
fn exercise_image_picker_preview() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("chosen-photo.jpeg");
    image::RgbImage::from_pixel(5, 4, image::Rgb([100, 50, 125]))
        .save(&path)
        .unwrap();
    let expected =
        conclave::attachment::PreparedImage::decode(&std::fs::read(&path).unwrap()).unwrap();
    let mut a = Account::new(
        "Image fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    a.remote_profile = Some("fixture-profile".into());
    a.remote_room = Some("fixture-room".into());
    let id = a.id;
    let mut data = Snapshot::default();
    data.add_account(a.clone()).unwrap();
    let store = Store::new(dir.path().join("image-picker.json"))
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
                    size: size(px(1400.), px(1600.)),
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
        w.click(SharedString::from(format!("account-{id}")), cx);
        if w.try_find("dot-pane-Media").is_none() {
            w.click("workbench-category-Pages", cx);
        }
        crate::reveal_inspector_section(w, "dot-pane-Media", cx);
        crate::open_inspector_section(w, "dot-pane-Media", cx);
        view.update(cx, |v, cx| {
            let super::PickedDotSelection::Image(picked) =
                super::PickedDotFiles::classify(a.clone(), vec![path.clone()]).unwrap()
            else {
                panic!("image dispatch")
            };
            v.picked_dot_files = Some(picked);
            assert!(v.workspace_root.read(cx).value().is_empty());
            assert!(v.workspace_file.read(cx).value().is_empty());
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.find("dot-picker-image-path").visible());
        assert_ne!(w.find("dot-prepare-image").disabled(), Some(true));
        assert!(w.try_find("dot-send-image").is_none());
        w.click("dot-prepare-image", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let v = view.read(cx);
        let image = &v.dot_image.as_ref().unwrap().image;
        assert_eq!(image.receipt(), expected.receipt());
        assert_eq!(image.png(), expected.png());
        assert_eq!(w.find("dot-send-image").disabled(), Some(true));
        assert!(
            texts(w)
                .iter()
                .any(|t| t.visible() && t.text() == "No caption (image only)")
        );
        let approval =
            conclave::DotImageApproval::new(v.data.account(id).unwrap(), "", image.receipt())
                .unwrap();
        assert!(texts(w).iter().any(|t| t.visible()
            && t.text() == format!("Approval SHA-256: {}", approval.approval_sha256())));
        let typed = conclave::Message::new_dot_image(
            v.data.account(id).unwrap(),
            String::new(),
            image.receipt().clone(),
        )
        .unwrap();
        assert!(typed.text.is_empty() && typed.dot_image_approval.is_some());
        assert!(v.credentials.is_empty() && v.data.messages(id).is_empty() && v.busy.is_empty());
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
        // Source replacement cannot change immutable already rendered PNG.
        std::fs::write(&path, b"replaced after preview").unwrap();
        assert_eq!(image.png(), expected.png());
    })
    .unwrap();
    let frame = cx.capture_screenshot(handle).unwrap();
    assert!(frame.pixels().any(|p| p.0 != frame.get_pixel(0, 0).0));
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            // Synthetic session for enabled-state only: never click Send.
            v.credentials
                .set(id, "synthetic-image-fixture-only".into())
                .unwrap();
            cx.notify();
        });
        w.render_frame(cx);
        assert!(view.read(cx).composer.read(cx).value().is_empty());
        assert_ne!(w.find("dot-send-image").disabled(), Some(true));
        assert!(view.read(cx).data.messages(id).is_empty());
        view.update(cx, |v, cx| {
            v.credentials.remove(id);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("dot-picker-image-discard", cx);
        assert!(view.read(cx).picked_image().is_none() && view.read(cx).dot_image.is_none());
    })
    .unwrap();
}
