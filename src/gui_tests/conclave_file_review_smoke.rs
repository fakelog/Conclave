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
        // Clearing only the caption must not silently discard an actual
        // attachment selection or its stale review (including files-only).
        let v = view.read(cx);
        assert!(v.selection == Selection::Account(first));
        assert!(v.composer.read(cx).value().is_empty());
        assert!(!v.dot_files_input.read(cx).value().is_empty());
        assert_eq!(
            v.dot_files.as_ref().unwrap().journal.approval_sha256,
            approval
        );
        // Explicit discard uses the same production handler as the Media
        // button; no simulated state clearing or upload.
        view.update(cx, |v, cx| v.discard_dot_files(window, cx));
        let v = view.read(cx);
        assert!(v.dot_files.is_none());
        assert!(v.dot_files_input.read(cx).value().is_empty());
        assert!(v.status.contains("Nothing uploaded"));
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
        "Native multi-file Media: actual review click, two visible SHA/name/MIME/size rows, pinned prompt and approval digest, edited input invalidation, offline Send disabled, caption-only clear preserves selection, explicit discard permits target switch; physical {dimensions:?}; no credentials/network/storage mutation."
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
    // Use the real Kit Root so dialog/sheet checks have the same owner as
    // the production chooser even though the OS response is simulated.
    struct PickerWindow {
        handle: gpui_kit::AnyWindowHandle,
        view: Entity<View>,
    }
    impl PickerWindow {
        fn update<R>(
            &self,
            cx: &mut gpui_kit::TestAppContext,
            update: impl FnOnce(&mut View, &mut gpui_kit::Window, &mut gpui_kit::Context<View>) -> R,
        ) -> gpui_kit::Result<R> {
            cx.update_window(self.handle, |_, w, cx| {
                self.view.update(cx, |v, cx| update(v, w, cx))
            })
        }
    }
    let cell = Rc::new(RefCell::new(None::<Entity<View>>));
    let capture = cell.clone();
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
    let window = PickerWindow {
        handle: cx.update(|cx| cx.windows().last().copied()).unwrap(),
        view: cell.borrow_mut().take().unwrap(),
    };
    drop(opening);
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
            let generation = v.profile_switch_route_generation;
            v.toggle_conversation_details(w, cx);
            assert!(!v.inspector);
            v.toggle_conversation_details(w, cx);
            assert!(v.inspector && v.dot_pane == DotPane::Media);
            assert_ne!(generation, v.profile_switch_route_generation);
        })
        .unwrap();
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|_| Some(vec![path.clone()]));
    cx.run_until_parked();
    window
        .update(cx, |v, w, cx| {
            assert!(v.selection == Selection::Account(id));
            assert!(v.dot_picker_request.is_none() && v.picked_dot_files.is_none());
            assert!(v.dot_files.is_none() && v.dot_image.is_none() && v.busy.is_empty());
            assert!(v.dot_files_input.read(cx).value().is_empty());
            assert!(v.status.contains("chooser result discarded"));
            assert!(!path.exists());
            assert_eq!(std::fs::read(v.store.path()).unwrap(), before);
            // The same endpoint is selected throughout a Settings round
            // trip. The native response must not restore the old grant.
            v.choose_dot_files(id, w, cx);
            let generation = v.app_settings_scope_generation;
            v.open_app_settings(w, cx);
            assert!(v.app_settings_open);
            v.leave_app_settings(w, cx);
            assert!(!v.app_settings_open);
            assert_ne!(generation, v.app_settings_scope_generation);
        })
        .unwrap();
    assert!(cx.did_prompt_for_paths());
    let stale_image = dir.path().join("stale-settings.png");
    cx.simulate_path_prompt_response(|_| Some(vec![stale_image.clone()]));
    cx.run_until_parked();
    window
        .update(cx, |v, w, cx| {
            assert!(v.selection == Selection::Account(id) && v.inspector);
            assert!(v.dot_picker_request.is_none() && v.picked_dot_files.is_none());
            assert!(v.dot_files.is_none() && v.dot_image.is_none() && v.busy.is_empty());
            assert!(v.dot_files_input.read(cx).value().is_empty());
            assert!(v.status.contains("chooser result discarded"));
            assert!(!stale_image.exists());
            assert_eq!(std::fs::read(v.store.path()).unwrap(), before);
            // Vault Save can preserve a completed local review, never an
            // outstanding chooser that preceded the Settings scope.
            v.choose_dot_files(id, w, cx);
            assert!(v.dot_picker_request.is_some());
            v.open_app_settings(w, cx);
            v.vault_pass.update(cx, |i, cx| {
                i.set_value("synthetic local vault passphrase", w, cx)
            });
            v.vault_action(true, w, cx);
            assert!(v.dot_picker_request.is_none());
            v.leave_app_settings(w, cx);
        })
        .unwrap();
    assert!(cx.did_prompt_for_paths());
    let stale_save = dir.path().join("stale-vault-save.txt");
    cx.simulate_path_prompt_response(|_| Some(vec![stale_save.clone()]));
    cx.run_until_parked();
    window
        .update(cx, |v, w, cx| {
            assert!(v.dot_picker_request.is_none() && v.picked_dot_files.is_none());
            assert!(v.dot_files.is_none() && v.dot_image.is_none() && v.busy.is_empty());
            assert!(v.dot_files_input.read(cx).value().is_empty());
            assert!(!stale_save.exists());
            assert_eq!(std::fs::read(v.store.path()).unwrap(), before);
            assert!(!v.vault_busy);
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
            let edited = v.dot_files_input.read(cx).value().replace(
                "chosen.txt | text/plain",
                "renamed.log | application/octet-stream",
            );
            v.dot_files_input
                .update(cx, |i, cx| i.set_value(edited, w, cx));
            v.composer
                .update(cx, |i, cx| i.set_value("kept caption", w, cx));
        })
        .unwrap();
    cx.run_until_parked();
    let original = window
        .update(cx, |v, w, cx| {
            let raw = v.dot_files_input.read(cx).value();
            v.choose_dot_files(id, w, cx);
            assert!(v.dot_picker_request.is_some());
            raw
        })
        .unwrap();
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|options| {
        assert!(options.multiple);
        None
    });
    cx.run_until_parked();
    let appended = dir.path().join("another-folder").join("extra.json");
    window
        .update(cx, |v, w, cx| {
            assert_eq!(v.picked_dot_files.as_ref().unwrap().paths, selected);
            assert_eq!(v.dot_files_input.read(cx).value(), original);
            v.choose_dot_files(id, w, cx);
        })
        .unwrap();
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|_| Some(vec![appended.clone()]));
    cx.run_until_parked();
    let all = vec![path.clone(), second.clone(), appended.clone()];
    let combined = window
        .update(cx, |v, w, cx| {
            assert_eq!(v.picked_dot_files.as_ref().unwrap().paths, all);
            let raw = v.dot_files_input.read(cx).value();
            assert!(raw.starts_with(original.as_ref()));
            assert!(raw.contains("extra.json | application/json"));
            assert_eq!(v.composer.read(cx).value().as_ref(), "kept caption");
            assert!(v.dot_files.is_none() && v.busy.is_empty() && !appended.exists());
            assert_eq!(std::fs::read(v.store.path()).unwrap(), before);
            v.choose_dot_files(id, w, cx);
            raw
        })
        .unwrap();
    // Six additional paths plus three existing exceed the same eight-file
    // cap. The entire attempted append is rejected; no path grant changes.
    cx.simulate_path_prompt_response(|_| {
        Some(
            (0..6)
                .map(|i| dir.path().join(format!("over-{i}.txt")))
                .collect(),
        )
    });
    cx.run_until_parked();
    window
        .update(cx, |v, w, cx| {
            assert_eq!(v.picked_dot_files.as_ref().unwrap().paths, all);
            assert_eq!(v.dot_files_input.read(cx).value(), combined);
            assert!(v.status.contains("No files added"));
            assert!(v.dot_files.is_none() && v.busy.is_empty());
            v.choose_dot_files(id, w, cx);
        })
        .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![path.clone()]));
    cx.run_until_parked();
    window
        .update(cx, |v, w, cx| {
            assert_eq!(v.picked_dot_files.as_ref().unwrap().paths, all);
            assert_eq!(v.dot_files_input.read(cx).value(), combined);
            assert!(v.status.contains("No files added"));
            v.choose_dot_files(id, w, cx);
        })
        .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![dir.path().join("unsupported.png")]));
    cx.run_until_parked();
    let invalidated = dir.path().join("stale.txt");
    window
        .update(cx, |v, w, cx| {
            assert_eq!(v.picked_dot_files.as_ref().unwrap().paths, all);
            assert!(v.status.contains("No files added"));
            v.choose_dot_files(id, w, cx);
            v.dot_files_input.update(cx, |i, cx| {
                i.set_value(combined.replace("renamed.log", "changed.log"), w, cx)
            });
        })
        .unwrap();
    cx.run_until_parked();
    window
        .update(cx, |v, w, cx| {
            v.dot_files_input
                .update(cx, |i, cx| i.set_value(combined.clone(), w, cx))
        })
        .unwrap();
    cx.run_until_parked();
    cx.simulate_path_prompt_response(|_| Some(vec![invalidated.clone()]));
    cx.run_until_parked();
    window
        .update(cx, |v, w, cx| {
            assert_eq!(v.picked_dot_files.as_ref().unwrap().paths, all);
            assert_eq!(v.dot_files_input.read(cx).value(), combined);
            assert!(v.status.contains("selection changed"));
            v.choose_dot_files(id, w, cx);
            let token = v.dot_picker_request.unwrap();
            v.cancel_attachment_chooser(token, cx);
            assert!(v.dot_picker_request.is_none());
            assert_eq!(v.picked_dot_files.as_ref().unwrap().paths, all);
        })
        .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![invalidated.clone()]));
    cx.run_until_parked();
    window
        .update(cx, |v, _, cx| {
            assert_eq!(v.picked_dot_files.as_ref().unwrap().paths, all);
            assert_eq!(v.dot_files_input.read(cx).value(), combined);
            assert!(v.dot_files.is_none() && v.busy.is_empty());
            assert!(!path.exists() && !second.exists() && !appended.exists());
            assert_eq!(std::fs::read(v.store.path()).unwrap(), before);
        })
        .unwrap();
    // Materialize only exact chosen synthetic paths after all selections.
    // The existing explicit Prepare reads them as one ordered local review.
    std::fs::create_dir_all(appended.parent().unwrap()).unwrap();
    std::fs::write(&path, b"first exact").unwrap();
    std::fs::write(&second, b"a,b").unwrap();
    std::fs::write(&appended, b"{}").unwrap();
    window
        .update(cx, |v, _, cx| v.prepare_dot_files(id, cx))
        .unwrap();
    cx.run_until_parked();
    window
        .update(cx, |v, w, cx| {
            assert_eq!(v.picked_dot_files.as_ref().unwrap().paths, all);
            assert_eq!(v.dot_files_input.read(cx).value(), combined);
            assert_eq!(v.composer.read(cx).value().as_ref(), "kept caption");
            let review = v.dot_files.as_ref().unwrap();
            assert_eq!(review.prompt, "kept caption");
            assert_eq!(review.selection, combined.as_ref());
            assert_eq!(
                review
                    .journal
                    .files
                    .iter()
                    .map(|f| (f.name.as_str(), f.mime_type.as_str(), f.bytes))
                    .collect::<Vec<_>>(),
                vec![
                    ("renamed.log", "application/octet-stream", 11),
                    ("table.csv", "text/csv", 3),
                    ("extra.json", "application/json", 2)
                ]
            );
            assert!(v.attachment_append_pin(id, cx).is_none());
            assert!(v.attachment_choose_reason(id, cx).is_some());
            v.choose_dot_files(id, w, cx);
            assert!(v.dot_picker_request.is_none());
            assert!(v.dot_files.is_some() && v.busy.is_empty());
            assert!(v.data.messages(id).is_empty());
            assert_eq!(std::fs::read(v.store.path()).unwrap(), before);
            v.composer.update(cx, |i, cx| i.set_value("", w, cx));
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
            assert!(v.mixed_attachment_dialog.is_none());
            assert!(
                v.status
                    .contains("Mixed batch needs a current exact Dot credential")
            );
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
    let old_preview = window
        .update(cx, |v, w, cx| {
            let pin = v.image_prepare_pin(other, cx).unwrap();
            v.prepare_dot_image(&pin, w, cx);
            pin
        })
        .unwrap();
    cx.run_until_parked();
    window
        .update(cx, |v, w, cx| {
            let receipt = v.dot_image.as_ref().unwrap().image.receipt();
            assert_eq!((receipt.width, receipt.height), (3, 2));
            assert!(v.status.contains("No upload"));
            v.invalidate_picker_grant(Some(other));
            assert!(v.picked_image().unwrap().paths.is_empty() && v.dot_image.is_none());
            assert!(v.image_prepare_pin(other, cx).is_none());
            let status = v.status.clone();
            v.prepare_dot_image(&old_preview, w, cx);
            assert!(v.busy.is_empty() && v.dot_image.is_none());
            assert_eq!(v.status, status); // obsolete action cannot alter current grant or feedback
            assert_eq!(std::fs::read(v.store.path()).unwrap(), before);
        })
        .unwrap();
}

#[test]
fn native_incremental_attachment_chooser_buttons() {
    std::thread::Builder::new()
        .name("incremental-chooser-buttons".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let dispatcher = gpui_kit::TestDispatcher::new(0);
            let mut cx =
                gpui_kit::TestAppContext::build(dispatcher, Some("incremental-chooser-buttons"));
            exercise_incremental_attachment_chooser_buttons(&mut cx);
            cx.run_until_parked();
            cx.quit();
            cx.run_until_parked();
        })
        .unwrap()
        .join()
        .unwrap();
}

fn exercise_incremental_attachment_chooser_buttons(cx: &mut gpui_kit::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("first.txt");
    let second = dir.path().join("second.json");
    let late = dir.path().join("late.txt");
    let photo = dir.path().join("photo.png");
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let mut a = Account::new(
        "Chooser widget fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    a.remote_profile = Some("fixture-widget-profile".into());
    a.remote_room = Some("fixture-widget-room".into());
    let id = a.id;
    data.add_account(a).unwrap();
    store.save(&data).unwrap();
    let before = std::fs::read(store.path()).unwrap();

    let cell = Rc::new(RefCell::new(None::<Entity<View>>));
    let capture = cell.clone();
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
                let v = cx.new(move |cx| View::new(store, data, w, cx));
                *capture.borrow_mut() = Some(v.clone());
                v
            },
        )
    });
    cx.run_until_parked();
    let handle = cx.update(|cx| cx.windows().last().copied()).unwrap();
    drop(opening);
    let view = cell.borrow_mut().take().unwrap();
    let click = |cx: &mut gpui_kit::TestAppContext, element: &'static str| {
        cx.update_window(handle, |_, w, app| {
            w.render_frame(app);
            if element.starts_with("dot-files-") {
                for _ in 0..40 {
                    let e = w.find(element);
                    let b = e.bounds();
                    let area = w.find("workbench-scroll").bounds();
                    if e.visible()
                        && b.origin.y >= area.origin.y
                        && b.origin.y + b.size.height <= area.origin.y + area.size.height
                    {
                        break;
                    }
                    let delta = if b.origin.y < area.origin.y {
                        160.
                    } else {
                        -160.
                    };
                    w.scroll(
                        "workbench-scroll",
                        gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(delta))),
                        app,
                    );
                    w.render_frame(app);
                }
            }
            assert!(w.find(element).visible(), "{element}");
            assert_ne!(w.find(element).disabled(), Some(true), "{element}");
            w.click(element, app);
        })
        .unwrap();
        cx.run_until_parked();
    };

    cx.update_window(handle, |_, w, app| {
        view.update(app, |v, cx| {
            v.navigate(Selection::Account(id), w, cx);
            v.credentials
                .set(id, "synthetic-local-widget-only".into())
                .unwrap();
            v.dot_pane = DotPane::Chat;
            v.inspector = false;
            v.composer
                .update(cx, |i, cx| i.set_value("Exact retained caption", w, cx));
            cx.notify();
        });
        w.render_frame(app);
        assert_ne!(w.find("chat-attach-image").disabled(), Some(true));
        platform_composer_drop(w, app, vec![first.clone()]);
    })
    .unwrap();
    cx.run_until_parked();
    let original = cx.update(|app| {
        let v = view.read(app);
        assert!(!v.inspector && v.dot_pane == DotPane::Chat);
        assert_eq!(
            v.picked_dot_files.as_ref().unwrap().paths,
            vec![first.clone()]
        );
        assert!(v.dot_files.is_none() && !first.exists());
        v.dot_files_input.read(app).value()
    });
    cx.update_window(handle, |_, w, app| {
        w.render_frame(app);
        assert_eq!(w.find("chat-attach-image").label(), Some("Add more files"));
    })
    .unwrap();
    // Real composer '+' callback captures a pin before the intentional pane
    // change, then the picker captures a fresh pin after opening Media.
    click(cx, "chat-attach-image");
    assert!(cx.did_prompt_for_paths());
    cx.update(|app| {
        let v = view.read(app);
        assert!(v.inspector && v.dot_pane == DotPane::Media);
        assert!(v.dot_picker_request.is_some());
    });
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && !options.directories && options.multiple);
        assert_eq!(options.prompt.as_deref(), Some("Add more files"));
        None
    });
    cx.run_until_parked();
    cx.update(|app| {
        let v = view.read(app);
        assert_eq!(v.dot_files_input.read(app).value(), original);
        assert_eq!(
            v.picked_dot_files.as_ref().unwrap().paths,
            vec![first.clone()]
        );
    });

    // Actual Media Add button, chooser cancel button, and delayed platform
    // response. The old path grant is never discarded by either cancel.
    cx.update_window(handle, |_, w, app| {
        w.render_frame(app);
        assert_eq!(w.find("dot-files-choose").label(), Some("Add more files…"));
    })
    .unwrap();
    click(cx, "dot-files-choose");
    assert!(cx.did_prompt_for_paths());
    cx.update_window(handle, |_, w, app| {
        w.render_frame(app);
        assert_eq!(w.find("chat-attach-image").disabled(), Some(true));
        assert_eq!(w.find("dot-files-choose").disabled(), Some(true));
        assert_eq!(
            w.find("composer-attachments-discard").label(),
            Some("Ignore result")
        );
    })
    .unwrap();
    click(cx, "composer-attachments-discard");
    cx.update(|app| {
        let v = view.read(app);
        assert!(v.dot_picker_request.is_none());
        assert!(
            v.status.contains("ignore this chooser result")
                && v.status.contains("system dialog's Cancel")
        );
    });
    // TestPlatform queues selectors: ignore A, initiate B, then late A
    // may not overwrite B's exact token or the original grant.
    click(cx, "dot-files-choose");
    let b = cx.update(|app| view.read(app).dot_picker_request.unwrap());
    cx.simulate_path_prompt_response(|_| Some(vec![late.clone()]));
    cx.run_until_parked();
    cx.update(|app| {
        let v = view.read(app);
        assert_eq!(
            v.picked_dot_files.as_ref().unwrap().paths,
            vec![first.clone()]
        );
        assert_eq!(v.dot_files_input.read(app).value(), original);
        assert_eq!(v.dot_picker_request, Some(b));
    });

    assert!(cx.did_prompt_for_paths());
    cx.update_window(handle, |_, w, app| {
        w.render_frame(app);
        assert_eq!(
            w.find("dot-files-discard").label(),
            Some("Ignore chooser result")
        );
    })
    .unwrap();
    click(cx, "dot-files-discard");
    cx.simulate_path_prompt_response(|_| Some(vec![late.clone()]));
    cx.run_until_parked();
    cx.update(|app| assert_eq!(view.read(app).dot_files_input.read(app).value(), original));
    click(cx, "dot-files-choose");
    cx.simulate_path_prompt_response(|_| Some(vec![second.clone()]));
    cx.run_until_parked();
    cx.update(|app| {
        let v = view.read(app);
        assert_eq!(
            v.picked_dot_files.as_ref().unwrap().paths,
            vec![first.clone(), second.clone()]
        );
        assert!(
            v.dot_files_input
                .read(app)
                .value()
                .starts_with(original.as_ref())
        );
        assert_eq!(
            v.composer.read(app).value().as_ref(),
            "Exact retained caption"
        );
        assert!(v.dot_files.is_none() && v.busy.is_empty());
        assert!(!first.exists() && !second.exists() && !late.exists());
        assert_eq!(std::fs::read(v.store.path()).unwrap(), before);
    });

    // A full native grant advertises that removing a file is required.
    // Use real picker callback; its metadata-only paths need not exist.
    click(cx, "dot-files-choose");
    let remaining: Vec<_> = (0..6)
        .map(|i| dir.path().join(format!("max-{i}.txt")))
        .collect();
    cx.simulate_path_prompt_response(|_| Some(remaining.clone()));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, app| {
        w.render_frame(app);
        let v = view.read(app);
        assert_eq!(v.picked_dot_files.as_ref().unwrap().paths.len(), 8);
        assert_eq!(
            v.attachment_choose_reason(id, app),
            Some("Maximum 8 files selected. Remove a file before adding more.")
        );
        assert_eq!(w.find("chat-attach-image").disabled(), Some(true));
        assert_eq!(w.find("dot-files-choose").disabled(), Some(true));
    })
    .unwrap();
    click(cx, "dot-files-discard");
    click(cx, "chat-attach-image");
    cx.simulate_path_prompt_response(|_| Some(vec![first.clone(), second.clone()]));
    cx.run_until_parked();

    // Reviewed, manually authored and single-image grants remain distinct:
    // neither generic chooser button can replace or append to them.
    std::fs::write(&first, b"first").unwrap();
    std::fs::write(&second, b"{}").unwrap();
    cx.update_window(handle, |_, w, app| {
        view.update(app, |v, cx| v.prepare_dot_files(id, cx));
        w.render_frame(app);
    })
    .unwrap();
    cx.run_until_parked();
    let disabled = |cx: &mut gpui_kit::TestAppContext| {
        cx.update_window(handle, |_, w, app| {
            w.render_frame(app);
            assert_eq!(w.find("chat-attach-image").disabled(), Some(true));
            assert_eq!(w.find("dot-files-choose").disabled(), Some(true));
            assert!(view.read(app).dot_picker_request.is_none());
        })
        .unwrap();
    };
    cx.update(|app| {
        let v = view.read(app);
        assert!(v.dot_files.is_some());
        assert_eq!(
            v.attachment_choose_reason(id, app),
            Some("Files already reviewed. Discard the selection to choose a new batch.")
        );
    });
    disabled(cx);
    click(cx, "dot-files-discard");
    cx.update_window(handle, |_, w, app| {
        view.update(app, |v, cx| {
            v.dot_files_input.update(cx, |i, cx| {
                i.set_value(
                    format!("{} | manual.txt | text/plain", first.display()),
                    w,
                    cx,
                )
            });
        });
    })
    .unwrap();
    cx.run_until_parked();
    disabled(cx);
    click(cx, "dot-files-discard");
    click(cx, "chat-attach-image");
    cx.simulate_path_prompt_response(|_| Some(vec![photo.clone()]));
    cx.run_until_parked();
    cx.update(|app| {
        assert_eq!(
            view.read(app).picked_image().unwrap().paths,
            vec![photo.clone()]
        )
    });
    disabled(cx);
    click(cx, "composer-remove-image");
    click(cx, "chat-attach-image");
    cx.simulate_path_prompt_response(|_| Some(vec![photo.clone(), first.clone()]));
    cx.run_until_parked();
    cx.update(|app| {
        let v = view.read(app);
        assert!(v.mixed_attachment_dialog.is_some());
        assert!(v.attachment_choose_reason(id, app).is_some());
        assert!(v.attachment_chooser_action_pin(id, app).is_none());
        assert!(v.dot_files.is_none() && v.busy.is_empty());
        assert!(v.data.messages(id).is_empty());
        assert_eq!(std::fs::read(v.store.path()).unwrap(), before);
        assert!(!photo.exists() && !late.exists());
    });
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

#[test]
fn native_image_prepare_and_painted_send_exact_scope() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_image_prepare_and_send_scope)
        .unwrap()
        .join()
        .unwrap();
}
fn exercise_image_prepare_and_send_scope() {
    use gpui_kit::Focusable as _;
    use std::sync::atomic::AtomicBool;
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("first.png");
    let second = dir.path().join("second.png");
    image::RgbImage::from_pixel(5, 4, image::Rgb([100, 50, 125]))
        .save(&first)
        .unwrap();
    image::RgbImage::from_pixel(5, 4, image::Rgb([10, 20, 30]))
        .save(&second)
        .unwrap();
    let expected =
        conclave::attachment::PreparedImage::decode(&std::fs::read(&first).unwrap()).unwrap();
    let path = dir.path().join("workspace.json");
    let store = Store::new(path.clone()).lock().unwrap();
    let mut a = Account::new(
        "Image stale fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    a.remote_profile = Some("image-fixture-profile".into());
    a.remote_room = Some("image-fixture-room".into());
    let id = a.id;
    let mut other = Account::new(
        "Other fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    other.remote_profile = Some("other-fixture-profile".into());
    other.remote_room = Some("other-fixture-room".into());
    let other_id = other.id;
    let mut data = Snapshot::default();
    data.add_account(a.clone()).unwrap();
    data.add_account(other).unwrap();
    store.save(&data).unwrap();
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
                    size: size(px(1400.), px(1600.)),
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
    let view = cell.borrow_mut().take().unwrap();
    let set_file = |file: &std::path::Path, w: &mut gpui_kit::Window, cx: &mut gpui_kit::App| {
        view.update(cx, |v, cx| {
            v.workspace_file.update(cx, |i, cx| {
                i.set_value(file.to_string_lossy().into_owned(), w, cx)
            });
            cx.notify();
        });
    };
    let clean = |v: &View| {
        assert!(v.data.messages(id).is_empty() && v.data.messages(other_id).is_empty());
        assert!(v.dot_live.is_none() && v.dot_watch.is_none());
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
    };
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            v.navigate(Selection::Account(id), w, cx);
            v.dot_pane = DotPane::Media;
            v.inspector = true;
            v.reply_test_forbid_dispatch = true; // any unexpected send admission must panic before claim/adapter
            v.workspace_root.update(cx, |i, cx| {
                i.set_value(dir.path().to_string_lossy().into_owned(), w, cx)
            });
            cx.notify();
        });
        set_file(&first, w, cx);
    })
    .unwrap();
    cx.run_until_parked();
    let replacement = Arc::new(AtomicBool::new(false));
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert_ne!(w.find("dot-prepare-image").disabled(), Some(true));
        // Exact same actual race as the pre-fix witness.
        w.click("dot-prepare-image", cx);
        view.update(cx, |v, cx| {
            assert!(v.busy.contains_key(&id));
            assert!(!Arc::ptr_eq(v.busy.get(&id).unwrap(), &replacement));
            v.busy.insert(id, replacement.clone());
            v.status = "New worker sentinel".into();
            cx.notify();
        });
        set_file(&second, w, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, _, cx| {
        let v = view.read(cx);
        assert!(Arc::ptr_eq(v.busy.get(&id).unwrap(), &replacement));
        assert!(v.dot_image.is_none());
        assert_eq!(v.status, "New worker sentinel");
        clean(v);
        view.update(cx, |v, cx| {
            v.busy.remove(&id);
            cx.notify();
        });
    })
    .unwrap();
    // Own busy lease retires, but a source edit (including ABA after the
    // normal Input Change effects) cannot install stale bytes or feedback.
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("dot-prepare-image", cx);
        assert!(view.read(cx).busy.contains_key(&id));
        // set_value is silent by design. Use actual stock text input so the
        // A→B→A edits produce the Change effects this witness must fence.
        view.read(cx)
            .workspace_file
            .read(cx)
            .focus_handle(cx)
            .focus(w, cx);
        w.press("ctrl-a", cx);
        w.input(first.to_string_lossy().as_ref(), cx);
        assert_eq!(
            view.read(cx).workspace_file.read(cx).value().as_ref(),
            first.to_string_lossy().as_ref()
        );
        w.press("ctrl-a", cx);
        w.input(second.to_string_lossy().as_ref(), cx);
        assert_eq!(
            view.read(cx).workspace_file.read(cx).value().as_ref(),
            second.to_string_lossy().as_ref()
        );
        view.update(cx, |v, cx| {
            v.status = "Source edited sentinel".into();
            cx.notify();
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        let v = view.read(cx);
        assert!(v.busy.is_empty() && v.dot_image.is_none());
        assert_eq!(v.status, "Source edited sentinel");
        clean(v);
        // A real navigation away and back cannot revive the old preview.
        w.render_frame(cx);
        w.click("dot-prepare-image", cx);
        view.update(cx, |v, cx| {
            v.navigate(Selection::Account(other_id), w, cx);
            assert!(v.selection == Selection::Account(other_id));
            v.navigate(Selection::Account(id), w, cx);
            assert!(v.selection == Selection::Account(id));
            v.dot_pane = DotPane::Media;
            v.inspector = true;
            v.status = "Navigation sentinel".into();
            cx.notify();
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        let v = view.read(cx);
        assert!(v.busy.is_empty() && v.dot_image.is_none());
        assert_eq!(v.status, "Navigation sentinel");
        clean(v);
        // Pure local decode, never a provider request. A replaced synthetic
        // credential generation makes even its own result stale.
        w.render_frame(cx);
        w.click("dot-prepare-image", cx);
        view.update(cx, |v, cx| {
            v.credentials
                .set(id, "synthetic-image-only".into())
                .unwrap();
            v.status = "Credential sentinel".into();
            cx.notify();
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        let v = view.read(cx);
        assert!(v.busy.is_empty() && v.dot_image.is_none());
        assert_eq!(v.status, "Credential sentinel");
        clean(v);
        view.update(cx, |v, cx| {
            v.credentials.remove(id);
            cx.notify();
        });
        set_file(&first, w, cx);
    })
    .unwrap();
    cx.run_until_parked();
    // Fresh explicit preview works offline, even if caption changes during
    // decoding: new paint reviews the current exact caption.
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("dot-prepare-image", cx);
        view.update(cx, |v, cx| {
            v.composer
                .update(cx, |i, cx| i.set_value("Caption A", w, cx));
            cx.notify();
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        let v = view.read(cx);
        assert_eq!(
            v.dot_image.as_ref().unwrap().image.receipt(),
            expected.receipt()
        );
        assert_eq!(v.dot_image.as_ref().unwrap().image.png(), expected.png());
        assert!(v.credentials.is_empty() && v.busy.is_empty());
        clean(v);
        view.update(cx, |v, cx| {
            v.credentials
                .set(id, "synthetic-image-only".into())
                .unwrap();
            cx.notify();
        });
        w.render_frame(cx);
        assert_ne!(w.find("dot-send-image").disabled(), Some(true));
        let old = view.read(cx).image_send_pin(id, cx).unwrap();
        assert_eq!(old.caption.as_ref(), "Caption A");
        assert!(
            texts(w).iter().any(
                |t| t.text() == format!("Approval SHA-256: {}", old.approval.approval_sha256())
            )
        );
        view.update(cx, |v, cx| {
            v.composer
                .update(cx, |i, cx| i.set_value("Caption B", w, cx));
            // Exact old painted action invoked before repaint. The fixture
            // assertion forbids dispatch if the obsolete pin is admitted.
            v.send_dot_image(&old, w, cx);
            assert_eq!(v.composer.read(cx).value().as_ref(), "Caption B");
            assert!(v.dot_image.is_some() && v.busy.is_empty());
            clean(v);
        });
    })
    .unwrap();
    cx.run_until_parked();
    let old_pin = cx
        .update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let v = view.read(cx);
            let pin = v.image_send_pin(id, cx).unwrap();
            assert_eq!(pin.caption.as_ref(), "Caption B");
            assert_eq!(
                pin.approval,
                conclave::DotImageApproval::new(&a, "Caption B", expected.receipt()).unwrap()
            );
            // External replacement cannot change the approved immutable PNG.
            std::fs::write(&first, b"not the reviewed image").unwrap();
            assert_eq!(pin.image.png(), expected.png());
            image::RgbImage::from_pixel(5, 4, image::Rgb([100, 50, 125]))
                .save(&first)
                .unwrap();
            // Same bytes/source after explicit re-preview still require a new
            // local review identity. Old Arc cannot authorize the replacement.
            w.click("dot-prepare-image", cx);
            pin
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let v = view.read(cx);
        let current = v.image_send_pin(id, cx).unwrap();
        assert_eq!(current.approval, old_pin.approval);
        assert!(!Arc::ptr_eq(&current.image, &old_pin.image));
        view.update(cx, |v, cx| {
            v.send_dot_image(&old_pin, w, cx);
            assert!(v.dot_image.is_some() && v.busy.is_empty());
            clean(v);
        });
        // Source edits preserve immutable preview for inspection but disable
        // its old approval until an explicit re-preview.
        set_file(&second, w, cx);
        view.update(cx, |v, cx| {
            assert!(v.image_send_pin(id, cx).is_none());
            v.send_dot_image(&current, w, cx);
            assert_eq!(v.dot_image.as_ref().unwrap().image.png(), expected.png());
            assert_eq!(v.composer.read(cx).value().as_ref(), "Caption B");
            clean(v);
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(w.find("dot-send-image").disabled(), Some(true));
        view.update(cx, |v, cx| {
            v.credentials.remove(id);
            cx.notify();
        });
        clean(view.read(cx));
    })
    .unwrap();
}

#[test]
fn native_composer_attachment_chips_standard_and_compact() {
    for (width, height) in [(1440., 900.), (1024., 768.)] {
        std::thread::Builder::new()
            .name("conclave-composer-attachments".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(move || exercise_composer_attachment_chips(width, height))
            .unwrap()
            .join()
            .unwrap();
    }
}
// Deliver the actual GPUI platform file-drop sequence to the composer
// hitbox. These are synthetic paths, not an OS drag or a live account.
fn platform_composer_drop(
    window: &mut gpui_kit::Window,
    cx: &mut gpui_kit::App,
    paths: Vec<std::path::PathBuf>,
) {
    use gpui_kit::{ExternalPaths, FileDropEvent, PlatformInput};
    let position = window.find("conversation-composer-frame").bounds().center();
    for event in [
        FileDropEvent::Entered {
            position,
            paths: ExternalPaths(paths.into_iter().collect()),
        },
        FileDropEvent::Pending { position },
        FileDropEvent::Submit { position },
        FileDropEvent::Ended,
    ] {
        window.dispatch_event(PlatformInput::FileDrop(event), cx);
    }
}

fn exercise_composer_attachment_chips(width: f32, height: f32) {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("one.txt");
    let q = dir.path().join("two.csv");
    let photo = dir.path().join("photo.png");
    std::fs::write(&p, b"first synthetic").unwrap();
    std::fs::write(&q, b"a,b\n1,2").unwrap();
    image::RgbImage::from_pixel(3, 2, image::Rgb([30, 80, 120]))
        .save(&photo)
        .unwrap();
    let mut a = Account::new(
        "Composer fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    a.remote_profile = Some("composer-profile".into());
    a.remote_room = Some("composer-room".into());
    let id = a.id;
    let mut data = Snapshot::default();
    data.add_account(a.clone()).unwrap();
    let mut other_account = Account::new(
        "Other fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    other_account.remote_profile = Some("other-composer-profile".into());
    other_account.remote_room = Some("other-composer-room".into());
    let other = other_account.id;
    data.add_account(other_account).unwrap();
    let store = Store::new(dir.path().join("composer.json")).lock().unwrap();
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
    let remove_id = |path: &std::path::Path, name: &str, mime: &str| {
        let raw = serde_json::to_vec(&(path.as_os_str().to_string_lossy(), name, mime)).unwrap();
        let digest = ring::digest::digest(&ring::digest::SHA256, &raw);
        let key: String = digest.as_ref().iter().map(|b| format!("{b:02x}")).collect();
        SharedString::from(format!("composer-remove-file-{key}"))
    };
    let reveal = |w: &mut gpui_kit::Window, id: &'static str, cx: &mut gpui_kit::App| {
        for _ in 0..40 {
            let b = w.find(id).bounds();
            let area = w.find("workbench-scroll").bounds();
            if w.find(id).visible()
                && b.origin.y >= area.origin.y
                && b.origin.y + b.size.height <= area.origin.y + area.size.height
            {
                return;
            }
            let delta = if b.origin.y < area.origin.y {
                160.
            } else {
                -160.
            };
            w.scroll(
                "workbench-scroll",
                gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(delta))),
                cx,
            );
            w.render_frame(cx);
        }
        panic!("could not reveal {id}");
    };
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click(SharedString::from(format!("account-{id}")), cx);
        view.update(cx, |v, cx| {
            v.credentials
                .set(id, "synthetic-composer-fixture-only".into())
                .unwrap();
            v.dot_pane = DotPane::Chat;
            v.inspector = false;
            v.composer
                .update(cx, |input, cx| input.set_value("literal caption", w, cx));
            cx.notify();
        });
        w.render_frame(cx);
        // Mixed image and generic paths open the exact local review only;
        // no old generic or single-image grant is created.
        platform_composer_drop(w, cx, vec![p.clone(), photo.clone()]);
        assert!(view.read(cx).picked_dot_files.is_none());
        assert_eq!(view.read(cx).mixed_fixture_rows().len(), 2);
        assert!(view.read(cx).mixed_fixture_receipts().is_empty());
        w.render_frame(cx);
        assert!(w.find("mixed-dialog").visible());
        assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
        w.click("mixed-close", cx);
        assert!(view.read(cx).mixed_attachment_dialog.is_none());
        view.update(cx, |v, cx| {
            v.dot_pane = DotPane::Chat;
            v.inspector = false;
            cx.notify();
        });
        w.render_frame(cx);
        // Drop is an explicit local grant only, not a read or send.
        platform_composer_drop(w, cx, vec![p.clone(), q.clone()]);
        let v = view.read(cx);
        assert_eq!(
            v.picked_dot_files.as_ref().unwrap().paths,
            vec![p.clone(), q.clone()]
        );
        assert!(v.dot_files.is_none() && v.dot_image.is_none() && v.busy.is_empty());
        assert_eq!(v.data.account(id).unwrap(), &a);
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
        w.render_frame(cx);
        // An unreviewed prior native grant can append another generic
        // drop without reading; remove just the added row to retain baseline.
        let extra = dir.path().join("other-folder").join("three.txt");
        platform_composer_drop(w, cx, vec![extra.clone()]);
        w.render_frame(cx);
        assert_eq!(
            view.read(cx).picked_dot_files.as_ref().unwrap().paths,
            vec![p.clone(), q.clone(), extra.clone()]
        );
        assert!(view.read(cx).dot_files.is_none() && !extra.exists());
        w.click(remove_id(&extra, "three.txt", "text/plain"), cx);
        assert_eq!(
            view.read(cx).picked_dot_files.as_ref().unwrap().paths,
            vec![p.clone(), q.clone()]
        );
        // Pending selection cannot silently be replaced by an image drop.
        platform_composer_drop(w, cx, vec![photo.clone()]);
        assert_eq!(
            view.read(cx).picked_dot_files.as_ref().unwrap().paths,
            vec![p.clone(), q.clone()]
        );
        w.render_frame(cx);
        assert!(w.find("composer-attachments").visible());
        assert!(
            texts(w)
                .iter()
                .any(|t| t.visible() && t.text() == "2 attachments")
        );
        assert!(
            texts(w)
                .iter()
                .any(|t| t.visible() && t.text() == "one.txt")
        );
        assert!(
            texts(w)
                .iter()
                .any(|t| t.visible() && t.text() == "two.csv")
        );
        assert_eq!(w.find("send").disabled(), Some(true));
        w.click("composer-attachment-review", cx);
        let v = view.read(cx);
        assert!(v.inspector && v.dot_pane == DotPane::Media);
        assert!(v.dot_files.is_none() && v.busy.is_empty()); // opening review never reads
        reveal(w, "dot-files-review", cx);
        w.click("dot-files-review", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(
            view.read(cx)
                .dot_files
                .as_ref()
                .unwrap()
                .journal
                .files
                .len(),
            2
        );
        assert!(
            texts(w)
                .iter()
                .any(|t| t.visible() && t.text().starts_with("Reviewed locally ·"))
        );
        let chips = w.find("composer-file-chips").bounds();
        let second = remove_id(&q, "two.csv", "text/csv");
        for id in [remove_id(&p, "one.txt", "text/plain"), second.clone()] {
            let chip = w.find(SharedString::from(format!("composer-chip-{id}")));
            let remove = w.find(id);
            assert!(chip.visible() && remove.visible());
            for bounds in [chip.bounds(), remove.bounds()] {
                assert!(bounds.origin.y >= chips.origin.y);
                assert!(bounds.origin.y + bounds.size.height <= chips.origin.y + chips.size.height);
            }
        }
        assert!(chips.size.height <= px(144.));
        if width > 1300. {
            // Standard window retains its original one-row natural height.
            assert!(chips.size.height <= px(108.));
        }
        assert!(w.find("conversation-composer-frame").visible() && w.find("send").visible());
        let transcript = w.find("messages").bounds();
        assert!(transcript.size.height >= px(250.));
        // Remove the second chip directly while the first is still present.
        w.click(second, cx);
        let v = view.read(cx);
        assert!(v.dot_files.is_none());
        assert_eq!(v.picked_dot_files.as_ref().unwrap().paths, vec![p.clone()]);
        assert!(v.dot_files_input.read(cx).value().contains("one.txt"));
        assert!(!v.dot_files_input.read(cx).value().contains("two.csv"));
        assert_eq!(v.composer.read(cx).value().as_ref(), "literal caption");
        w.render_frame(cx);
        assert!(
            texts(w)
                .iter()
                .any(|t| t.visible() && t.text() == "1 attachment")
        );
        w.click(remove_id(&p, "one.txt", "text/plain"), cx);
        assert!(view.read(cx).picked_dot_files.is_none());
        assert!(view.read(cx).dot_files_input.read(cx).value().is_empty());
        w.render_frame(cx);
        assert!(w.try_find("composer-attachments").is_none());
        // Selected image uses the existing sanitized preview, without a second
        // chooser or new path grant. Composer route is local and explicit.
        // Credential-generation ABA invalidates a stale rendered target.
        view.update(cx, |v, cx| {
            let old_pin = v.composer_drop_pin(id, cx).unwrap();
            v.credentials.remove(id);
            v.credentials
                .set(id, "synthetic-composer-fixture-only".into())
                .unwrap();
            v.drop_composer_paths(
                id,
                &old_pin,
                &gpui_kit::ExternalPaths([photo.clone()].into_iter().collect()),
                w,
                cx,
            );
            assert!(v.picked_dot_files.is_none());
            cx.notify();
        });
        w.render_frame(cx);
        platform_composer_drop(w, cx, vec![photo.clone()]);
        assert_eq!(
            view.read(cx).picked_image().unwrap().paths,
            vec![photo.clone()]
        );
        assert!(view.read(cx).dot_image.is_none());
        w.render_frame(cx);
        assert!(w.find("composer-image-chip").visible());
        assert!(
            texts(w)
                .iter()
                .any(|t| t.visible() && t.text() == "photo.png")
        );
        assert_eq!(w.find("send").disabled(), Some(true));
        w.click("composer-attachment-review", cx);
        reveal(w, "dot-prepare-image", cx);
        w.click("dot-prepare-image", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(view.read(cx).dot_image.is_some());
        assert!(
            texts(w)
                .iter()
                .any(|t| t.visible() && t.text().starts_with("Reviewed locally · 3×2"))
        );
        assert_eq!(w.find("send").disabled(), Some(true));
        // A reviewed image without a caption is also unsent content.
        view.update(cx, |v, cx| {
            v.composer
                .update(cx, |input, cx| input.set_value("", w, cx))
        });
        w.render_frame(cx);
        w.click(SharedString::from(format!("account-{other}")), cx);
        assert!(view.read(cx).selection == Selection::Account(id));
        assert!(view.read(cx).dot_image.is_some());
        view.update(cx, |v, cx| {
            v.composer
                .update(cx, |input, cx| input.set_value("literal caption", w, cx))
        });
        w.render_frame(cx);
        w.click("composer-remove-image", cx);
        let v = view.read(cx);
        assert!(v.dot_image.is_none() && v.picked_image().is_none());
        assert_eq!(v.composer.read(cx).value().as_ref(), "literal caption");
        assert!(v.data.messages(id).is_empty() && v.busy.is_empty() && v.dot_files.is_none());
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
        // A file-only composer draft is still a draft. Pointer navigation
        // and new-group entry must not silently discard its local grant.
        view.update(cx, |v, cx| {
            v.composer
                .update(cx, |input, cx| input.set_value("", w, cx));
            cx.notify();
        });
        w.render_frame(cx);
        platform_composer_drop(w, cx, vec![p.clone()]);
        assert!(view.read(cx).composer.read(cx).value().is_empty());
        assert_eq!(
            view.read(cx).picked_dot_files.as_ref().unwrap().paths,
            vec![p.clone()]
        );
        w.render_frame(cx);
        w.click(SharedString::from(format!("account-{other}")), cx);
        assert!(view.read(cx).selection == Selection::Account(id));
        assert!(
            view.read(cx)
                .status
                .contains("discard selected attachments")
        );
        w.click("new-room", cx);
        assert!(!view.read(cx).room_creating);
        assert!(view.read(cx).data.rooms.is_empty());
        // A stale form callback must also fail before publishing ownership.
        view.update(cx, |v, cx| {
            v.room_members.insert(id);
            v.room_name
                .update(cx, |input, cx| input.set_value("Blocked group", w, cx));
            v.create_room(w, cx);
            assert!(v.data.require_direct_owner(id).is_ok());
            assert!(v.data.rooms.is_empty());
            v.room_members.clear();
            v.room_name
                .update(cx, |input, cx| input.set_value("", w, cx));
        });
        assert_eq!(
            view.read(cx).picked_dot_files.as_ref().unwrap().paths,
            vec![p.clone()]
        );
        assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
        w.render_frame(cx);
        assert!(w.find(remove_id(&p, "one.txt", "text/plain")).visible());
        w.click(remove_id(&p, "one.txt", "text/plain"), cx);
        assert!(!view.read(cx).attachment_draft_pending(cx));
        w.click(SharedString::from(format!("account-{other}")), cx);
        assert!(view.read(cx).selection == Selection::Account(other));
        assert!(view.read(cx).picked_dot_files.is_none());
        // The invalidation marker is deliberately retained until explicit
        // discard; it cannot disappear on a silent route change either.
        w.click(SharedString::from(format!("account-{id}")), cx);
        assert!(view.read(cx).selection == Selection::Account(id));
        w.render_frame(cx);
        platform_composer_drop(w, cx, vec![q.clone()]);
        view.update(cx, |v, cx| {
            v.invalidate_picker_grant(Some(id));
            cx.notify();
        });
        assert!(
            view.read(cx)
                .picked_dot_files
                .as_ref()
                .unwrap()
                .paths
                .is_empty()
        );
        w.render_frame(cx);
        w.click(SharedString::from(format!("account-{other}")), cx);
        assert!(view.read(cx).selection == Selection::Account(id));
        assert!(view.read(cx).picked_dot_files.is_some());
        w.render_frame(cx);
        w.click("composer-attachments-discard", cx);
        assert!(!view.read(cx).attachment_draft_pending(cx));
        w.click(SharedString::from(format!("account-{other}")), cx);
        assert!(view.read(cx).selection == Selection::Account(other));
        assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
        view.update(cx, |v, cx| {
            v.credentials.remove(id);
            cx.notify();
        });
    })
    .unwrap();
    println!(
        "Native composer attachment chips: selection/review/remove files+image, exact route, no upload {width}x{height}"
    );
}

// Exercise the actual native Textarea keyboard action, not a direct call to
// enqueue_unsent. Local-only store, no credentials or provider sends.
#[test]
fn native_composer_queue_shortcut_local_only() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_composer_queue_shortcut)
        .unwrap()
        .join()
        .unwrap();
}

fn exercise_composer_queue_shortcut() {
    use gpui_kit::{EntityInputHandler, Focusable as _};
    let dir = tempfile::tempdir().unwrap();
    let mut a = Account::new(
        "Queue fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    a.remote_profile = Some("queue-profile".into());
    a.remote_room = Some("queue-room".into());
    let id = a.id;
    let mut data = Snapshot::default();
    data.add_account(a.clone()).unwrap();
    let store = Store::new(dir.path().join("queue.json")).lock().unwrap();
    store.save(&data).unwrap();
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
        view.update(cx, |v, cx| {
            v.dot_pane = DotPane::Chat;
            v.inspector = false;
            v.composer
                .update(cx, |i, cx| i.set_value("queue me", w, cx));
            cx.notify();
        });
        w.render_frame(cx);
        view.read(cx)
            .composer
            .read(cx)
            .focus_handle(cx)
            .focus(w, cx);
        w.render_frame(cx);
        w.press("end", cx);
        w.press("enter", cx);
        w.press("shift-enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        let v = view.read(cx);
        assert_eq!(v.composer.read(cx).value().as_ref(), "queue me\n\n");
        assert!(v.data.dot_unsent.is_empty());
        // Pending attachment rows are preserved; shortcut cannot queue text
        // alone or invalidate the existing reviewed path.
        view.update(cx, |v, cx| {
            v.dot_files_input.update(cx, |i, cx| {
                i.set_value("/tmp/synthetic.txt | synthetic.txt | text/plain", w, cx)
            });
            cx.notify();
        });
        w.render_frame(cx);
        w.press("ctrl-enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        let v = view.read(cx);
        assert!(v.data.dot_unsent.is_empty());
        assert_eq!(v.composer.read(cx).value().as_ref(), "queue me\n\n");
        assert!(!v.dot_files_input.read(cx).value().is_empty());
        view.update(cx, |v, cx| {
            v.dot_files_input.update(cx, |i, cx| i.set_value("", w, cx));
            v.composer.update(cx, |i, cx| {
                i.replace_and_mark_text_in_range(None, "あ", Some(0..1), w, cx);
                assert!(i.is_composing());
            });
            cx.notify();
        });
        w.render_frame(cx);
        w.press("ctrl-enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        assert!(view.read(cx).data.dot_unsent.is_empty());
        view.update(cx, |v, cx| {
            v.composer.update(cx, |i, cx| {
                i.unmark_text(w, cx);
                i.set_value("exact local text", w, cx);
            });
            v.shortcut_focus.focus(w, cx);
            cx.notify();
        });
        w.render_frame(cx);
        // Focus elsewhere: no global shortcut acting on a hidden draft.
        w.press("ctrl-enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        assert!(view.read(cx).data.dot_unsent.is_empty());
        assert_eq!(
            view.read(cx).composer.read(cx).value().as_ref(),
            "exact local text"
        );
        view.read(cx)
            .composer
            .read(cx)
            .focus_handle(cx)
            .focus(w, cx);
        w.render_frame(cx);
        assert_ne!(w.find("queue-locally").disabled(), Some(true));
        w.press("ctrl-enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let v = view.read(cx);
        assert_eq!(v.data.dot_unsent.items().len(), 1);
        assert_eq!(v.data.dot_unsent.items()[0].target(), &a);
        assert_eq!(v.data.dot_unsent.items()[0].text(), "exact local text");
        assert!(v.composer.read(cx).value().is_empty());
        assert!(v.data.messages(id).is_empty() && v.busy.is_empty());
        assert!(v.status.contains("nothing sent"));
        let reloaded = v.store.load().unwrap();
        assert_eq!(reloaded.dot_unsent.items(), v.data.dot_unsent.items());
        // Repeated shortcut with empty draft cannot add an item.
        w.press("ctrl-enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, _, cx| {
        assert_eq!(view.read(cx).data.dot_unsent.items().len(), 1);
    })
    .unwrap();
    println!(
        "Native Ctrl+Enter local queue: exact persisted item; Enter edits, IME/focus/attachment blocked, no send"
    );
}

#[test]
fn native_composer_queue_same_turn_exact_key_time_draft() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            for (width, height) in [(1440., 900.), (1024., 768.)] {
                exercise_queue_same_turn(width, height);
            }
        })
        .unwrap()
        .join()
        .unwrap();
}
fn exercise_queue_same_turn(width: f32, height: f32) {
    use gpui_kit::Focusable as _;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("queue-race.json");
    let mut data = Snapshot::default();
    let mut ids = Vec::new();
    for suffix in ["a", "b"] {
        let mut account =
            Account::new(suffix, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        account.remote_profile = Some(format!("queue-race-profile-{suffix}"));
        account.remote_room = Some(format!("queue-race-room-{suffix}"));
        ids.push(account.id);
        data.add_account(account).unwrap();
    }
    let (a, b) = (ids[0], ids[1]);
    let store = Store::new(path.clone()).lock().unwrap();
    store.save(&data).unwrap();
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
                let v = cx.new(move |cx| View::new(store, data, w, cx));
                *capture.borrow_mut() = Some(v.clone());
                v
            },
        )
    });
    cx.run_until_parked();
    let handle = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = cell.borrow_mut().take().unwrap();
    let set = |text: &str, w: &mut gpui_kit::Window, cx: &mut gpui_kit::App| {
        view.update(cx, |v, cx| {
            v.composer.update(cx, |i, cx| {
                i.set_value(text.to_owned(), w, cx);
                let end = text.len();
                i.set_selections(vec![(end..end, false)], cx);
            });
            v.composer.read(cx).focus_handle(cx).focus(w, cx);
            cx.notify();
        });
    };
    let check = |v: &View, cx: &gpui_kit::App, expected: &[(conclave::Id, &str)], draft: &str| {
        let items = v.data.dot_unsent.items();
        assert_eq!(
            items
                .iter()
                .map(|item| (item.target().id, item.text()))
                .collect::<Vec<_>>(),
            expected
        );
        assert_eq!(v.store.load().unwrap().dot_unsent.items(), items);
        assert_eq!(v.composer.read(cx).value().as_ref(), draft);
        assert!(v.credentials.is_empty());
        assert!(v.busy.is_empty() && v.dot_live.is_none() && v.dot_watch.is_none());
        assert!(v.data.messages(a).is_empty() && v.data.messages(b).is_empty());
    };
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            v.navigate(Selection::Account(a), w, cx);
            v.dot_pane = DotPane::Chat;
            v.inspector = false;
            cx.notify();
        });
        set("original A draft", w, cx);
        w.render_frame(cx);
        assert_ne!(w.find("queue-locally").disabled(), Some(true));
        w.press("ctrl-enter", cx);
        // The typed key must persist the original draft synchronously,
        // without waiting for a later InputEvent or clearing a later edit.
        check(view.read(cx), cx, &[(a, "original A draft")], "");
        // Same App update, without parking effects between real key events.
        w.press("shift-enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        check(view.read(cx), cx, &[(a, "original A draft")], "\n");
        set("", w, cx);
        w.render_frame(cx);
        assert_eq!(w.find("queue-locally").disabled(), Some(true));
        w.press("ctrl-enter", cx); // empty at key time
        w.input("late A draft", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        check(
            view.read(cx),
            cx,
            &[(a, "original A draft")],
            "late A draft",
        );
        set("", w, cx);
        w.render_frame(cx);
        w.press("ctrl-enter", cx); // empty A, then a permitted normal navigation
        view.update(cx, |v, cx| {
            assert!(v.composer.read(cx).value().is_empty());
            v.navigate(Selection::Account(b), w, cx);
            assert!(v.selection == Selection::Account(b));
            v.dot_pane = DotPane::Chat;
            cx.notify();
        });
        set("late B draft", w, cx);
        w.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, _, cx| {
        check(
            view.read(cx),
            cx,
            &[(a, "original A draft")],
            "late B draft",
        );
    })
    .unwrap();
    // A blocked shortcut cannot become eligible when an attachment draft
    // disappears before the old subscriber would have run.
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            v.dot_files_input.update(cx, |i, cx| {
                i.set_value("/tmp/synthetic.txt | synthetic.txt | text/plain", w, cx)
            });
            cx.notify();
        });
        w.render_frame(cx);
        assert_eq!(w.find("queue-locally").disabled(), Some(true));
        w.press("ctrl-enter", cx);
        view.update(cx, |v, cx| {
            v.dot_files_input.update(cx, |i, cx| i.set_value("", w, cx));
            cx.notify();
        });
        set("later text after blocked key", w, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, _, cx| {
        check(
            view.read(cx),
            cx,
            &[(a, "original A draft")],
            "later text after blocked key",
        );
    })
    .unwrap();
}

#[test]
fn native_literal_slash_prompt_direct_and_group() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            for (width, height) in [(1440., 900.), (1024., 768.)] {
                exercise_literal_slash_prompt(width, height);
            }
        })
        .unwrap()
        .join()
        .unwrap();
}
fn exercise_literal_slash_prompt(width: f32, height: f32) {
    use conclave::prompts::PromptDraft;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("slash.json")).lock().unwrap();
    let mut data = Snapshot::default();
    let mut ids = Vec::new();
    for suffix in ["direct", "one", "two"] {
        let mut a = Account::new(suffix, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some(format!("slash-profile-{suffix}"));
        a.remote_room = Some(format!("slash-room-{suffix}"));
        ids.push(a.id);
        data.add_account(a).unwrap();
    }
    let direct = ids[0];
    let room = data
        .create_owned_room(
            "Slash group",
            vec![ids[1], ids[2]],
            conclave::RoomMode::Manual,
        )
        .unwrap();
    let literal = data
        .prompts
        .create(
            PromptDraft::new(
                "Review",
                "Check exact inputs",
                None,
                None,
                Some("review".into()),
            )
            .unwrap(),
            1,
        )
        .unwrap();
    let variable = data
        .prompts
        .create(
            PromptDraft::new(
                "Review variables",
                "Review {{clipboard}} / {{date}} {{cursor}} done",
                None,
                None,
                Some("review-fill".into()),
            )
            .unwrap(),
            1,
        )
        .unwrap();
    store.save(&data).unwrap();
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
                let v = cx.new(move |cx| View::new(store, data, w, cx));
                *capture.borrow_mut() = Some(v.clone());
                v
            },
        )
    });
    cx.run_until_parked();
    let handle = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = cell.borrow_mut().take().unwrap();
    let literal_id = SharedString::from(format!("composer-slash-{literal}"));
    let variable_id = SharedString::from(format!("composer-slash-{variable}"));
    let draft = "Прежде /review afterward";
    let cursor = "Прежде /re".len();
    let exact_text = "Прежде Check exact inputs afterward";
    let exact_caret = "Прежде Check exact inputs".len();
    for (round, (selection, button)) in [
        (Selection::Account(direct), format!("account-{direct}")),
        (Selection::Room(room), format!("room-{room}")),
    ]
    .into_iter()
    .enumerate()
    {
        let mut review_a = None;
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.click(SharedString::from(button.clone()), cx);
            view.update(cx, |v, cx| {
                assert!(v.selection == selection);
                v.inspector = false;
                v.composer.update(cx, |input, cx| {
                    input.set_value(draft, w, cx);
                    input.set_selections(vec![(cursor..cursor, false)], cx);
                    input.focus(w, cx);
                });
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.find("composer-slash-suggestions").visible());
            assert!(w.find(literal_id.clone()).visible());
            assert_ne!(w.find(variable_id.clone()).disabled(), Some(true));
            // Exact stale caret cannot write even if it invokes the old row.
            view.update(cx, |v, cx| {
                let pin = v.composer_slash_pin(cx).unwrap();
                let template = v.data.prompts.get(literal).unwrap().clone();
                // Stale callbacks cannot insert from Settings or over a
                // generic native modal, even if its source pin is unchanged.
                v.app_settings_open = true;
                v.select_slash_template(&pin, &template, w, cx);
                assert_eq!(v.composer.read(cx).value().as_ref(), draft);
                v.app_settings_open = false;
                {
                    use gpui_kit::component::WindowExt as _;
                    w.open_dialog(cx, |dialog, _, _| dialog.title("Synthetic local modal"));
                    assert!(w.has_active_dialog(cx));
                    v.select_slash_template(&pin, &template, w, cx);
                    assert_eq!(v.composer.read(cx).value().as_ref(), draft);
                    w.close_all_dialogs(cx);
                }
                let mut changed = template.clone();
                changed.draft.title.push('!');
                v.select_slash_template(&pin, &changed, w, cx);
                assert_eq!(v.composer.read(cx).value().as_ref(), draft);
                v.composer.update(cx, |input, cx| {
                    input.set_selections(vec![(0..0, false)], cx)
                });
                v.select_slash_template(&pin, &template, w, cx);
                assert_eq!(v.composer.read(cx).value().as_ref(), draft);
                v.composer.update(cx, |input, cx| {
                    input.set_selections(vec![(cursor..cursor, false)], cx)
                });
                cx.notify();
            });
            w.render_frame(cx);
            w.click("composer-slash-dismiss", cx);
            w.render_frame(cx);
            assert!(w.try_find("composer-slash-suggestions").is_none());
            assert_eq!(view.read(cx).composer.read(cx).value().as_ref(), draft);
            // Change the query text; the dismissal is local to the old token.
            view.update(cx, |v, cx| {
                v.composer.update(cx, |input, cx| {
                    input.set_value("Прежде /re afterward", w, cx);
                    input.set_selections(vec![(cursor..cursor, false)], cx);
                    input.focus(w, cx);
                });
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.find(literal_id.clone()).visible());
            w.click(literal_id.clone(), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let v = view.read(cx);
            assert_eq!(v.composer.read(cx).value().as_ref(), exact_text);
            assert_eq!(
                v.composer.read(cx).selections(),
                vec![(exact_caret..exact_caret, false)]
            );
            assert!(v.data.dot_unsent.is_empty() && v.busy.is_empty());
            assert!(v.data.messages(direct).is_empty());
            assert!(
                v.data
                    .rooms
                    .iter()
                    .find(|r| r.id == room)
                    .unwrap()
                    .messages
                    .is_empty()
            );
            assert_eq!(
                v.data.prompts.get(variable).unwrap().usage_count,
                round as u64
            );
            assert_eq!(v.store.load().unwrap().prompts, v.data.prompts);
            // Begin a real slash variable review with prefix/suffix still in
            // the composer. No field is inferred from clipboard/date/account.
            view.update(cx, |v, cx| {
                v.composer.update(cx, |input, cx| {
                    input.set_value("Прежде /review-fill afterward", w, cx);
                    let caret = "Прежде /review-fi".len();
                    input.set_selections(vec![(caret..caret, false)], cx);
                    input.focus(w, cx);
                });
                cx.notify();
            });
            w.render_frame(cx);
            w.click(variable_id.clone(), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let v = view.read(cx);
            let fill = v.prompt_fill.as_ref().unwrap();
            assert!(w.find("prompt-variable-form").visible());
            assert!(w.try_find("prompt-variable-confirm").is_none());
            assert_eq!(
                fill.fields
                    .iter()
                    .map(|(name, _)| name.as_str())
                    .collect::<Vec<_>>(),
                vec!["clipboard", "date"]
            );
            assert!(
                fill.fields
                    .iter()
                    .all(|(_, field)| field.read(cx).value().is_empty())
            );
            assert_eq!(
                v.composer.read(cx).value().as_ref(),
                "Прежде /review-fill afterward"
            );
            // Cancel preserves exact token, selection and no usage.
            w.click("prompt-variable-cancel", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let v = view.read(cx);
            assert!(v.prompt_fill.is_none() && v.workbench_tool.is_none());
            assert_eq!(
                v.composer.read(cx).value().as_ref(),
                "Прежде /review-fill afterward"
            );
            let caret = "Прежде /review-fi".len();
            assert_eq!(
                v.composer.read(cx).selections(),
                vec![(caret..caret, false)]
            );
            assert_eq!(
                v.data.prompts.get(variable).unwrap().usage_count,
                round as u64
            );
            view.update(cx, |v, cx| {
                v.composer.update(cx, |input, cx| {
                    let caret = "Прежде /review-f".len();
                    input.set_selections(vec![(caret..caret, false)], cx);
                    input.focus(w, cx);
                });
                cx.notify();
            });
            w.render_frame(cx);
            w.click(variable_id.clone(), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(view.read(cx).prompt_fill.is_some());
            w.click("prompt-variable-0", cx);
            w.input("manual {{date}}", cx);
            w.click("prompt-variable-1", cx);
            w.input("manual-date", cx);
            w.click("prompt-variable-review", cx);
            w.render_frame(cx);
            let v = view.read(cx);
            let fill = v.prompt_fill.as_ref().unwrap();
            let reviewed = fill
                .reviewed
                .as_ref()
                .unwrap_or_else(|| panic!("review blocked: {}", v.status));
            review_a = Some(reviewed.id);
            assert_eq!(
                reviewed.expanded.text,
                "Прежде Review manual {{date}} / manual-date  done afterward"
            );
            assert_eq!(
                reviewed.expanded.cursor,
                "Прежде Review manual {{date}} / manual-date ".len()
            );
            assert_eq!(
                v.composer.read(cx).value().as_ref(),
                "Прежде /review-fill afterward"
            );
            // Even a stale send/queue callback is local-only and cannot
            // send the literal slash token while a review is pending.
            view.update(cx, |v, cx| {
                match selection {
                    Selection::Account(id) => {
                        v.enqueue_unsent(id, w, cx);
                        v.send_account(id, w, cx);
                    }
                    Selection::Room(id) => v.send_room(id, w, cx),
                    _ => unreachable!(),
                }
                assert!(v.data.dot_unsent.is_empty() && v.busy.is_empty());
                assert_eq!(
                    v.composer.read(cx).value().as_ref(),
                    "Прежде /review-fill afterward"
                );
            });
            // Change a value after review; old preview remains visible but
            // cannot confirm before explicit fresh review.
            w.click("prompt-variable-1", cx);
            w.press("ctrl-a", cx);
            w.input("changed", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(w.find("prompt-variable-confirm").disabled(), Some(true));
            let review_a = review_a.unwrap();
            let before = std::fs::read(view.read(cx).store.path()).unwrap();
            let session = view.read(cx).prompt_fill.as_ref().unwrap().id;
            view.update(cx, |v, cx| {
                v.confirm_prompt_fill(session, review_a, w, cx);
                assert_eq!(
                    v.prompt_fill
                        .as_ref()
                        .unwrap()
                        .reviewed
                        .as_ref()
                        .unwrap()
                        .id,
                    review_a
                );
                assert_eq!(std::fs::read(v.store.path()).unwrap(), before);
            });
            w.click("prompt-variable-review", cx);
            let review_b = view
                .read(cx)
                .prompt_fill
                .as_ref()
                .unwrap()
                .reviewed
                .as_ref()
                .unwrap()
                .id;
            assert_ne!(review_a, review_b);
            view.update(cx, |v, cx| {
                v.confirm_prompt_fill(session, review_a, w, cx);
                assert_eq!(
                    v.prompt_fill
                        .as_ref()
                        .unwrap()
                        .reviewed
                        .as_ref()
                        .unwrap()
                        .id,
                    review_b
                );
                assert_eq!(std::fs::read(v.store.path()).unwrap(), before);
            });
            w.click("prompt-variable-1", cx);
            w.press("ctrl-a", cx);
            w.input("manual-date", cx);
            w.click("prompt-variable-review", cx);
            w.render_frame(cx);
            assert_ne!(w.find("prompt-variable-confirm").disabled(), Some(true));
            // Scope, dialog and session must still match. Stale nonce
            // cannot consume the current reviewed form.
            view.update(cx, |v, cx| {
                let old = conclave::Id::new_v4();
                let review = v
                    .prompt_fill
                    .as_ref()
                    .unwrap()
                    .reviewed
                    .as_ref()
                    .unwrap()
                    .id;
                assert_ne!(review, review_a);
                assert_ne!(review, review_b);
                v.confirm_prompt_fill(old, review, w, cx);
                assert!(v.prompt_fill.is_some());
                let session = v.prompt_fill.as_ref().unwrap().id;
                for stale in [old, review_a, review_b] {
                    v.confirm_prompt_fill(session, stale, w, cx);
                    assert_eq!(
                        v.prompt_fill
                            .as_ref()
                            .unwrap()
                            .reviewed
                            .as_ref()
                            .unwrap()
                            .id,
                        review
                    );
                    assert_eq!(std::fs::read(v.store.path()).unwrap(), before);
                }
                assert_eq!(
                    v.prompt_fill
                        .as_ref()
                        .unwrap()
                        .reviewed
                        .as_ref()
                        .unwrap()
                        .id,
                    review
                );
                let original_selection = v.composer.read(cx).selections();
                v.composer.update(cx, |input, cx| {
                    input.set_selections(vec![(0..0, false)], cx)
                });
                v.confirm_prompt_fill(session, review, w, cx);
                assert!(v.prompt_fill.is_some());
                v.composer
                    .update(cx, |input, cx| input.set_selections(original_selection, cx));
                let dialog = v.workbench_tool.take();
                v.confirm_prompt_fill(session, review, w, cx);
                assert!(v.prompt_fill.is_some());
                v.workbench_tool = dialog;
                assert_eq!(
                    v.composer.read(cx).value().as_ref(),
                    "Прежде /review-fill afterward"
                );
            });
            w.click("prompt-variable-confirm", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let v = view.read(cx);
            assert!(v.prompt_fill.is_none() && v.workbench_tool.is_none());
            assert_eq!(
                v.composer.read(cx).value().as_ref(),
                "Прежде Review manual {{date}} / manual-date  done afterward"
            );
            let caret = "Прежде Review manual {{date}} / manual-date ".len();
            assert_eq!(
                v.composer.read(cx).selections(),
                vec![(caret..caret, false)]
            );
            assert_eq!(
                v.data.prompts.get(variable).unwrap().usage_count,
                round as u64 + 1
            );
            assert!(
                v.data.dot_unsent.is_empty()
                    && v.busy.is_empty()
                    && v.data.messages(direct).is_empty()
            );
            assert!(
                v.data
                    .rooms
                    .iter()
                    .find(|r| r.id == room)
                    .unwrap()
                    .messages
                    .is_empty()
            );
            assert_eq!(v.store.load().unwrap().prompts, v.data.prompts);
            view.update(cx, |v, cx| {
                v.composer
                    .update(cx, |input, cx| input.set_value("", w, cx));
                cx.notify();
            });
            w.render_frame(cx);
        })
        .unwrap();
    }
    cx.update_window(handle, |_, _, cx| {
        assert_eq!(
            view.read(cx).data.prompts.get(literal).unwrap().usage_count,
            2
        )
    })
    .unwrap();
    println!(
        "Native literal + reviewed variable slash suggestions: exact direct/group caret replacement, cancel and stale blocked, no sends {width}x{height}"
    );
}

#[test]
fn native_mixed_picker_exact_local_prepare_remove_and_stale_draft() {
    std::thread::Builder::new()
        .name("mixed-picker-fixture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let dispatcher = gpui_kit::TestDispatcher::new(0);
            let mut cx = gpui_kit::TestAppContext::build(dispatcher, Some("mixed-picker-fixture"));
            exercise_mixed_picker(&mut cx);
            cx.run_until_parked();
            cx.quit();
            cx.run_until_parked();
        })
        .unwrap()
        .join()
        .unwrap();
}
fn exercise_mixed_picker(cx: &mut gpui_kit::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let photo = dir.path().join("chosen.jpeg");
    let doc = dir.path().join("chosen.txt");
    let mut data = Snapshot::default();
    let mut a = Account::new(
        "Mixed local fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    a.remote_profile = Some("profile-mixed-fixture".into());
    a.remote_room = Some("room-mixed-fixture".into());
    let id = a.id;
    data.add_account(a).unwrap();
    let store = Store::new(dir.path().join("mixed-workspace.json"))
        .lock()
        .unwrap();
    store.save(&data).unwrap();
    let baseline = std::fs::read(store.path()).unwrap();
    let cell = Rc::new(RefCell::new(None::<Entity<View>>));
    let capture = cell.clone();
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
    let handle = cx.update(|cx| cx.windows().last().copied()).unwrap();
    drop(opening);
    let view = cell.borrow_mut().take().unwrap();
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            v.navigate(Selection::Account(id), w, cx);
            assert!(v.open_inspector_pane(id, DotPane::Media, w, cx));
            v.inspector = true;
            // No observation is active and no provider fixture is contacted.
            assert!(v.dot_watch.is_none() && v.dot_live.is_none());
            // Every send attempt in this fixture, even a stale-action
            // regression, is inert before any transport.
            v.mixed_fixture_cancel_send = true;
            v.credentials
                .set(id, "synthetic-mixed-local-only".into())
                .unwrap();
            v.composer
                .update(cx, |i, cx| i.set_value("Exact mixed caption", w, cx));
            v.choose_dot_files(id, w, cx);
        });
    })
    .unwrap();
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && options.multiple && !options.directories);
        Some(vec![photo.clone(), doc.clone()])
    });
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("mixed-dialog").visible());
        assert_eq!(view.read(cx).mixed_fixture_rows().len(), 2);
        assert!(view.read(cx).mixed_fixture_receipts().is_empty());
        assert!(w.try_find("mixed-send-reviewed").is_none());
        assert!(!photo.exists() && !doc.exists());
        assert!(
            texts(w)
                .iter()
                .any(|t| t.text() == "chosen.png · image/png · PNG sanitizer required")
        );
        assert!(
            texts(w)
                .iter()
                .any(|t| t.text() == "chosen.txt · text/plain · declared MIME hint")
        );
        for path in [&photo, &doc] {
            let path = path.display().to_string();
            assert!(texts(w).iter().any(|t| t.text() == path));
        }
        assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
    })
    .unwrap();
    image::RgbImage::from_pixel(3, 2, image::Rgb([40, 50, 60]))
        .save(&photo)
        .unwrap();
    std::fs::write(&doc, b"Exact reviewed mixed bytes").unwrap();
    let expected =
        conclave::attachment::PreparedImage::decode(&std::fs::read(&photo).unwrap()).unwrap();
    cx.update_window(handle, |_, w, cx| {
        w.click("mixed-prepare", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let stale = cx
        .update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let receipts = view.read(cx).mixed_fixture_receipts();
            assert_eq!(receipts.len(), 2);
            assert_eq!(
                receipts[0].sanitized_image.as_ref(),
                Some(expected.receipt())
            );
            assert_eq!(receipts[0].name, "chosen.png");
            assert_eq!(receipts[1].name, "chosen.txt");
            assert!(receipts[1].sanitized_image.is_none());
            let hash = ring::digest::digest(&ring::digest::SHA256, b"Exact reviewed mixed bytes")
                .as_ref()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>();
            assert_eq!(receipts[1].sha256, hash);
            assert!(texts(w).iter().any(|t| t.text() == "Sanitized PNG · 3×2"));
            assert!(view.read(cx).data.messages(id).is_empty());
            assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
            std::fs::write(&doc, b"Replacement after prepare").unwrap();
            assert_eq!(view.read(cx).mixed_fixture_receipts(), receipts);
            let stale = view.read(cx).mixed_fixture_send_pin().unwrap();
            assert!(w.find("mixed-send-reviewed").visible());
            assert_ne!(w.find("mixed-send-reviewed").disabled(), Some(true));
            let journal = conclave::DotFileJournal::new(
                view.read(cx).data.account(id).unwrap(),
                "Exact mixed caption",
                &receipts,
            )
            .unwrap();
            let approval = format!("Approval SHA-256: {}", journal.approval_sha256);
            assert!(texts(w).iter().any(|t| t.text() == approval));
            let ids = view.read(cx).mixed_fixture_rows();
            w.click(SharedString::from(format!("mixed-remove-{}", ids[1])), cx);
            assert_eq!(view.read(cx).mixed_fixture_rows(), vec![ids[0]]);
            assert!(view.read(cx).mixed_fixture_receipts().is_empty());
            assert!(w.try_find("mixed-send-reviewed").is_none());
            view.update(cx, |v, cx| v.mixed_fixture_stale_send(&stale, w, cx));
            assert!(view.read(cx).data.messages(id).is_empty());
            assert!(texts(w).iter().any(|t| {
                t.text()
                    .contains("Explicitly Prepare remaining paths again")
            }));
            assert!(view.read(cx).mixed_attachment_worker.is_none());
            view.update(cx, |v, cx| {
                v.composer
                    .update(cx, |i, cx| i.set_value("Changed caption", w, cx))
            });
            w.render_frame(cx);
            assert!(view.read(cx).mixed_attachment_dialog.is_none());
            assert_eq!(
                view.read(cx).composer.read(cx).value().as_ref(),
                "Changed caption"
            );
            assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
            stale
        })
        .unwrap();
    // Fresh chooser and preparation are local; stale Send from prior dialog
    // cannot consume the replacement review. No provider is ever called.
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            v.composer
                .update(cx, |i, cx| i.set_value("Fresh exact caption", w, cx));
            // Explicit inert test boundary: worker emits deterministic
            // Cancelled preflight result without even constructing a client.
            v.mixed_fixture_cancel_send = true;
            v.choose_dot_files(id, w, cx);
        });
    })
    .unwrap();
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|_| Some(vec![photo.clone(), doc.clone()]));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.click("mixed-prepare", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let manifest = cx
        .update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let manifest = view.read(cx).mixed_fixture_receipts();
            assert_eq!(manifest.len(), 2);
            assert!(w.find("mixed-send-reviewed").visible());
            view.update(cx, |v, cx| v.mixed_fixture_stale_send(&stale, w, cx));
            assert!(view.read(cx).data.messages(id).is_empty());
            assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
            // Credential rotation invalidates even the exact current painted pin.
            let prior = view.read(cx).mixed_fixture_send_pin().unwrap();
            view.update(cx, |v, cx| {
                v.credentials
                    .set(id, "synthetic-mixed-rotated".into())
                    .unwrap();
                v.invalidate_picker_grant(Some(id));
                v.mixed_fixture_stale_send(&prior, w, cx);
            });
            w.render_frame(cx);
            assert!(view.read(cx).mixed_attachment_dialog.is_none());
            assert!(view.read(cx).data.messages(id).is_empty());
            assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
            manifest
        })
        .unwrap();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| v.choose_dot_files(id, w, cx))
    })
    .unwrap();
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|_| Some(vec![photo.clone(), doc.clone()]));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.click("mixed-prepare", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(view.read(cx).mixed_fixture_receipts(), manifest);
        assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
        // Actual pointer confirmation, not direct invocation. The fixture
        // worker can only return preflight Cancelled, never successful ACK.
        w.click("mixed-send-reviewed", cx);
        let v = view.read(cx);
        assert!(v.mixed_attachment_dialog.is_none());
        assert!(v.composer.read(cx).value().is_empty());
        assert_eq!(v.data.messages(id).len(), 1);
        let message = &v.data.messages(id)[0];
        assert_eq!(message.text, "Fresh exact caption");
        assert_eq!(message.dot_file_upload.as_ref().unwrap().files, manifest);
        assert!(message.remote_id.is_none());
        assert_ne!(std::fs::read(v.store.path()).unwrap(), baseline);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let v = view.read(cx);
        assert!(v.mixed_send_lease.is_none() && v.busy.is_empty());
        assert!(v.dot_watch.is_none() && v.dot_live.is_none());
        assert_eq!(v.data.messages(id).len(), 1);
        let message = &v.data.messages(id)[0];
        assert_eq!(message.delivery, conclave::Delivery::Unknown);
        assert!(message.remote_id.is_none());
        let diagnostic = message
            .dot_file_upload
            .as_ref()
            .unwrap()
            .last_failure
            .as_ref()
            .unwrap();
        assert_eq!(
            diagnostic.phase,
            conclave::dot_upload::FileSendPhase::Preflight
        );
        assert_eq!(
            diagnostic.cause,
            conclave::dot_upload::FileFailureCause::Cancelled
        );
        assert_eq!(diagnostic.confirmed_uploads, 0);
        assert!(!diagnostic.message_may_have_been_attempted());
        assert_eq!(v.store.load().unwrap().messages(id), v.data.messages(id));
    })
    .unwrap();
}

#[test]
fn native_eight_reviewed_attachment_chips_scroll_and_remove_last() {
    std::thread::Builder::new()
        .name("conclave-eight-chips".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            for (width, height) in [(1440., 900.), (1024., 768.)] {
                exercise_eight_attachment_chips(width, height);
            }
        })
        .unwrap()
        .join()
        .unwrap();
}

fn exercise_eight_attachment_chips(width: f32, height: f32) {
    let dir = tempfile::tempdir().unwrap();
    let long_name = "第八附件-очень-длинное-имя-東京-Ω-attachment.txt";
    let names = (1..=7)
        .map(|n| format!("attachment-{n:02}.txt"))
        .chain(std::iter::once(long_name.to_owned()))
        .collect::<Vec<_>>();
    let paths = names
        .iter()
        .map(|name| dir.path().join(name))
        .collect::<Vec<_>>();
    for (index, path) in paths.iter().enumerate() {
        std::fs::write(path, format!("synthetic file {index}\n")).unwrap();
    }
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut a = Account::new(
        "Attachment fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    a.remote_profile = Some("eight-chip-profile".into());
    a.remote_room = Some("eight-chip-room".into());
    let id = a.id;
    let mut data = Snapshot::default();
    data.add_account(a).unwrap();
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
                let v = cx.new(move |cx| View::new(store, data, w, cx));
                *capture.borrow_mut() = Some(v.clone());
                v
            },
        )
    });
    cx.run_until_parked();
    let handle = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = cell.borrow_mut().take().unwrap();
    let caption = "Retain this caption exactly.";
    let root = dir.path().display().to_string();
    let last = paths.last().unwrap();
    let raw =
        serde_json::to_vec(&(last.as_os_str().to_string_lossy(), long_name, "text/plain")).unwrap();
    let digest = ring::digest::digest(&ring::digest::SHA256, &raw);
    let hash: String = digest.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    let remove = SharedString::from(format!("composer-remove-file-{hash}"));
    let last_chip = SharedString::from(format!("composer-chip-{remove}"));
    let capture = |cx: &mut gpui_kit::HeadlessAppContext, state: &str| {
        if let Ok(root) = std::env::var("CONCLAVE_EIGHT_CHIPS_SCREENSHOTS") {
            let image = cx
                .capture_screenshot(handle)
                .expect("actual GPUI attachment frame");
            assert!(image.pixels().any(|p| p.0 != image.get_pixel(0, 0).0));
            let stem = format!(
                "{root}/eight-chips-{state}-{}x{}",
                width as u32, height as u32
            );
            image.save(format!("{stem}-native.png")).unwrap();
            image::imageops::resize(
                &image,
                width as u32,
                height as u32,
                image::imageops::FilterType::Lanczos3,
            )
            .save(format!("{stem}.png"))
            .unwrap();
        }
    };
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click(SharedString::from(format!("account-{id}")), cx);
        view.update(cx, |v, cx| {
            v.credentials
                .set(id, "synthetic-local-only".into())
                .unwrap();
            v.dot_pane = DotPane::Chat;
            v.inspector = false;
            v.composer.update(cx, |i, cx| i.set_value(caption, w, cx));
            v.workspace_root
                .update(cx, |i, cx| i.set_value(&root, w, cx));
            cx.notify();
        });
        w.render_frame(cx);
        platform_composer_drop(w, cx, paths.clone());
        assert_eq!(
            view.read(cx).picked_dot_files.as_ref().unwrap().paths,
            paths
        );
        assert!(view.read(cx).dot_files.is_none());
        w.render_frame(cx);
        w.click("composer-attachment-review", cx);
        w.render_frame(cx);
        assert!(w.find("dot-files-review").visible());
        assert_eq!(
            w.find("dot-file-metadata-toggle").label(),
            Some("Edit upload metadata")
        );
        assert!(w.try_find("dot-file-metadata-root").is_none());
        assert!(w.try_find("dot-file-metadata-rows").is_none());
        assert_eq!(view.read(cx).workspace_root.read(cx).value().as_ref(), root);
        for _ in 0..40 {
            let control = w.find("dot-files-review");
            let b = control.bounds();
            let area = w.find("workbench-scroll").bounds();
            if control.visible()
                && b.origin.y >= area.origin.y
                && b.origin.y + b.size.height <= area.origin.y + area.size.height
            {
                break;
            }
            let delta = if b.origin.y < area.origin.y {
                160.
            } else {
                -160.
            };
            w.scroll(
                "workbench-scroll",
                gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(delta))),
                cx,
            );
            w.render_frame(cx);
        }
        assert!(w.find("dot-files-review").visible());
        w.click("dot-files-review", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let old_rows = cx
        .update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let v = view.read(cx);
            let reviewed = v.dot_files.as_ref().unwrap();
            assert!(w.try_find("dot-file-metadata-root").is_none());
            assert!(w.try_find("dot-file-metadata-rows").is_none());
            assert_eq!(
                reviewed
                    .journal
                    .files
                    .iter()
                    .map(|row| row.name.as_str())
                    .collect::<Vec<_>>(),
                names.iter().map(String::as_str).collect::<Vec<_>>()
            );
            assert_eq!(v.composer.read(cx).value().as_ref(), caption);
            assert!(w.find("conversation-composer-frame").visible() && w.find("send").visible());
            assert_eq!(w.find("send").disabled(), Some(true));
            let area = w.find("composer-file-chips").bounds();
            assert!(area.size.height <= px(144.));
            let b = w.find(last_chip.clone()).bounds();
            assert!(
                b.origin.y + b.size.height > area.origin.y + area.size.height,
                "the actual last card should require scrolling"
            );
            assert!(w.find("messages").bounds().size.height >= px(250.));
            v.dot_files_input.read(cx).value().to_string()
        })
        .unwrap();
    capture(&mut cx, "before-scroll");
    cx.update_window(handle, |_, w, cx| {
        let mut fully_visible = false;
        for _ in 0..24 {
            w.render_frame(cx);
            let area = w.find("composer-file-chips").bounds();
            let chip = w.find(last_chip.clone());
            let button = w.find(remove.clone());
            if chip.visible()
                && button.visible()
                && [chip.bounds(), button.bounds()].iter().all(|b| {
                    b.origin.y >= area.origin.y
                        && b.origin.y + b.size.height <= area.origin.y + area.size.height
                        && b.origin.x >= area.origin.x
                        && b.origin.x + b.size.width <= area.origin.x + area.size.width
                })
            {
                fully_visible = true;
                break;
            }
            w.scroll(
                "composer-file-chips",
                gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-100.))),
                cx,
            );
        }
        assert!(
            fully_visible,
            "{width}x{height}: final reviewed chip is not fully reachable via scrolling"
        );
        assert!(w.find("conversation-composer-frame").visible() && w.find("send").visible());
        assert_ne!(w.find(remove.clone()).disabled(), Some(true));
        assert_eq!(
            w.find(remove.clone()).label(),
            Some(format!("Remove {long_name}").as_str())
        );
        assert_eq!(view.read(cx).composer.read(cx).value().as_ref(), caption);
    })
    .unwrap();
    capture(&mut cx, "last-visible");
    cx.update_window(handle, |_, w, cx| {
        w.click(remove.clone(), cx);
        w.render_frame(cx);
        let v = view.read(cx);
        assert_eq!(v.picked_dot_files.as_ref().unwrap().paths, paths[..7]);
        let expected = old_rows.lines().take(7).collect::<Vec<_>>().join("\n");
        assert_eq!(v.dot_files_input.read(cx).value().as_ref(), expected);
        assert!(v.dot_files.is_none() && v.busy.is_empty());
        assert_eq!(v.composer.read(cx).value().as_ref(), caption);
        assert!(w.try_find(last_chip.clone()).is_none());
        assert!(w.find("conversation-composer-frame").visible() && w.find("send").visible());
        assert_eq!(w.find("send").disabled(), Some(true));
        assert!(v.data.messages(id).is_empty());
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
    })
    .unwrap();
    capture(&mut cx, "last-removed");

    let reveal = |w: &mut gpui_kit::Window, element: &'static str, cx: &mut gpui_kit::App| {
        for _ in 0..40 {
            w.render_frame(cx);
            let target = w.find(element);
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
                gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(delta))),
                cx,
            );
        }
        panic!("Could not reveal {element}");
    };
    let edit_rows = |w: &mut gpui_kit::Window, rows: &str, cx: &mut gpui_kit::App| {
        reveal(w, "dot-file-metadata-rows", cx);
        w.click("dot-file-metadata-rows", cx);
        w.press("ctrl-a", cx);
        // Actual stock paste action, not one rendered frame per path byte.
        // The isolated headless clipboard contains only synthetic rows.
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(rows.into()));
        w.press("ctrl-v", cx);
        w.render_frame(cx);
        assert_eq!(
            view.read(cx).dot_files_input.read(cx).value().as_ref(),
            rows
        );
    };
    let remaining_rows = old_rows.lines().take(7).collect::<Vec<_>>().join("\n");
    let renamed = format!("{} | renamed-Ω.md | text/markdown", paths[0].display());
    let changed = std::iter::once(renamed.as_str())
        .chain(remaining_rows.lines().skip(1))
        .collect::<Vec<_>>()
        .join("\n");
    cx.update_window(handle, |_, w, cx| {
        reveal(w, "dot-files-review", cx);
        w.click("dot-files-review", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(view.read(cx).dot_files.is_some());
        reveal(w, "dot-file-metadata-toggle", cx);
        w.click("dot-file-metadata-toggle", cx);
        w.render_frame(cx);
        assert!(w.try_find("dot-file-metadata-root").is_none());
        edit_rows(w, &changed, cx);
        assert_eq!(w.find("dot-files-send").disabled(), Some(true));
        assert_eq!(
            view.read(cx).picked_dot_files.as_ref().unwrap().paths,
            paths[..7]
        );
        reveal(w, "dot-file-metadata-toggle", cx);
        w.click("dot-file-metadata-toggle", cx);
        w.render_frame(cx);
        assert!(w.try_find("dot-file-metadata-rows").is_none());
        assert_eq!(
            view.read(cx).dot_files_input.read(cx).value().as_ref(),
            changed
        );
        assert_eq!(view.read(cx).workspace_root.read(cx).value().as_ref(), root);
        reveal(w, "dot-files-review", cx);
        w.click("dot-files-review", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let tampered = format!(
        "{} | renamed-Ω.md | text/markdown",
        dir.path().join("never-granted.md").display()
    );
    let tampered = std::iter::once(tampered.as_str())
        .chain(changed.lines().skip(1))
        .collect::<Vec<_>>()
        .join("\n");
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let v = view.read(cx);
        let review = v.dot_files.as_ref().unwrap();
        assert_eq!(review.journal.files[0].name, "renamed-Ω.md");
        assert_eq!(review.journal.files[0].mime_type, "text/markdown");
        assert_eq!(review.journal.files.len(), 7);
        assert_eq!(v.picked_dot_files.as_ref().unwrap().paths, paths[..7]);
        assert_eq!(v.composer.read(cx).value().as_ref(), caption);
        // A malformed native row introduced while closed is forced visible.
        // Correcting it through actual typing must keep the editor mounted.
        view.update(cx, |v, cx| {
            v.dot_files_input
                .update(cx, |i, cx| i.set_value(&tampered, w, cx))
        });
        w.render_frame(cx);
        assert!(w.try_find("dot-file-metadata-rows").is_some());
        assert!(w.try_find("dot-file-metadata-root").is_none());
        assert_eq!(w.find("dot-file-metadata-toggle").disabled(), Some(true));
        reveal(w, "dot-files-review", cx);
        w.click("dot-files-review", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let v = view.read(cx);
        assert!(v.dot_files.is_none());
        assert!(v.status.contains("operation would violate workspace state"));
        assert_eq!(v.picked_dot_files.as_ref().unwrap().paths, paths[..7]);
        edit_rows(w, &changed, cx);
        assert!(
            w.try_find("dot-file-metadata-rows").is_some(),
            "correction must keep the editor open"
        );
        assert_ne!(w.find("dot-file-metadata-toggle").disabled(), Some(true));
        reveal(w, "dot-file-metadata-toggle", cx);
        w.click("dot-file-metadata-toggle", cx);
        w.render_frame(cx);
        assert!(w.try_find("dot-file-metadata-rows").is_none());
        view.update(cx, |v, cx| {
            v.invalidate_picker_grant(Some(id));
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.try_find("dot-file-metadata-rows").is_some());
        assert!(w.try_find("dot-file-metadata-root").is_none());
        assert_eq!(w.find("dot-files-review").disabled(), Some(true));
        reveal(w, "dot-files-discard", cx);
        w.click("dot-files-discard", cx);
        w.render_frame(cx);
        assert!(view.read(cx).picked_dot_files.is_none());
        assert!(view.read(cx).dot_files_input.read(cx).value().is_empty());
        assert_eq!(view.read(cx).workspace_root.read(cx).value().as_ref(), root);
        assert_eq!(
            w.find("dot-file-metadata-toggle").label(),
            Some("Advanced local input")
        );
        assert!(w.try_find("dot-file-metadata-root").is_none());
        reveal(w, "dot-file-metadata-toggle", cx);
        w.click("dot-file-metadata-toggle", cx);
        w.render_frame(cx);
        assert!(w.try_find("dot-file-metadata-root").is_some());
        assert!(w.try_find("dot-file-metadata-rows").is_some());
        edit_rows(
            w,
            &format!("{} | manual.txt | text/plain", paths[0].display()),
            cx,
        );
        assert_eq!(w.find("dot-file-metadata-toggle").disabled(), Some(true));
        reveal(w, "dot-files-review", cx);
        w.click("dot-files-review", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let v = view.read(cx);
        assert!(v.picked_dot_files.is_none());
        assert_eq!(
            v.dot_files.as_ref().unwrap().journal.files[0].name,
            "manual.txt"
        );
        assert_eq!(v.composer.read(cx).value().as_ref(), caption);
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
        reveal(w, "dot-files-discard", cx);
        w.click("dot-files-discard", cx);
        w.render_frame(cx);
        assert!(view.read(cx).dot_files.is_none());
        assert_eq!(view.read(cx).workspace_root.read(cx).value().as_ref(), root);
    })
    .unwrap();
    println!(
        "Eight reviewed chips {width}x{height}: actual last card scrolled/reached/removed, retained seven exact grants and caption, old review invalidated."
    );
}

#[test]
fn native_received_download_section_keeps_upload_first_and_hides_empty_downloads() {
    std::thread::Builder::new()
        .name("conclave-received-download-composition".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            for (width, height) in [(1440., 900.), (1024., 768.)] {
                exercise_received_download_section(width, height);
            }
        })
        .unwrap()
        .join()
        .unwrap();
}

fn exercise_received_download_section(width: f32, height: f32) {
    use conclave::{Delivery, Message, Role, dot::RemoteAttachment};
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut account = Account::new(
        "Received attachment fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    account.remote_profile = Some("received-fixture-profile".into());
    account.remote_room = Some("received-fixture-room".into());
    let id = account.id;
    let mut data = Snapshot::default();
    data.add_account(account.clone()).unwrap();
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
                let v = cx.new(move |cx| View::new(store, data, w, cx));
                *capture.borrow_mut() = Some(v.clone());
                v
            },
        )
    });
    cx.run_until_parked();
    let window = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = cell.borrow_mut().take().unwrap();
    let row = |remote: &str, file: Option<&str>, part: &str| {
        let mut message = Message::new(
            Role::Assistant,
            "Synthetic observed attachment".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        message.remote_id = Some(remote.into());
        message.dot_attachments = vec![RemoteAttachment {
            attachment_id: Some(part.into()),
            file_id: file.map(str::to_owned),
            name: Some("fixture.txt".into()),
            mime_type: Some("text/plain".into()),
        }];
        message
    };
    let part = row("received-part", None, "fixture-part");
    let part_action = SharedString::from(format!("history-part-save-{}-fixture-part", part.id));
    let mut known = row("received-known", Some("file_fixture"), "known-part");
    known.dot_attachments.push(RemoteAttachment {
        attachment_id: Some("opaque-part".into()),
        file_id: Some("CalpicoFile_fixture".into()),
        name: Some("opaque.txt".into()),
        mime_type: Some("text/plain".into()),
    });
    known.dot_attachments.push(RemoteAttachment {
        attachment_id: Some("extra-part".into()),
        file_id: None,
        name: Some("mixed-part.txt".into()),
        mime_type: Some("text/plain".into()),
    });
    let extra_part = SharedString::from(format!("history-part-save-{}-extra-part", known.id));
    let opaque_history = SharedString::from(format!(
        "history-file-save-{}-CalpicoFile_fixture",
        known.id
    ));
    let known_alternative =
        SharedString::from(format!("dot-account-file-{}-file_fixture", known.id));
    let known_history = SharedString::from(format!("history-file-save-{}-file_fixture", known.id));
    let output = dir.path().join("unused-output.txt");
    cx.update_window(window, |_, w, app| {
        view.update(app, |v, cx| {
            v.navigate(Selection::Account(id), w, cx);
            assert!(v.open_inspector_pane(id, DotPane::Media, w, cx));
            v.inspector = true;
            cx.notify();
        });
        w.render_frame(app);
        assert!(w.find("dot-files-choose").visible());
        assert!(w.find("dot-files-review").visible());
        assert!(w.try_find("dot-received-download-heading").is_none());
        assert!(w.try_find("dot-received-download-path").is_none());
        assert!(w.try_find("dot-download-0").is_none());
        // Part-only rows must keep the whole received section available even
        // without credentials, an output path or a known-file ID.
        view.update(app, |v, cx| {
            v.data.append(id, part).unwrap();
            cx.notify();
        });
        w.render_frame(app);
        assert!(w.try_find(part_action.clone()).is_some());
        assert_eq!(w.find(part_action.clone()).disabled(), Some(true));
        assert!(w.try_find("dot-download-0").is_none());
        assert!(
            w.find("dot-received-download-heading").bounds().origin.y
                > w.find("dot-prepare-image").bounds().origin.y
        );
        assert!(w.try_find("dot-received-download-path").is_none());
        // A mixed receive projection must paint both independently ordered
        // lists together, even without a credential (no route admission).
        view.update(app, |v, cx| {
            v.data.append(id, known).unwrap();
            cx.notify();
        });
        w.render_frame(app);
        assert_eq!(
            w.find("dot-download-0").label(),
            Some("Save room attachment fixture.txt (file_fixture)")
        );
        assert_eq!(
            w.find("dot-download-1").label(),
            Some("Save room attachment opaque.txt (CalpicoFile_fixture)")
        );
        assert!(w.try_find("dot-download-2").is_none());
        assert!(w.try_find(known_alternative.clone()).is_some());
        assert!(w.try_find(known_history.clone()).is_some());
        assert!(w.try_find(opaque_history.clone()).is_some());
        assert!(
            w.find(extra_part.clone()).bounds().origin.y
                < w.find(part_action.clone()).bounds().origin.y
        );
        assert_eq!(w.find(extra_part.clone()).disabled(), Some(true));
        assert_eq!(w.find(part_action.clone()).disabled(), Some(true));
        // Tombstoning the older part must not remove any newer known or part
        // controls from the independent receive projection.
        view.update(app, |v, cx| {
            v.data
                .merge_dot_page(
                    id,
                    conclave::dot::tombstone_page_for_desktop_fixture(&account, "received-part")
                        .unwrap(),
                )
                .unwrap();
            cx.notify();
        });
        w.render_frame(app);
        assert!(w.try_find(part_action).is_none());
        assert!(w.try_find("dot-download-0").is_some());
        assert!(w.try_find(known_alternative).is_some());
        assert!(w.try_find(known_history).is_some());
        assert!(w.try_find(opaque_history).is_some());
        assert!(w.try_find(extra_part).is_some());
        crate::reveal_inspector_section(w, "dot-download-0", app);
        assert!(w.find("dot-download-0").visible());
        // Removing the final received row hides the empty download section
        // without hiding upload controls or exposing a raw field.
        view.update(app, |v, cx| {
            v.data
                .merge_dot_page(
                    id,
                    conclave::dot::tombstone_page_for_desktop_fixture(&account, "received-known")
                        .unwrap(),
                )
                .unwrap();
            cx.notify();
        });
        w.render_frame(app);
        assert!(w.try_find("dot-received-download-heading").is_none());
        assert!(w.try_find("dot-received-download-path").is_none());
        assert!(w.try_find("dot-download-0").is_none());
        assert!(w.try_find("dot-files-choose").is_some());
        let v = view.read(app);
        assert!(v.busy.is_empty());
        assert!(v.dot_watch.is_none() && v.dot_live.is_none());
        assert!(!output.exists());
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
    })
    .unwrap();
}
