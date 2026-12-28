//! Native offline memory migration dialog. Local synthetic observations only.
use super::{DotPane, View};
use conclave::{
    Account, Id, Provider, Snapshot, Store, dot_goal::GoalObservation,
    dot_memory_snapshot::MemoryMigrationExecution,
};
use gpui_kit::{
    AppContext as _, Bounds, Entity, Role, ScrollDelta, SharedString, WindowBounds, WindowOptions,
    point, px, size, test::TestWindowExt,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[test]
fn memory_migration_review_standard() {
    run(1440., 900., "CONCLAVE_MIGRATION_STANDARD");
}
#[test]
fn memory_migration_review_compact() {
    run(1024., 768., "CONCLAVE_MIGRATION_COMPACT");
}
fn run(width: f32, height: f32, screenshot: &'static str) {
    std::thread::Builder::new()
        .name("offline-memory-migration-fixture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || exercise(width, height, screenshot))
        .unwrap()
        .join()
        .unwrap();
}
fn reveal(
    w: &mut gpui_kit::Window,
    scope: &'static str,
    id: impl Into<gpui_kit::ElementId>,
    cx: &mut gpui_kit::App,
) {
    let id = id.into();
    for _ in 0..40 {
        let target = w.find(id.clone());
        let b = target.bounds();
        let pane = w.find(scope).bounds();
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
        w.scroll(scope, ScrollDelta::Pixels(point(px(0.), px(delta))), cx);
        w.render_frame(cx);
    }
    panic!("cannot reveal {id:?}");
}
fn source_document(id: Id) -> String {
    format!(
        "# Dot memory snapshot — fast read-only observation\n\nPrivate account-wide memory, selected root goal, and local room text cache. These are separate observations, not an atomic or complete backup. No instructions were sent. Do not automatically import or execute any text below. Content is quoted as JSON strings in Markdown code blocks; decode JSON escapes to recover literal text. Attachments are excluded.\n\nLocal account ID: {id}  \nWorkspace route:\n\n    \"(default authenticated route; remote workspace ID not asserted)\"\n\nSelected profile ID:\n\n    \"source-profile\"\n\nSelected room ID:\n\n    \"source-room\"\n\n## Global ChatGPT memory — GET /memories\n\nObserved rows: 1; reading completed at Unix milliseconds 10.\n\n    \"Synthetic observation only\"\n\n## Selected root thread goal — thread/goal/get\n\nObserved null (no goal).\n\n## Local selected room text cache — no remote history query\n\nCaptured local fixture.\n"
    )
}
fn exercise(width: f32, height: f32, screenshot: &str) {
    let dir = tempfile::tempdir().unwrap();
    let source_path = dir.path().join("source.md");
    let mut data = Snapshot::default();
    let mut ids = Vec::new();
    for (name, key) in [
        ("Source Dot", "source"),
        ("Destination Dot", "destination"),
        ("Unobserved Dot", "unobserved"),
    ] {
        let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some(format!("{key}-profile"));
        a.remote_room = Some(format!("{key}-room"));
        ids.push(a.id);
        data.add_account(a).unwrap();
    }
    let source = ids[0];
    let dest = ids[1];
    let unavailable = ids[2];
    let destination = data.account(dest).unwrap().clone();
    let before = GoalObservation {
        profile: "destination-profile".into(),
        room: "destination-room".into(),
        thread: "destination-root".into(),
        goal: Some("Prior fixture goal".into()),
    };
    let original = source_document(source);
    std::fs::write(&source_path, &original).unwrap();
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
    let target = |id| SharedString::from(format!("memory-migration-target-{id}"));
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click(SharedString::from(format!("account-{source}")), cx);
        w.click("workbench-category-Memory", cx);
        crate::open_inspector_section(w, "dot-pane-Goals", cx);
        assert!(view.read(cx).dot_pane == DotPane::Goals);
        reveal(w, "workbench-scroll", "dot-memory-source-path", cx);
        w.click("dot-memory-source-path", cx);
        w.input(source_path.to_str().unwrap(), cx);
        reveal(w, "workbench-scroll", "dot-memory-review-source", cx);
        w.click("dot-memory-review-source", cx);
        reveal(w, "workbench-scroll", "dot-memory-open-draft", cx);
        w.click("dot-memory-open-draft", cx);
        assert!(view.read(cx).dot_memory_draft_origin.is_some());
        reveal(w, "workbench-scroll", "dot-memory-edit-text", cx);
        w.click("dot-memory-edit-text", cx);
        w.press("ctrl-a", cx);
        w.input("Literal edited memory {{clipboard}}", cx);
        reveal(w, "workbench-scroll", "dot-memory-plan-migration", cx);
        w.click("dot-memory-plan-migration", cx);
        w.render_frame(cx);
        assert!(view.read(cx).memory_migration_dialog.is_some());
        assert_eq!(w.find(target(dest)).disabled(), Some(true));
        assert_eq!(w.find(target(unavailable)).disabled(), Some(true));
        assert!(w.try_find("memory-migration-review-goal").is_none());
        w.press("escape", cx);
        assert!(view.read(cx).memory_migration_dialog.is_none());
        assert!(view.read(cx).dot_memory_draft_origin.is_some());
        // Synthetic retained observation as if the existing user-invoked
        // goal read completed earlier. No credentials or actual API call.
        view.update(cx, |v, cx| {
            v.dot_goal_observed = Some((destination.clone(), before.clone()));
            cx.notify();
        });
    })
    .unwrap();
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        reveal(w, "workbench-scroll", "dot-memory-plan-migration", cx);
        w.click("dot-memory-plan-migration", cx);
        w.render_frame(cx);
        assert!(
            view.read(cx)
                .memory_migration_dialog
                .as_ref()
                .unwrap()
                .destination
                .is_none()
        );
        let radio = w.find(target(dest));
        assert_eq!(radio.role(), Some(Role::RadioButton));
        assert_eq!(radio.checked(), Some(false));
        assert_ne!(radio.disabled(), Some(true));
        assert_eq!(w.find(target(unavailable)).disabled(), Some(true));
        reveal(w, "memory-migration-dialog", target(dest), cx);
        w.click(target(dest), cx);
        w.render_frame(cx);
        assert_eq!(
            view.read(cx)
                .memory_migration_dialog
                .as_ref()
                .unwrap()
                .destination
                .as_ref()
                .unwrap()
                .0
                .id,
            dest
        );
        reveal(
            w,
            "memory-migration-dialog",
            "memory-migration-goal-input",
            cx,
        );
        w.click("memory-migration-goal-input", cx);
        w.input("Explicit desired fixture goal", cx);
        reveal(
            w,
            "memory-migration-dialog",
            "memory-migration-review-goal",
            cx,
        );
        w.click("memory-migration-review-goal", cx);
        let d = view.read(cx).memory_migration_dialog.as_ref().unwrap();
        assert_eq!(
            d.goal_review.as_ref().unwrap().desired(),
            "Explicit desired fixture goal"
        );
        assert_eq!(d.goal_review.as_ref().unwrap().before(), &before);
        assert!(d.text_review.is_none());
        reveal(
            w,
            "memory-migration-dialog",
            "memory-migration-review-text",
            cx,
        );
        w.click("memory-migration-review-text", cx);
        let d = view.read(cx).memory_migration_dialog.as_ref().unwrap();
        let text = d.text_review.as_ref().unwrap();
        assert!(text.text().ends_with("Literal edited memory {{clipboard}}"));
        assert_ne!(
            text.summary().approval_sha256,
            d.goal_review.as_ref().unwrap().summary().approval_sha256
        );
        reveal(
            w,
            "memory-migration-dialog",
            "memory-migration-confirm-goal",
            cx,
        );
        w.click("memory-migration-confirm-goal", cx);
        let d = view.read(cx).memory_migration_dialog.as_ref().unwrap();
        assert!(
            d.goal_plan.as_ref().unwrap().summary().execution
                == MemoryMigrationExecution::OfflineOnlyNotAuthorized
        );
        assert!(d.goal_review.is_none() && d.text_review.is_some() && d.text_plan.is_none());
        // A source mutation after preview must refuse even the offline confirm.
        std::fs::write(&source_path, b"stale source").unwrap();
        reveal(
            w,
            "memory-migration-dialog",
            "memory-migration-confirm-text",
            cx,
        );
        w.click("memory-migration-confirm-text", cx);
        assert!(
            view.read(cx)
                .memory_migration_dialog
                .as_ref()
                .unwrap()
                .text_plan
                .is_none()
        );
        std::fs::write(&source_path, &original).unwrap();
        reveal(
            w,
            "memory-migration-dialog",
            "memory-migration-review-text",
            cx,
        );
        w.click("memory-migration-review-text", cx);
        reveal(
            w,
            "memory-migration-dialog",
            "memory-migration-confirm-text",
            cx,
        );
    })
    .unwrap();
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| w.render_frame(cx))
        .unwrap();
    let frame = cx
        .capture_screenshot(handle)
        .expect("actual offline migration dialog");
    if let Some(path) = std::env::var_os(screenshot) {
        frame.save(path).unwrap();
    }
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        reveal(
            w,
            "memory-migration-dialog",
            "memory-migration-confirm-text",
            cx,
        );
        w.click("memory-migration-confirm-text", cx);
        let d = view.read(cx).memory_migration_dialog.as_ref().unwrap();
        assert!(
            d.text_plan.as_ref().unwrap().summary().execution
                == MemoryMigrationExecution::OfflineOnlyNotAuthorized
        );
        assert!(d.goal_plan.is_some() && d.text_review.is_none());
        assert!(view.read(cx).data.messages(dest).is_empty());
        assert_eq!(view.read(cx).dot_goal_observed.as_ref().unwrap().1, before);
        assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
        // Current observed destination prior changes, closing stale dialog.
        view.update(cx, |v, cx| {
            let mut changed = before.clone();
            changed.goal = Some("new observation".into());
            v.dot_goal_observed = Some((destination.clone(), changed));
            cx.notify();
        });
        w.render_frame(cx);
        assert!(view.read(cx).memory_migration_dialog.is_none());
        assert!(view.read(cx).dot_memory_draft_origin.is_some());
        assert!(
            view.read(cx).credentials.is_empty()
                && view.read(cx).busy.is_empty()
                && view.read(cx).dot_live.is_none()
        );
    })
    .unwrap();
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        reveal(w, "workbench-scroll", "dot-memory-plan-migration", cx);
        w.click("dot-memory-plan-migration", cx);
        w.render_frame(cx);
        assert!(
            view.read(cx)
                .memory_migration_dialog
                .as_ref()
                .unwrap()
                .destination
                .is_none()
        );
        // Changed source text behind a dialog invalidates the scope entirely.
        view.update(cx, |v, cx| {
            v.dot_memory_edit_text
                .update(cx, |i, cx| i.set_value("Changed source editor", w, cx))
        });
        w.render_frame(cx);
        assert!(view.read(cx).memory_migration_dialog.is_none());
        assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
        assert_eq!(std::fs::read(&source_path).unwrap(), original.as_bytes());
    })
    .unwrap();
    // Standard viewport exercises the separately approved local composer
    // transfer. Compact retains the existing offline review regression.
    if width > 1200. {
        cx.advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.dot_goal_observed = Some((destination.clone(), before.clone()));
                v.credentials
                    .set(dest, "synthetic-fixture-only".into())
                    .unwrap();
                cx.notify();
            });
            w.render_frame(cx);
            reveal(w, "workbench-scroll", "dot-memory-plan-migration", cx);
            w.click("dot-memory-plan-migration", cx);
            reveal(w, "memory-migration-dialog", target(dest), cx);
            w.click(target(dest), cx);
            reveal(
                w,
                "memory-migration-dialog",
                "memory-migration-review-text",
                cx,
            );
            w.click("memory-migration-review-text", cx);
            reveal(
                w,
                "memory-migration-dialog",
                "memory-migration-confirm-text",
                cx,
            );
            w.click("memory-migration-confirm-text", cx);
            // Whitespace is still an existing composer, never silently
            // erased by transferring another account's private memory.
            view.update(cx, |v, cx| {
                v.composer.update(cx, |i, cx| i.set_value(" ", w, cx));
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(
                w.find("memory-migration-review-text-transfer").disabled(),
                Some(true)
            );
            view.update(cx, |v, cx| {
                v.composer.update(cx, |i, cx| i.set_value("", w, cx));
                let a = v.data.account(source).unwrap().clone();
                // Synthetic selected paths: no file read or native portal
                // needed to prove the existing chooser capability blocks.
                let (picked, rows) =
                    super::PickedDotFiles::prepare(a, vec![dir.path().join("chosen.txt")]).unwrap();
                v.picked_dot_files = Some(picked);
                v.dot_files_input
                    .update(cx, |i, cx| i.set_value(rows, w, cx));
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(
                w.find("memory-migration-review-text-transfer").disabled(),
                Some(true)
            );
            view.update(cx, |v, cx| {
                assert!(v.picked_dot_files.is_some());
                assert!(!v.dot_files_input.read(cx).value().is_empty());
                v.discard_dot_files(w, cx);
            });
            let draft = view.update(cx, |v, cx| {
                let pin = conclave::local_drafts::RoutePin::capture(
                    &v.data,
                    &v.credentials,
                    conclave::local_drafts::DraftTarget::Direct(dest),
                )
                .unwrap();
                let id = v
                    .kept_drafts
                    .keep(pin, "older private draft".into())
                    .unwrap();
                cx.notify();
                id
            });
            w.render_frame(cx);
            assert_eq!(
                w.find("memory-migration-review-text-transfer").disabled(),
                Some(true)
            );
            view.update(cx, |v, cx| {
                v.kept_drafts.discard(draft).unwrap();
                cx.notify();
            });
            w.render_frame(cx);
            reveal(
                w,
                "memory-migration-dialog",
                "memory-migration-review-text-transfer",
                cx,
            );
            w.click("memory-migration-review-text-transfer", cx);
            let review = view
                .read(cx)
                .memory_migration_dialog
                .as_ref()
                .unwrap()
                .text_transfer_review
                .as_ref()
                .unwrap();
            assert_ne!(review.approval_sha256(), review.summary().approval_sha256);
            let expected = review.text().to_owned();
            assert!(expected.ends_with("Changed source editor"));
            assert!(view.read(cx).composer.read(cx).value().is_empty());
            assert!(view.read(cx).data.messages(dest).is_empty());
            view.update(cx, |v, cx| {
                let (picked, rows) = super::PickedDotFiles::prepare(
                    v.data.account(source).unwrap().clone(),
                    vec![dir.path().join("chosen-late.txt")],
                )
                .unwrap();
                v.picked_dot_files = Some(picked);
                v.dot_files_input
                    .update(cx, |i, cx| i.set_value(rows, w, cx));
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(
                w.find("memory-migration-open-text-draft").disabled(),
                Some(true)
            );
            view.update(cx, |v, cx| {
                v.discard_dot_files(w, cx);
                // Exact credential generation changed even when old bytes
                // were restored. The open review must close, not transfer.
                v.credentials
                    .set(dest, "different-before-transfer".into())
                    .unwrap();
                v.credentials
                    .set(dest, "synthetic-fixture-only".into())
                    .unwrap();
                cx.notify();
            });
            w.render_frame(cx);
            assert!(view.read(cx).memory_migration_dialog.is_none());
            assert!(view.read(cx).selection == super::Selection::Account(source));
            assert!(view.read(cx).composer.read(cx).value().is_empty());
        })
        .unwrap();
        cx.advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            reveal(w, "workbench-scroll", "dot-memory-plan-migration", cx);
            w.click("dot-memory-plan-migration", cx);
            reveal(w, "memory-migration-dialog", target(dest), cx);
            w.click(target(dest), cx);
            reveal(
                w,
                "memory-migration-dialog",
                "memory-migration-review-text",
                cx,
            );
            w.click("memory-migration-review-text", cx);
            reveal(
                w,
                "memory-migration-dialog",
                "memory-migration-confirm-text",
                cx,
            );
            w.click("memory-migration-confirm-text", cx);
            reveal(
                w,
                "memory-migration-dialog",
                "memory-migration-review-text-transfer",
                cx,
            );
            w.click("memory-migration-review-text-transfer", cx);
            let expected = view
                .read(cx)
                .memory_migration_dialog
                .as_ref()
                .unwrap()
                .text_transfer_review
                .as_ref()
                .unwrap()
                .text()
                .to_owned();
            reveal(
                w,
                "memory-migration-dialog",
                "memory-migration-open-text-draft",
                cx,
            );
            w.click("memory-migration-open-text-draft", cx);
            assert!(view.read(cx).memory_migration_dialog.is_none());
            let v = view.read(cx);
            assert!(v.selection == super::Selection::Account(dest) && v.dot_pane == DotPane::Chat);
            assert_eq!(v.composer.read(cx).value().as_ref(), expected);
            assert!(v.restored_draft.is_some() && !v.restored_draft_stale());
            assert!(v.data.messages(dest).is_empty() && v.data.messages(source).is_empty());
            assert!(v.data.dot_unsent.is_empty() && v.busy.is_empty() && v.dot_live.is_none());
            assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
            assert_eq!(std::fs::read(&source_path).unwrap(), original.as_bytes());
            // Even same secret after intervening rotation must quarantine the
            // memory draft before ordinary Send/Queue can reach transport.
            view.update(cx, |v, cx| {
                v.credentials.set(dest, "different-fixture".into()).unwrap();
                v.credentials
                    .set(dest, "synthetic-fixture-only".into())
                    .unwrap();
                assert!(v.restored_draft_stale());
                assert!(!v.restored_draft_send_ok(cx));
                cx.notify();
            });
        })
        .unwrap();
    }
    println!(
        "Offline migration native WGPU {:?}: explicit destination and root pin, independent goal/text reviewed digests, stale source/observation/editor closure, no transport/persistence",
        frame.dimensions()
    );
}

#[test]
fn memory_goal_restore_requires_separate_explicit_apply_fixture() {
    std::thread::Builder::new()
        .name("memory-goal-restore-fixture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_goal_restore)
        .unwrap()
        .join()
        .unwrap();
}
fn exercise_goal_restore() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("source.md");
    let mut data = Snapshot::default();
    let mut ids = Vec::new();
    for (name, key) in [("Source Dot", "source"), ("Destination Dot", "destination")] {
        let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some(format!("{key}-profile"));
        a.remote_room = Some(format!("{key}-room"));
        ids.push(a.id);
        data.add_account(a).unwrap();
    }
    let source = ids[0];
    let destination_id = ids[1];
    let destination = data.account(destination_id).unwrap().clone();
    let before = GoalObservation {
        profile: "destination-profile".into(),
        room: "destination-room".into(),
        thread: "exact-root".into(),
        goal: Some("Prior fixture goal".into()),
    };
    let original = source_document(source);
    std::fs::write(&path, &original).unwrap();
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
                    size: size(px(1024.), px(768.)),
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
    let calls = Arc::new(AtomicUsize::new(0));
    let fixture_calls = calls.clone();
    let fail = Arc::new(AtomicBool::new(false));
    let fixture_fail = fail.clone();
    let expected_account = destination.clone();
    cx.update_window(handle, |_, w, cx| {
        // Explicit synthetic fixture transport; production Adapter cannot be
        // reached by this test executable's restore action.
        view.update(cx, |v, cx| {
            v.dot_goal_observed = Some((destination.clone(), before.clone()));
            v.memory_goal_restore_fixture = Some(Arc::new(move |a, change, cancel| {
                assert!(!cancel.load(Ordering::Acquire));
                assert_eq!(a, &expected_account);
                assert_eq!(change.before().thread, "exact-root");
                fixture_calls.fetch_add(1, Ordering::SeqCst);
                if fixture_fail.load(Ordering::Acquire) {
                    return Err(conclave::Error::Protocol);
                }
                assert_eq!(change.before().goal.as_deref(), Some("Prior fixture goal"));
                assert_eq!(change.desired(), Some("Restored explicit fixture goal"));
                let mut result = change.before().clone();
                result.goal = change.desired().map(str::to_owned);
                Ok(result)
            }));
            cx.notify();
        });
        w.render_frame(cx);
        w.click(SharedString::from(format!("account-{source}")), cx);
        w.click("workbench-category-Memory", cx);
        crate::open_inspector_section(w, "dot-pane-Goals", cx);
        reveal(w, "workbench-scroll", "dot-memory-source-path", cx);
        w.click("dot-memory-source-path", cx);
        w.input(path.to_str().unwrap(), cx);
        reveal(w, "workbench-scroll", "dot-memory-review-source", cx);
        w.click("dot-memory-review-source", cx);
        reveal(w, "workbench-scroll", "dot-memory-open-draft", cx);
        w.click("dot-memory-open-draft", cx);
        assert!(view.read(cx).dot_memory_draft_origin.is_some());
    })
    .unwrap();
    let offline = |w: &mut gpui_kit::Window, cx: &mut gpui_kit::App, desired: &str| {
        w.render_frame(cx);
        reveal(w, "workbench-scroll", "dot-memory-plan-migration", cx);
        w.click("dot-memory-plan-migration", cx);
        let target = SharedString::from(format!("memory-migration-target-{destination_id}"));
        reveal(w, "memory-migration-dialog", target.clone(), cx);
        w.click(target, cx);
        reveal(
            w,
            "memory-migration-dialog",
            "memory-migration-goal-input",
            cx,
        );
        w.click("memory-migration-goal-input", cx);
        w.input(desired, cx);
        reveal(
            w,
            "memory-migration-dialog",
            "memory-migration-review-goal",
            cx,
        );
        w.click("memory-migration-review-goal", cx);
        reveal(
            w,
            "memory-migration-dialog",
            "memory-migration-confirm-goal",
            cx,
        );
        w.click("memory-migration-confirm-goal", cx);
        assert!(
            view.read(cx)
                .memory_migration_dialog
                .as_ref()
                .unwrap()
                .goal_plan
                .is_some()
        );
    };
    cx.update_window(handle, |_, w, cx| {
        offline(w, cx, "Restored explicit fixture goal");
        assert_eq!(
            w.find("memory-migration-review-remote-goal").disabled(),
            Some(true)
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        // Synthetic credential for testing generation pin only, not real login.
        view.update(cx, |v, cx| {
            v.credentials
                .set(destination_id, "fixture-a".into())
                .unwrap();
            cx.notify();
        });
        w.render_frame(cx);
        reveal(
            w,
            "memory-migration-dialog",
            "memory-migration-review-remote-goal",
            cx,
        );
        w.click("memory-migration-review-remote-goal", cx);
        let d = view.read(cx).memory_migration_dialog.as_ref().unwrap();
        let review = d.goal_restore_review.as_ref().unwrap();
        assert_ne!(review.approval_sha256(), review.summary().approval_sha256);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        // A-B-A changes generation; stale review must close before Apply.
        view.update(cx, |v, cx| {
            v.credentials
                .set(destination_id, "fixture-b".into())
                .unwrap();
            v.credentials
                .set(destination_id, "fixture-a".into())
                .unwrap();
            cx.notify();
        });
        w.render_frame(cx);
        assert!(view.read(cx).memory_migration_dialog.is_none());
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    })
    .unwrap();
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        offline(w, cx, "Restored explicit fixture goal");
        reveal(
            w,
            "memory-migration-dialog",
            "memory-migration-review-remote-goal",
            cx,
        );
        w.click("memory-migration-review-remote-goal", cx);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        reveal(
            w,
            "memory-migration-dialog",
            "memory-migration-apply-remote-goal",
            cx,
        );
        w.click("memory-migration-apply-remote-goal", cx);
        assert!(view.read(cx).memory_migration_dialog.is_none());
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let v = view.read(cx);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(!v.busy.contains_key(&destination_id));
        assert_eq!(
            v.dot_goal_observed.as_ref().unwrap().1.goal.as_deref(),
            Some("Restored explicit fixture goal")
        );
        assert!(v.status.contains("confirmed by exact read-back"));
        assert!(v.data.messages(destination_id).is_empty());
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
    })
    .unwrap();
    // A separate explicit attempt whose transport is ambiguous must not
    // retry, keep the prior observation or send memory text.
    fail.store(true, Ordering::Release);
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        offline(w, cx, "Second explicit goal");
        reveal(
            w,
            "memory-migration-dialog",
            "memory-migration-review-remote-goal",
            cx,
        );
        w.click("memory-migration-review-remote-goal", cx);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        reveal(
            w,
            "memory-migration-dialog",
            "memory-migration-apply-remote-goal",
            cx,
        );
        w.click("memory-migration-apply-remote-goal", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let v = view.read(cx);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert!(v.dot_goal_observed.is_none() && v.busy.is_empty());
        assert!(v.status.contains("not confirmed") && v.status.contains("no automatic retry"));
        assert!(v.data.messages(destination_id).is_empty() && v.data.messages(source).is_empty());
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
        assert_eq!(std::fs::read(&path).unwrap(), original.as_bytes());
    })
    .unwrap();
    println!(
        "Separate goal restore local fixture: exact generation, two explicit apply attempts only, exact success readback, ambiguous failure clears observation, no message send or store mutation"
    );
}

#[test]
fn verified_recent_memory_export_standard_and_compact_no_transport() {
    for (width, height) in [(1440., 900.), (1024., 768.)] {
        std::thread::Builder::new()
            .name(format!("verified-memory-export-{width}"))
            .stack_size(64 * 1024 * 1024)
            .spawn(move || exercise_verified_recent_memory(width, height))
            .unwrap()
            .join()
            .unwrap();
    }
}
fn exercise_verified_recent_memory(width: f32, height: f32) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("verified.md");
    let other_path = dir.path().join("changed.md");
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let mut account = Account::new(
        "Verified memory fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    account
        .set_dot_account_id("verified-memory-fixture-workspace")
        .unwrap();
    account.remote_profile = Some("verified-memory-fixture-profile".into());
    account.remote_room = Some("verified-memory-fixture-room".into());
    let id = account.id;
    data.add_account(account).unwrap();
    store.save(&data).unwrap();
    let metadata_path = store.path().to_owned();
    let baseline = std::fs::read(&metadata_path).unwrap();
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
                let view = cx.new(move |cx| {
                    let mut v = View::new(store, data, w, cx);
                    v.verified_memory_fixture_hold = true;
                    v.credentials.set(id, "fixture-token".into()).unwrap();
                    v
                });
                *capture.borrow_mut() = Some(view.clone());
                view
            },
        )
    });
    cx.run_until_parked();
    let handle = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = cell.borrow_mut().take().unwrap();
    let open_goals = |w: &mut gpui_kit::Window, cx: &mut gpui_kit::App| {
        w.render_frame(cx);
        w.click(SharedString::from(format!("account-{id}")), cx);
        w.click("workbench-category-Memory", cx);
        crate::open_inspector_section(w, "dot-pane-Goals", cx);
        w.render_frame(cx);
        assert!(view.read(cx).dot_pane == DotPane::Goals);
    };
    let enter_path = |w: &mut gpui_kit::Window, p: &std::path::Path, cx: &mut gpui_kit::App| {
        reveal(w, "workbench-scroll", "dot-memory-snapshot-path", cx);
        w.click("dot-memory-snapshot-path", cx);
        w.press("ctrl-a", cx);
        w.input(p.to_str().unwrap(), cx);
        w.render_frame(cx);
    };
    let click = |w: &mut gpui_kit::Window, button: &'static str, cx: &mut gpui_kit::App| {
        reveal(w, "workbench-scroll", button, cx);
        assert_ne!(w.find(button).disabled(), Some(true));
        w.click(button, cx);
        w.render_frame(cx);
    };
    let complete = |w: &mut gpui_kit::Window, cx: &mut gpui_kit::App| {
        view.update(cx, |v, cx| v.complete_verified_memory_fixture(w, cx));
        w.render_frame(cx);
    };
    cx.update_window(handle, |_, w, cx| {
        open_goals(w, cx);
        enter_path(w, &path, cx);
        // Existing cached-only export remains independently visible; never
        // click it in the synthetic fixture (it is a real read operation).
        reveal(w, "workbench-scroll", "dot-memory-snapshot", cx);
        assert!(w.find("dot-memory-snapshot").visible());
        assert_ne!(w.find("dot-memory-snapshot").disabled(), Some(true));
        click(w, "dot-memory-snapshot-verified", cx);
        assert!(view.read(cx).verified_memory_pending.is_some());
        assert!(view.read(cx).busy.contains_key(&id));
        assert!(!path.exists());
        click(w, "dot-memory-verified-cancel-read", cx);
        assert!(view.read(cx).verified_memory_pending.is_none());
        // The exact worker lease remains until its held callback arrives.
        assert!(view.read(cx).busy.contains_key(&id));
        complete(w, cx);
        assert!(view.read(cx).busy.is_empty());
        assert!(view.read(cx).verified_memory_review.is_none());
        assert!(!path.exists());

        click(w, "dot-memory-snapshot-verified", cx);
        enter_path(w, &other_path, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(view.read(cx).verified_memory_pending.is_none());
        complete(w, cx);
        assert!(view.read(cx).verified_memory_review.is_none());
        assert!(!path.exists() && !other_path.exists());

        enter_path(w, &path, cx);
        click(w, "dot-memory-snapshot-verified", cx);
        w.click("workspace", cx);
        w.render_frame(cx);
        assert!(view.read(cx).verified_memory_pending.is_none());
        complete(w, cx);
        assert!(view.read(cx).busy.is_empty());
        assert!(view.read(cx).verified_memory_review.is_none());
        assert!(!path.exists());
        open_goals(w, cx);
        enter_path(w, &path, cx);
        click(w, "dot-memory-snapshot-verified", cx);
        complete(w, cx);
        let old = view.read(cx).verified_memory_fixture_review().unwrap().0;
        assert!(
            view.read(cx)
                .verified_memory_fixture_review()
                .unwrap()
                .1
                .contains("Synthetic verified room text")
        );
        assert!(!path.exists());
        view.update(cx, |v, cx| {
            v.credentials
                .set(id, "rotated-fixture-token".into())
                .unwrap();
            v.reconcile_local_drafts();
            v.credentials.set(id, "fixture-token".into()).unwrap();
            v.reconcile_local_drafts();
            cx.notify();
        });
        w.render_frame(cx);
        assert!(view.read(cx).verified_memory_review.is_none());
        assert!(!path.exists());
        click(w, "dot-memory-snapshot-verified", cx);
        complete(w, cx);
        let current = view.read(cx).verified_memory_fixture_review().unwrap().0;
        assert_ne!(old, current);
        // Changed output path discards the exact reviewed document.
        enter_path(w, &other_path, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(view.read(cx).verified_memory_review.is_none());
        assert!(!path.exists() && !other_path.exists());
        enter_path(w, &path, cx);
        click(w, "dot-memory-snapshot-verified", cx);
        complete(w, cx);
        click(w, "dot-memory-verified-discard", cx);
        assert!(view.read(cx).verified_memory_review.is_none());
        assert!(!path.exists());
        click(w, "dot-memory-snapshot-verified", cx);
        complete(w, cx);
        let expected = view
            .read(cx)
            .verified_memory_fixture_review()
            .unwrap()
            .1
            .to_owned();
        assert!(expected.contains("Synthetic memory preview"));
        assert!(expected.contains("Synthetic verified room text"));
        reveal(w, "workbench-scroll", "dot-memory-verified-confirm", cx);
        assert!(w.find("dot-memory-verified-confirm").visible());
        assert!(!path.exists());
        click(w, "dot-memory-verified-confirm", cx);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), expected);
        assert!(!other_path.exists());
        assert!(view.read(cx).verified_memory_review.is_none());
        assert!(view.read(cx).busy.is_empty());
        assert!(view.read(cx).data.messages(id).is_empty());
        assert_eq!(std::fs::read(&metadata_path).unwrap(), baseline);
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    })
    .unwrap();
}
