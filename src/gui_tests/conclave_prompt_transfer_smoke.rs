//! Native PromptLibrary JSON transfer review. Synthetic files only, no network.
use super::{PromptTransferKind, PromptTransferReview, View};
use conclave::{Snapshot, Store, prompts::PromptDraft};
use gpui_kit::{
    AppContext as _, Bounds, Entity, ScrollDelta, WindowBounds, WindowOptions, point, px, size,
    test::TestWindowExt,
};
use std::{cell::RefCell, path::Path, rc::Rc, sync::Arc};

#[test]
fn prompt_transfer_native_standard() {
    run(1440., 900., "CONCLAVE_PROMPT_TRANSFER_STANDARD");
}
#[test]
fn prompt_transfer_native_compact() {
    run(1024., 768., "CONCLAVE_PROMPT_TRANSFER_COMPACT");
}

#[test]
fn prompt_transfer_native_system_chooser_and_exact_review() {
    std::thread::Builder::new()
        .name("prompt-system-chooser-fixture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let dispatcher = gpui_kit::TestDispatcher::new(0);
            let mut cx = gpui_kit::TestAppContext::build(dispatcher, Some("prompt-system-chooser"));
            exercise_chooser(&mut cx);
            cx.run_until_parked();
            cx.quit();
            cx.run_until_parked();
        })
        .unwrap()
        .join()
        .unwrap();
}
fn exercise_chooser(cx: &mut gpui_kit::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("incoming-東京.json");
    let other = dir.path().join("other.json");
    let output = dir.path().join("output-Ω.json");
    let stale = dir.path().join("stale.json");
    let existing = dir.path().join("existing.json");
    let workspace = dir.path().join("workspace.json");
    let store = Store::new(workspace.clone()).lock().unwrap();
    let data = Snapshot::default();
    store.save(&data).unwrap();
    let baseline = std::fs::read(&workspace).unwrap();
    std::fs::write(&existing, b"keep existing").unwrap();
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
    let click = |cx: &mut gpui_kit::TestAppContext, id| {
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            reveal(w, id, cx);
            w.click(id, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("sidebar-prompts-open", cx);
    })
    .unwrap();
    cx.run_until_parked();
    click(cx, "prompt-import-json");
    let choose = |cx: &mut gpui_kit::TestAppContext| {
        click(cx, "prompt-transfer-choose");
        cx.update(|app| {
            let t = view.read(app).prompt_transfer.as_ref().unwrap();
            assert!(t.chooser.is_some() && t.reviewed.is_none());
        });
    };
    let open_answer = |cx: &mut gpui_kit::TestAppContext, selected| {
        cx.simulate_path_prompt_response(|options| {
            assert!(options.files && !options.directories && !options.multiple);
            selected
        });
        cx.run_until_parked();
    };
    let save_answer = |cx: &mut gpui_kit::TestAppContext, selected| {
        assert!(cx.did_prompt_for_new_path());
        cx.simulate_new_path_selection(|_| selected);
        cx.run_until_parked();
    };
    choose(cx);
    open_answer(cx, None);
    cx.update(|app| {
        let t = view.read(app).prompt_transfer.as_ref().unwrap();
        assert!(t.feedback.as_ref().unwrap().0.contains("cancelled"));
        assert!(t.path_value.is_empty());
    });
    choose(cx);
    // The test platform itself rejects multiple selection for a single-file
    // Open prompt. Exercise the defensive application completion branch
    // explicitly and retire its pending simulated response normally.
    cx.update_window(handle, |_, w, app| {
        view.update(app, |v, cx| {
            let pin = v.prompt_transfer.as_ref().unwrap().chooser.clone().unwrap();
            v.prompt_transfer_finish_chooser(
                &pin,
                Err(super::PromptChooserFailure::SelectionCount),
                w,
                cx,
            );
            let t = v.prompt_transfer.as_ref().unwrap();
            assert!(t.feedback.as_ref().unwrap().0.contains("exactly one"));
            assert!(t.path_value.is_empty());
        });
    })
    .unwrap();
    open_answer(cx, None);
    // The test platform cannot synthesize a platform error; use the exact
    // completion seam and drain the actual still-pending platform response.
    choose(cx);
    cx.update_window(handle, |_, w, app| {
        view.update(app, |v, cx| {
            let pin = v.prompt_transfer.as_ref().unwrap().chooser.clone().unwrap();
            v.prompt_transfer_finish_chooser(
                &pin,
                Err(super::PromptChooserFailure::Unavailable),
                w,
                cx,
            );
            assert!(
                v.prompt_transfer
                    .as_ref()
                    .unwrap()
                    .feedback
                    .as_ref()
                    .unwrap()
                    .0
                    .contains("FileChooser support")
            );
        });
    })
    .unwrap();
    open_answer(cx, Some(vec![stale.clone()]));
    cx.update(|app| {
        assert!(
            view.read(app)
                .prompt_transfer
                .as_ref()
                .unwrap()
                .path_value
                .is_empty()
        )
    });
    // Choose a nonexistent synthetic source: selection must not attempt
    // review/read. Only the later explicit Review can read the created file.
    choose(cx);
    assert!(!source.exists());
    open_answer(cx, Some(vec![source.clone()]));
    cx.update(|app| {
        let t = view.read(app).prompt_transfer.as_ref().unwrap();
        assert!(t.reviewed.is_none() && t.chooser.is_none());
        assert_eq!(t.path_value, source.to_str().unwrap());
        assert!(t.feedback.as_ref().unwrap().0.contains("Path selected"));
    });
    assert_eq!(std::fs::read(&workspace).unwrap(), baseline);
    let json = |id: &str, title: &str| {
        serde_json::to_vec(&serde_json::json!({
            "version":1,"templates":[{"id":id,"title":title,"body":"Literal local template"}]
        }))
        .unwrap()
    };
    std::fs::write(&source, json("source-one", "Import one")).unwrap();
    std::fs::write(&other, json("source-two", "Import two")).unwrap();
    click(cx, "prompt-transfer-review");
    let (old, approval) = cx.update(|app| {
        let v = view.read(app);
        (
            v.prompt_transfer_pin(app).unwrap(),
            v.prompt_transfer
                .as_ref()
                .unwrap()
                .reviewed
                .as_ref()
                .unwrap()
                .1
                .approval()
                .to_owned(),
        )
    });
    choose(cx);
    cx.update_window(handle, |_, w, app| {
        set_path(&view, &other, w, app);
    })
    .unwrap();
    cx.run_until_parked();
    open_answer(cx, Some(vec![stale.clone()]));
    cx.update(|app| {
        assert_eq!(
            view.read(app).prompt_transfer.as_ref().unwrap().path_value,
            other.to_str().unwrap()
        )
    });
    click(cx, "prompt-transfer-review");
    cx.update_window(handle, |_, w, app| {
        view.update(app, |v, cx| {
            let current = v.prompt_transfer_pin(cx).unwrap();
            let exact = v
                .prompt_transfer
                .as_ref()
                .unwrap()
                .reviewed
                .as_ref()
                .unwrap()
                .1
                .approval()
                .to_owned();
            v.prompt_transfer_prepare(&old, cx);
            v.prompt_transfer_confirm(&old, &approval, cx);
            v.prompt_transfer_confirm(&current, &approval, cx);
            v.prompt_transfer_cancel(&old, w, cx);
            assert_eq!(
                v.prompt_transfer
                    .as_ref()
                    .unwrap()
                    .reviewed
                    .as_ref()
                    .unwrap()
                    .1
                    .approval(),
                exact
            );
            assert!(v.data.prompts.search("").unwrap().is_empty());
        });
    })
    .unwrap();
    assert_eq!(std::fs::read(&workspace).unwrap(), baseline);
    click(cx, "prompt-transfer-confirm");
    cx.update(|app| {
        let templates = view.read(app).data.prompts.search("").unwrap();
        assert_eq!(templates.len(), 1);
        assert_eq!(templates[0].draft.title, "Import two");
    });
    let after_import = std::fs::read(&workspace).unwrap();
    assert_ne!(after_import, baseline);
    // Old Open callback must not populate the new Export transfer.
    choose(cx);
    click(cx, "prompt-transfer-back");
    click(cx, "prompt-export-json");
    open_answer(cx, Some(vec![stale.clone()]));
    cx.update(|app| {
        assert!(
            view.read(app)
                .prompt_transfer
                .as_ref()
                .unwrap()
                .path_value
                .is_empty()
        )
    });
    choose(cx);
    save_answer(cx, Some(existing.clone()));
    click(cx, "prompt-transfer-review");
    cx.update(|app| {
        assert!(
            view.read(app)
                .prompt_transfer
                .as_ref()
                .unwrap()
                .reviewed
                .is_none()
        )
    });
    assert_eq!(std::fs::read(&existing).unwrap(), b"keep existing");
    choose(cx);
    save_answer(cx, Some(output.clone()));
    assert!(!output.exists());
    click(cx, "prompt-transfer-review");
    let (old, approval) = cx.update(|app| {
        let v = view.read(app);
        (
            v.prompt_transfer_pin(app).unwrap(),
            v.prompt_transfer
                .as_ref()
                .unwrap()
                .reviewed
                .as_ref()
                .unwrap()
                .1
                .approval()
                .to_owned(),
        )
    });
    // Close and reopen same library/transfer mode; old callback and old
    // approval must not affect the replacement review.
    choose(cx);
    cx.update_window(handle, |_, w, cx| w.press("escape", cx))
        .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("sidebar-prompts-open", cx);
    })
    .unwrap();
    cx.run_until_parked();
    click(cx, "prompt-export-json");
    save_answer(cx, Some(stale.clone()));
    cx.update(|app| {
        assert!(
            view.read(app)
                .prompt_transfer
                .as_ref()
                .unwrap()
                .path_value
                .is_empty()
        )
    });
    choose(cx);
    save_answer(cx, Some(output.clone()));
    click(cx, "prompt-transfer-review");
    cx.update_window(handle, |_, w, app| {
        view.update(app, |v, cx| {
            v.prompt_transfer_confirm(&old, &approval, cx);
            v.prompt_transfer_cancel(&old, w, cx);
            assert!(v.prompt_transfer.as_ref().unwrap().reviewed.is_some());
        });
    })
    .unwrap();
    assert!(!output.exists() && !stale.exists());
    click(cx, "prompt-transfer-confirm");
    let document: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&output).unwrap()).unwrap();
    assert_eq!(document["version"], 1);
    assert_eq!(document["templates"].as_array().unwrap().len(), 1);
    assert_eq!(document["templates"][0]["title"], "Import two");
    use std::os::unix::fs::PermissionsExt as _;
    assert_eq!(
        std::fs::metadata(&output).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(std::fs::read(&existing).unwrap(), b"keep existing");
    assert_eq!(std::fs::read(&workspace).unwrap(), after_import);
}

fn run(width: f32, height: f32, screenshot: &'static str) {
    std::thread::Builder::new()
        .name("prompt-json-transfer-fixture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || exercise(width, height, screenshot))
        .unwrap()
        .join()
        .unwrap();
}
fn reveal(w: &mut gpui_kit::Window, id: &'static str, cx: &mut gpui_kit::App) {
    for _ in 0..20 {
        if let Some(e) = w.try_find(id) {
            let b = e.bounds();
            let pane = w.find("workbench-tool-dialog").bounds();
            if e.visible()
                && b.origin.y >= pane.origin.y
                && b.origin.y + b.size.height <= pane.origin.y + pane.size.height
            {
                return;
            }
            let delta = if b.origin.y < pane.origin.y {
                150.
            } else {
                -150.
            };
            w.scroll(
                "workbench-tool-dialog",
                ScrollDelta::Pixels(point(px(0.), px(delta))),
                cx,
            );
        } else {
            w.scroll(
                "workbench-tool-dialog",
                ScrollDelta::Pixels(point(px(0.), px(-120.))),
                cx,
            );
        }
        w.render_frame(cx);
    }
    panic!("could not reveal {id}");
}
fn set_path(view: &Entity<View>, path: &Path, w: &mut gpui_kit::Window, cx: &mut gpui_kit::App) {
    view.update(cx, |v, cx| {
        v.prompt_transfer_path
            .update(cx, |i, cx| i.set_value(path.to_str().unwrap(), w, cx))
    });
    w.render_frame(cx);
}
fn exercise(width: f32, height: f32, screenshot: &str) {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("incoming.json");
    let target = dir.path().join("output.json");
    let other = dir.path().join("different.json");
    let race = dir.path().join("race.json");
    let cancel = dir.path().join("cancel.json");
    let bytes=serde_json::to_vec(&serde_json::json!({"version":1,"templates":[
        {"id":"source-one","title":"Imported one","body":"Literal {{clipboard}} and {{bot}}","trigger":"one","category":"Review","description":"Synthetic only"},
        {"id":"source-two","title":"Imported two","body":"Second literal body","trigger":"two"}
    ]})).unwrap();
    std::fs::write(&source, &bytes).unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let original = data
        .prompts
        .create(
            PromptDraft::new(
                "Existing",
                "Existing body",
                None,
                None,
                Some("existing".into()),
            )
            .unwrap(),
            1,
        )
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
        view.update(cx, |v, cx| {
            v.composer
                .update(cx, |i, cx| i.set_value("Untouched local draft", w, cx))
        });
        w.click("sidebar-prompts-open", cx);
        w.render_frame(cx);
        reveal(w, "prompt-import-json", cx);
        w.click("prompt-import-json", cx);
        w.render_frame(cx);
        assert!(w.try_find("prompt-library-list").is_none());
        assert!(w.find("prompt-transfer-panel").visible());
        let path = w.find("prompt-transfer-path");
        assert_eq!(
            path.author_id(),
            Some("conclave.prompt-library.transfer-path")
        );
        assert_eq!(path.label(), Some("Source file (absolute .json path)"));
        reveal(w, "prompt-transfer-path", cx);
        w.click("prompt-transfer-path", cx);
        w.input(source.to_str().unwrap(), cx);
        w.press("tab", cx);
        w.render_frame(cx);
        assert_eq!(w.find("prompt-transfer-review").focused(), Some(true));
        w.press("space", cx);
        w.render_frame(cx);
        let transfer = view.read(cx).prompt_transfer.as_ref().unwrap();
        assert!(transfer.kind == PromptTransferKind::Import);
        let (_, PromptTransferReview::Import(review)) = transfer.reviewed.as_ref().unwrap() else {
            panic!("missing typed import review")
        };
        assert_eq!(review.summary().additions, 2);
        assert_eq!(review.summary().existing_count, 1);
        assert_eq!(review.drafts()[0].body, "Literal {{clipboard}} and {{bot}}");
        assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
        reveal(w, "prompt-transfer-next", cx);
        w.click("prompt-transfer-next", cx);
        w.render_frame(cx);
        assert_eq!(
            view.read(cx)
                .prompt_transfer
                .as_ref()
                .unwrap()
                .preview_index,
            1
        );
        reveal(w, "prompt-transfer-previous", cx);
        w.click("prompt-transfer-previous", cx);
        w.render_frame(cx);
        assert_eq!(
            view.read(cx)
                .prompt_transfer
                .as_ref()
                .unwrap()
                .preview_index,
            0
        );
        // Editing reviewed path invalidates approval before any confirm.
        set_path(&view, &other, w, cx);
        // Even before the observer effect runs, the exact path fence must
        // prevent activation of the stale confirm button.
        assert!(
            w.try_find("prompt-transfer-confirm")
                .is_none_or(|e| e.disabled() == Some(true))
        );
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(
            view.read(cx)
                .prompt_transfer
                .as_ref()
                .unwrap()
                .reviewed
                .is_none()
        );
        assert!(w.try_find("prompt-transfer-confirm").is_none());
        set_path(&view, &source, w, cx);
        reveal(w, "prompt-transfer-review", cx);
        w.click("prompt-transfer-review", cx);
        std::fs::write(&source, b"{}").unwrap();
        reveal(w, "prompt-transfer-confirm", cx);
        w.click("prompt-transfer-confirm", cx);
        assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
        assert!(
            view.read(cx)
                .prompt_transfer
                .as_ref()
                .unwrap()
                .reviewed
                .is_none()
        );
        assert!(
            view.read(cx)
                .prompt_transfer
                .as_ref()
                .unwrap()
                .feedback
                .as_ref()
                .unwrap()
                .1
        );
        std::fs::write(&source, &bytes).unwrap();
        reveal(w, "prompt-transfer-review", cx);
        w.click("prompt-transfer-review", cx);
        reveal(w, "prompt-transfer-summary", cx);
    })
    .unwrap();
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| w.render_frame(cx))
        .unwrap();
    let frame = cx
        .capture_screenshot(handle)
        .expect("actual prompt transfer frame");
    if let Some(path) = std::env::var_os(screenshot) {
        frame.save(path).unwrap();
    }
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        reveal(w, "prompt-transfer-confirm", cx);
        w.click("prompt-transfer-confirm", cx);
        assert_eq!(view.read(cx).data.prompts.search("").unwrap().len(), 3);
        assert_eq!(
            view.read(cx).store.load().unwrap().prompts,
            view.read(cx).data.prompts
        );
        assert!(w.try_find("prompt-transfer-confirm").is_none());
        // Duplicate source cannot silently overwrite.
        reveal(w, "prompt-transfer-review", cx);
        w.click("prompt-transfer-review", cx);
        assert!(
            view.read(cx)
                .prompt_transfer
                .as_ref()
                .unwrap()
                .reviewed
                .is_none()
        );
        assert!(
            view.read(cx)
                .prompt_transfer
                .as_ref()
                .unwrap()
                .feedback
                .as_ref()
                .unwrap()
                .1
        );
        reveal(w, "prompt-transfer-back", cx);
        w.click("prompt-transfer-back", cx);
        w.render_frame(cx);
        assert!(w.find("prompt-library-list").visible());
        view.update(cx, |v, cx| {
            v.prompt_query
                .update(cx, |i, cx| i.set_value("Existing", w, cx))
        });
        reveal(w, "prompt-export-json", cx);
        w.click("prompt-export-json", cx);
        w.render_frame(cx);
        set_path(&view, &target, w, cx);
        reveal(w, "prompt-transfer-review", cx);
        w.click("prompt-transfer-review", cx);
        let transfer = view.read(cx).prompt_transfer.as_ref().unwrap();
        let (_, PromptTransferReview::Export(review)) = transfer.reviewed.as_ref().unwrap() else {
            panic!("missing typed export review")
        };
        assert_eq!(review.summary().template_count, 3);
        assert!(!target.exists());
        // A changed local library invalidates reviewed bytes.
        view.update(cx, |v, cx| {
            v.data.prompts.pin(original, true, 2).unwrap();
            v.store.save(&v.data).unwrap();
            cx.notify();
        });
        reveal(w, "prompt-transfer-confirm", cx);
        w.click("prompt-transfer-confirm", cx);
        assert!(!target.exists());
        set_path(&view, &race, w, cx);
        reveal(w, "prompt-transfer-review", cx);
        w.click("prompt-transfer-review", cx);
        std::fs::write(&race, b"keep existing").unwrap();
        reveal(w, "prompt-transfer-confirm", cx);
        w.click("prompt-transfer-confirm", cx);
        assert_eq!(std::fs::read(&race).unwrap(), b"keep existing");
        set_path(&view, &target, w, cx);
        reveal(w, "prompt-transfer-review", cx);
        w.click("prompt-transfer-review", cx);
        assert!(!target.exists());
        reveal(w, "prompt-transfer-confirm", cx);
        w.click("prompt-transfer-confirm", cx);
        let exported = std::fs::read(&target).unwrap();
        let doc: serde_json::Value = serde_json::from_slice(&exported).unwrap();
        assert_eq!(doc["version"], 1);
        assert_eq!(doc["templates"].as_array().unwrap().len(), 3);
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(
            std::fs::metadata(&target).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(w.try_find("prompt-transfer-confirm").is_none());
        set_path(&view, &cancel, w, cx);
        reveal(w, "prompt-transfer-review", cx);
        w.click("prompt-transfer-review", cx);
        assert!(!cancel.exists());
        w.press("escape", cx);
        assert!(view.read(cx).prompt_transfer.is_none());
        assert!(
            view.read(cx)
                .prompt_transfer_path
                .read(cx)
                .value()
                .is_empty()
        );
        assert!(!cancel.exists());
        let v = view.read(cx);
        assert_eq!(
            v.composer.read(cx).value().as_ref(),
            "Untouched local draft"
        );
        assert!(v.credentials.is_empty() && v.busy.is_empty() && v.dot_live.is_none());
        assert!(v.data.accounts.is_empty());
    })
    .unwrap();
    println!(
        "Prompt transfer real WGPU {:?}: preview/literal body paging, path/source/library change, conflict, exclusive 0600 export, Escape, untouched local draft; no network",
        frame.dimensions()
    );
}
