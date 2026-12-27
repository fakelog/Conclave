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
    println!(
        "Offline migration native WGPU {:?}: explicit destination and root pin, independent goal/text reviewed digests, stale source/observation/editor closure, no transport/persistence",
        frame.dimensions()
    );
}
