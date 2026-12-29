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

#[test]
fn memory_draft_local_system_chooser_exact_review() {
    std::thread::Builder::new()
        .name("memory-local-system-chooser".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let dispatcher = gpui_kit::TestDispatcher::new(0);
            let mut cx =
                gpui_kit::TestAppContext::build(dispatcher, Some("memory-local-system-chooser"));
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
    let source = dir.path().join("memory-東京.md");
    let other_source = dir.path().join("memory-other.md");
    let destination = dir.path().join("draft-Ω.md");
    let other_destination = dir.path().join("other-draft.md");
    let stale = dir.path().join("stale.md");
    let existing = dir.path().join("existing.md");
    let mut data = Snapshot::default();
    let mut account =
        Account::new("Source Dot", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    account.remote_profile = Some("fixture-profile".into());
    account.remote_room = Some("fixture-room".into());
    let id = account.id;
    data.add_account(account).unwrap();
    let other = Account::new("Other Dot", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    let other_id = other.id;
    data.add_account(other).unwrap();
    let workspace = dir.path().join("workspace.json");
    let store = Store::new(workspace.clone()).lock().unwrap();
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
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click(SharedString::from(format!("account-{id}")), cx);
        navigate_goals(w, cx);
        assert!(!view.read(cx).credentials.contains(id));
    })
    .unwrap();
    cx.run_until_parked();
    let click = |cx: &mut gpui_kit::TestAppContext, id| {
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            reveal(w, id, cx);
            w.click(id, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    let choose_source = |cx: &mut gpui_kit::TestAppContext| {
        click(cx, "dot-memory-choose-source");
        cx.update(|app| {
            assert!(
                view.read(app)
                    .local_memory_editor
                    .fixture_pending()
                    .is_some()
            )
        });
    };
    let source_answer = |cx: &mut gpui_kit::TestAppContext, selected| {
        cx.simulate_path_prompt_response(|options| {
            assert!(options.files && !options.directories && !options.multiple);
            selected
        });
        cx.run_until_parked();
    };
    let choose_destination = |cx: &mut gpui_kit::TestAppContext| {
        click(cx, "dot-memory-choose-destination");
        assert!(cx.did_prompt_for_new_path());
    };
    let destination_answer = |cx: &mut gpui_kit::TestAppContext, selected| {
        cx.simulate_new_path_selection(|_| selected);
        cx.run_until_parked();
    };
    choose_source(cx);
    source_answer(cx, None);
    cx.update(|app| {
        assert!(
            view.read(app)
                .dot_memory_edit_feedback
                .as_ref()
                .unwrap()
                .0
                .contains("cancelled")
        )
    });
    // Test platform rejects invalid multi-selection and lacks error injection;
    // exercise exact completion branches and drain each real simulated prompt.
    for (failure, label) in [
        (
            super::memory_local_chooser::Failure::SelectionCount,
            "exactly one",
        ),
        (
            super::memory_local_chooser::Failure::Unavailable,
            "FileChooser support",
        ),
    ] {
        choose_source(cx);
        cx.update_window(handle, |_, w, app| {
            view.update(app, |v, cx| {
                let pending = v.local_memory_editor.fixture_pending().unwrap();
                v.finish_local_memory_choice(&pending, Err(failure), w, cx);
                assert!(
                    v.dot_memory_edit_feedback
                        .as_ref()
                        .unwrap()
                        .0
                        .contains(label)
                );
                assert!(v.dot_memory_source_path.read(cx).value().is_empty());
            });
        })
        .unwrap();
        source_answer(cx, None);
    }
    // Exact account/pane navigation ABA retires the previous picker.
    choose_source(cx);
    cx.update_window(handle, |_, w, app| {
        w.click(SharedString::from(format!("account-{other_id}")), app);
        w.click(SharedString::from(format!("account-{id}")), app);
        navigate_goals(w, app);
    })
    .unwrap();
    cx.run_until_parked();
    source_answer(cx, Some(vec![stale.clone()]));
    cx.update(|app| {
        assert!(
            view.read(app)
                .dot_memory_source_path
                .read(app)
                .value()
                .is_empty()
        )
    });
    // A nonexistent source can be selected as literal path without a read.
    choose_source(cx);
    assert!(!source.exists());
    source_answer(cx, Some(vec![source.clone()]));
    cx.update(|app| {
        let v = view.read(app);
        assert_eq!(
            v.dot_memory_source_path.read(app).value().as_ref(),
            source.to_str().unwrap()
        );
        assert!(v.dot_memory_source_review.is_none() && v.dot_memory_draft_origin.is_none());
        assert!(v.dot_memory_edit_text.read(app).value().is_empty());
        assert!(
            v.dot_memory_edit_feedback
                .as_ref()
                .unwrap()
                .0
                .contains("Path selected")
        );
    });
    let original = local_fixture(id);
    std::fs::write(&source, &original).unwrap();
    std::fs::write(&other_source, &original).unwrap();
    click(cx, "dot-memory-review-source");
    let (old_source, old_approval) = cx.update(|app| {
        let v = view.read(app);
        (
            v.local_memory_action_pin(id, app).unwrap(),
            v.dot_memory_source_review
                .as_ref()
                .unwrap()
                .summary()
                .approval_sha256
                .clone(),
        )
    });
    choose_source(cx);
    cx.update_window(handle, |_, w, app| set_source(&view, &other_source, w, app))
        .unwrap();
    cx.run_until_parked();
    source_answer(cx, Some(vec![stale.clone()]));
    cx.update(|app| {
        assert_eq!(
            view.read(app)
                .dot_memory_source_path
                .read(app)
                .value()
                .as_ref(),
            other_source.to_str().unwrap()
        )
    });
    click(cx, "dot-memory-review-source");
    cx.update_window(handle, |_, w, app| {
        view.update(app, |v, cx| {
            let current = v.local_memory_action_pin(id, cx).unwrap();
            let exact = v
                .dot_memory_source_review
                .as_ref()
                .unwrap()
                .summary()
                .approval_sha256
                .clone();
            v.prepare_dot_memory_source(&old_source, w, cx);
            v.open_dot_memory_draft(&old_source, &old_approval, w, cx);
            v.open_dot_memory_draft(&current, &old_approval, w, cx);
            assert_eq!(
                v.dot_memory_source_review
                    .as_ref()
                    .unwrap()
                    .summary()
                    .approval_sha256,
                exact
            );
            assert!(
                v.dot_memory_draft_origin.is_none()
                    && v.dot_memory_edit_text.read(cx).value().is_empty()
            );
        });
    })
    .unwrap();
    click(cx, "dot-memory-open-draft");
    cx.update(|app| {
        assert_eq!(
            view.read(app)
                .dot_memory_edit_text
                .read(app)
                .value()
                .as_ref(),
            original
        )
    });
    choose_destination(cx);
    cx.update_window(handle, |_, w, app| {
        view.update(app, |v, cx| {
            v.dot_memory_edit_text
                .update(cx, |i, cx| i.set_value("Exact edited Ω", w, cx))
        });
    })
    .unwrap();
    cx.run_until_parked();
    destination_answer(cx, Some(stale.clone()));
    cx.update(|app| {
        assert!(
            view.read(app)
                .dot_memory_draft_path
                .read(app)
                .value()
                .is_empty()
        )
    });
    choose_destination(cx);
    destination_answer(cx, Some(existing.clone()));
    click(cx, "dot-memory-review-save");
    cx.update(|app| assert!(view.read(app).dot_memory_save_review.is_none()));
    assert_eq!(std::fs::read(&existing).unwrap(), b"keep existing");
    choose_destination(cx);
    destination_answer(cx, Some(other_destination.clone()));
    click(cx, "dot-memory-review-save");
    let (old_save, old_approval) = cx.update(|app| {
        let v = view.read(app);
        (
            v.local_memory_action_pin(id, app).unwrap(),
            v.dot_memory_save_review
                .as_ref()
                .unwrap()
                .summary()
                .approval_sha256
                .clone(),
        )
    });
    choose_destination(cx);
    destination_answer(cx, Some(destination.clone()));
    assert!(!destination.exists());
    click(cx, "dot-memory-review-save");
    cx.update_window(handle, |_, w, app| {
        view.update(app, |v, cx| {
            let current = v.local_memory_action_pin(id, cx).unwrap();
            let exact = v
                .dot_memory_save_review
                .as_ref()
                .unwrap()
                .summary()
                .approval_sha256
                .clone();
            v.prepare_dot_memory_draft_save(&old_save, w, cx);
            v.confirm_dot_memory_draft_save(&old_save, &old_approval, w, cx);
            v.confirm_dot_memory_draft_save(&current, &old_approval, w, cx);
            assert_eq!(
                v.dot_memory_save_review
                    .as_ref()
                    .unwrap()
                    .summary()
                    .approval_sha256,
                exact
            );
        });
    })
    .unwrap();
    assert!(!destination.exists() && !other_destination.exists() && !stale.exists());
    assert_eq!(std::fs::read(&workspace).unwrap(), baseline);
    click(cx, "dot-memory-confirm-save");
    let saved = std::fs::read_to_string(&destination).unwrap();
    assert!(saved.contains("Exact edited Ω") && saved.contains("not a server observation"));
    use std::os::unix::fs::PermissionsExt as _;
    assert_eq!(
        std::fs::metadata(&destination)
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    assert_eq!(std::fs::read(&existing).unwrap(), b"keep existing");
    assert_eq!(std::fs::read_to_string(&source).unwrap(), original);
    assert_eq!(std::fs::read_to_string(&other_source).unwrap(), original);
    assert_eq!(std::fs::read(&workspace).unwrap(), baseline);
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

#[test]
fn memory_sealed_draft_explicit_roundtrip_standard_and_compact() {
    for (width, height) in [(1440., 900.), (1024., 768.)] {
        std::thread::Builder::new()
            .name(format!("sealed-memory-{width}"))
            .stack_size(64 * 1024 * 1024)
            .spawn(move || exercise_sealed(width, height))
            .unwrap()
            .join()
            .unwrap();
    }
}

fn exercise_sealed(width: f32, height: f32) {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("observed.md");
    let rejected = dir.path().join("old-review.cdraft");
    let destination = dir.path().join("private.cdraft");
    let mut data = Snapshot::default();
    let mut account = Account::new(
        "Local synthetic Dot",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    account.remote_profile = Some("fixture-profile".into());
    account.remote_room = Some("fixture-room".into());
    let id = account.id;
    data.add_account(account).unwrap();
    let original = local_fixture(id);
    std::fs::write(&source, &original).unwrap();
    let edited = "Exact local sealed notes {{literal}}\nПриватный черновик";
    let password = "synthetic local passphrase only";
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

    // Exercise actual pointer input and commands, not the private core
    // seal/unlock methods. Only the local source fixture and synthetic
    // in-memory credential are supplied programmatically.
    let click = |w: &mut gpui_kit::Window, element: &'static str, cx: &mut gpui_kit::App| {
        w.render_frame(cx);
        reveal(w, element, cx);
        assert_ne!(w.find(element).disabled(), Some(true), "{element}");
        w.click(element, cx);
        w.render_frame(cx);
    };
    let fill =
        |w: &mut gpui_kit::Window, element: &'static str, value: &str, cx: &mut gpui_kit::App| {
            click(w, element, cx);
            w.press("ctrl-a", cx);
            w.input(value, cx);
            w.render_frame(cx);
        };
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click(SharedString::from(format!("account-{id}")), cx);
        navigate_goals(w, cx);
        assert!(view.read(cx).dot_pane == DotPane::Goals);
        view.update(cx, |v, cx| {
            // No real account, token, transport, watcher or network action.
            v.credentials
                .set(id, "synthetic-local-draft-fixture".into())
                .unwrap();
            cx.notify();
        });
        set_source(&view, &source, w, cx);
        click(w, "dot-memory-review-source", cx);
        click(w, "dot-memory-open-draft", cx);
        fill(w, "dot-memory-edit-text", edited, cx);
        assert_eq!(
            view.read(cx).dot_memory_edit_text.read(cx).value().as_ref(),
            edited
        );

        fill(w, "sealed-memory-path", rejected.to_str().unwrap(), cx);
        click(w, "sealed-memory-review", cx);
        assert!(w.find("sealed-memory-confirm").disabled() == Some(true));
        assert!(!rejected.exists());
        fill(w, "sealed-memory-path", destination.to_str().unwrap(), cx);
        // A painted authorization cannot silently migrate to a new path.
        assert!(
            w.try_find("sealed-memory-confirm")
                .is_none_or(|e| e.disabled() == Some(true))
        );
        assert!(!destination.exists() && !rejected.exists());
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(handle, |_, w, cx| {
        click(w, "sealed-memory-review", cx);
        assert!(!destination.exists());
        fill(w, "sealed-memory-passphrase", password, cx);
        click(w, "sealed-memory-confirm", cx);
    })
    .unwrap();
    // The headless executor runs the actual Argon2 + AEAD task and its exact
    // GPUI foreground callback. No external provider adapter is constructed.
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(
            destination.exists() && !rejected.exists(),
            "{}",
            view.read(cx).status
        );
        let ciphertext = std::fs::read(&destination).unwrap();
        assert_eq!(&ciphertext[..8], b"DPMEMV01");
        for secret in [
            edited,
            password,
            "synthetic-local-draft-fixture",
            "fixture-profile",
        ] {
            assert!(
                !ciphertext
                    .windows(secret.len())
                    .any(|b| b == secret.as_bytes())
            );
        }
        assert_eq!(
            std::fs::metadata(&destination)
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        assert_eq!(
            view.read(cx).dot_memory_edit_text.read(cx).value().as_ref(),
            edited
        );
        assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);

        click(w, "dot-memory-discard-draft", cx);
        let v = view.read(cx);
        assert!(v.dot_memory_draft_origin.is_none());
        assert!(v.dot_memory_edit_text.read(cx).value().is_empty());
        assert!(v.dot_memory_source_path.read(cx).value().is_empty());
        assert!(destination.exists());
        fill(w, "sealed-memory-path", destination.to_str().unwrap(), cx);
        fill(w, "sealed-memory-passphrase", password, cx);
    })
    .unwrap();
    // Dispatch input edits before the subsequent independent button action,
    // as in the native event loop. Deferred Change events retire old pins.
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        click(w, "sealed-memory-unlock", cx);
        assert!(view.read(cx).status.contains("Unlocking selected"));
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(
            w.try_find("sealed-memory-preview").is_some(),
            "{}",
            view.read(cx).status
        );
        // Unlock is a preview only, never implicit insertion or migration.
        reveal(w, "sealed-memory-preview", cx);
        assert!(
            w.find("sealed-memory-preview").visible(),
            "{}",
            view.read(cx).status
        );
        let preview = w.find("sealed-memory-preview").bounds();
        assert!(preview.size.width > px(0.) && preview.size.height > px(0.));
        let preview_id: gpui_kit::ElementId = "sealed-memory-preview".into();
        // Kit only registers text explicitly observed by test_text/Label;
        // require the exact full literal payload actually painted inside
        // the real preview, not just an existing container or hidden model.
        assert!(
            gpui_kit::base::test_support::texts(w)
                .iter()
                .any(|t| t.visible()
                    && !t.is_alternative()
                    && t.path().contains(&preview_id)
                    && t.text() == edited)
        );
        let v = view.read(cx);
        assert!(v.dot_memory_draft_origin.is_none());
        assert!(v.dot_memory_edit_text.read(cx).value().is_empty());
        assert!(v.dot_memory_source_path.read(cx).value().is_empty());
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
        click(w, "sealed-memory-restore", cx);
        let v = view.read(cx);
        assert_eq!(v.dot_memory_edit_text.read(cx).value().as_ref(), edited);
        assert_eq!(
            v.dot_memory_source_path.read(cx).value().as_ref(),
            source.to_str().unwrap()
        );
        assert_eq!(
            v.dot_memory_draft_origin.as_ref().unwrap().summary().source,
            source
        );
        assert_eq!(std::fs::read(&source).unwrap(), original.as_bytes());
        assert!(destination.exists());
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
        assert!(v.data.messages(id).is_empty() && v.busy.is_empty() && v.dot_live.is_none());
        assert!(v.composer.read(cx).value().is_empty() && v.memory_migration_dialog.is_none());
        view.update(cx, |v, cx| {
            v.credentials.remove(id);
            v.reconcile_local_drafts();
            cx.notify();
        });
    })
    .unwrap();
}
