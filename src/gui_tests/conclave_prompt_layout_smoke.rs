//! Native prompt-library screen transitions, with synthetic local templates only.
use super::{Selection, View};
use conclave::{Account, Provider, Snapshot, Store, prompts::PromptDraft};
use gpui_kit::{
    AppContext as _, Bounds, Entity, ScrollDelta, SharedString, WindowBounds, WindowOptions,
    component::{Theme, ThemeMode},
    point, px, size,
    test::TestWindowExt,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[test]
fn native_prompt_library_list_editor_transitions() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            for (w, h) in [(1440, 900), (1024, 768)] {
                exercise(w, h);
            }
        })
        .unwrap()
        .join()
        .unwrap();
}
fn shot(
    cx: &mut gpui_kit::HeadlessAppContext,
    window: gpui_kit::AnyWindowHandle,
    kind: &str,
    w: u32,
    h: u32,
) {
    // Dialog presence animations use the deterministic headless clock.
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| window.render_frame(cx))
        .unwrap();
    let image = cx
        .capture_screenshot(window)
        .expect("actual native rendered prompt dialog");
    assert!(image.pixels().any(|p| p.0 != image.get_pixel(0, 0).0));
    if let Some(dir) = std::env::var_os("CONCLAVE_PROMPT_LAYOUT_SCREENSHOTS") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        image
            .save(dir.join(format!("{kind}-{w}x{h}-native.png")))
            .unwrap();
        image::imageops::resize(&image, w, h, image::imageops::FilterType::Lanczos3)
            .save(dir.join(format!("{kind}-{w}x{h}.png")))
            .unwrap();
    }
    println!("Native prompt {kind} {w}x{h}: {:?}", image.dimensions());
}
fn reveal(
    window: &mut gpui_kit::Window,
    id: impl Into<gpui_kit::ElementId>,
    cx: &mut gpui_kit::App,
) {
    let id = id.into();
    for _ in 0..20 {
        let pane = window.find("workbench-tool-dialog").bounds();
        let delta = if let Some(e) = window.try_find(id.clone()) {
            let b = e.bounds();
            if e.visible()
                && b.origin.y >= pane.origin.y
                && b.origin.y + b.size.height <= pane.origin.y + pane.size.height
            {
                return;
            }
            if b.origin.y < pane.origin.y {
                150.
            } else {
                -150.
            }
        } else {
            -150.
        };
        window.scroll(
            "workbench-tool-dialog",
            ScrollDelta::Pixels(point(px(0.), px(delta))),
            cx,
        );
    }
    panic!("Prompt control center not reachable: {id:?}");
}
fn exercise(w: u32, h: u32) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let store = Store::new(path.clone()).lock().unwrap();
    let mut data = Snapshot::default();
    let mut account = Account::new(
        "Fixture Dot",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    account.remote_profile = Some("fixture-profile".into());
    account.remote_room = Some("fixture-room".into());
    let aid = account.id;
    data.add_account(account).unwrap();
    let original = PromptDraft::new(
        "Rollout checklist",
        "Review {{target}}",
        Some("Manually filled example".into()),
        Some("Engineering".into()),
        Some("review".into()),
    )
    .unwrap();
    let first = data.prompts.create(original.clone(), 1).unwrap();
    data.prompts
        .create(
            PromptDraft::new(
                "Research summary",
                "Summarize findings.",
                None,
                Some("Research".into()),
                None,
            )
            .unwrap(),
            2,
        )
        .unwrap();
    store.save(&data).unwrap();
    let baseline = std::fs::read(&path).unwrap();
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
                    size: size(px(w as f32), px(h as f32)),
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
    let view = slot.borrow_mut().take().unwrap();
    let button = |prefix: &str, id| SharedString::from(format!("{prefix}-{id}"));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(button("account", aid), cx);
        window.click("workbench-prompts", cx);
        assert!(window.find("prompt-library-list").visible());
        assert!(window.find("prompt-new-local").visible());
        assert!(window.try_find("prompt-library-editor").is_none());
        assert!(window.try_find("prompt-save-local").is_none());
        assert!(window.find(button("prompt-edit", first)).visible());
    })
    .unwrap();
    shot(&mut cx, handle, "list", w, h);
    cx.update_window(handle, |_, window, cx| {
        // Duplicate opens a new editable form; no persistence or composer update.
        window.click(button("prompt-duplicate", first), cx);
        assert!(view.read(cx).prompt_editor_open && view.read(cx).prompt_edit.is_none());
        assert_eq!(
            view.read(cx).prompt_title.read(cx).value().as_ref(),
            "Rollout checklist (copy)"
        );
        assert_eq!(
            view.read(cx).prompt_alias.read(cx).value().as_ref(),
            "review-copy"
        );
        assert_eq!(
            view.read(cx).prompt_body.read(cx).value().as_ref(),
            original.body
        );
        assert_eq!(
            view.read(cx).prompt_description.read(cx).value().as_ref(),
            original.description.as_deref().unwrap()
        );
        assert_eq!(
            view.read(cx).prompt_category.read(cx).value().as_ref(),
            original.category.as_deref().unwrap()
        );
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        let old = view.read(cx).prompt_editor_pin(cx).unwrap();
        reveal(window, "prompt-reset-local", cx);
        window.click("prompt-reset-local", cx);
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        window.click(button("prompt-duplicate", first), cx);
        view.update(cx, |v, cx| {
            v.prompt_save(&old, window, cx);
            v.prompt_cancel_editor(&old, window, cx);
            v.prompt_insert_editor_token(&old, "{{clipboard}}", window, cx);
            assert!(v.prompt_editor_open);
            assert_eq!(v.prompt_body.read(cx).value().as_ref(), original.body);
            assert_eq!(std::fs::read(&path).unwrap(), baseline);
        });
        window.render_frame(cx);
        let before_edit = view.read(cx).prompt_editor_pin(cx).unwrap();
        reveal(window, "prompt-editor-alias", cx);
        window.click("prompt-editor-alias", cx);
        window.press("ctrl-a", cx);
        window.input("review", cx);
        view.update(cx, |v, cx| {
            v.prompt_save(&before_edit, window, cx);
            v.prompt_cancel_editor(&before_edit, window, cx);
            v.prompt_insert_editor_token(&before_edit, "{{cursor}}", window, cx);
            assert!(v.prompt_editor_open);
            assert_eq!(v.prompt_body.read(cx).value().as_ref(), original.body);
            assert_eq!(v.prompt_alias.read(cx).value().as_ref(), "review");
            assert_eq!(std::fs::read(&path).unwrap(), baseline);
        });
        reveal(window, "prompt-save-local", cx);
        window.click("prompt-save-local", cx);
        assert!(view.read(cx).prompt_editor_open);
        assert!(window.find("prompt-editor-error").visible());
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        reveal(window, "prompt-reset-local", cx);
        window.click("prompt-reset-local", cx);
        assert!(window.find("prompt-library-list").visible());
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        window.click("prompt-new-local", cx);
        assert!(view.read(cx).prompt_editor_open && view.read(cx).prompt_edit.is_none());
        assert!(window.try_find("prompt-library-list").is_none());
        assert!(window.find("prompt-library-editor").visible());
        window.click("prompt-editor-title", cx);
        window.input("Temporary template", cx);
        window.click("prompt-editor-body", cx);
        window.input("Draft ", cx);
        reveal(window, "prompt-editor-token-date", cx);
        window.click("prompt-editor-token-date", cx);
        assert_eq!(
            view.read(cx).prompt_body.read(cx).value().as_ref(),
            "Draft {{date}}"
        );
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
    })
    .unwrap();
    shot(&mut cx, handle, "editor", w, h);
    cx.update_window(handle, |_, window, cx| {
        reveal(window, "prompt-reset-local", cx);
        window.click("prompt-reset-local", cx);
        assert!(window.find("prompt-library-list").visible());
        assert!(window.try_find("prompt-library-editor").is_none());
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        window.click(button("prompt-edit", first), cx);
        assert_eq!(
            view.read(cx).prompt_title.read(cx).value().as_ref(),
            "Rollout checklist"
        );
        assert_eq!(
            view.read(cx).prompt_description.read(cx).value().as_ref(),
            "Manually filled example"
        );
        window.click("prompt-editor-title", cx);
        window.press("ctrl-a", cx);
        window.input("Changed title", cx);
        reveal(window, "prompt-reset-local", cx);
        window.click("prompt-reset-local", cx);
        assert_eq!(
            view.read(cx).data.prompts.get(first).unwrap().draft,
            original
        );
        window.click("prompt-new-local", cx);
        window.click("prompt-editor-title", cx);
        window.input("New local template", cx);
        window.click("prompt-editor-body", cx);
        window.input("Verify result.", cx);
        reveal(window, "prompt-save-local", cx);
        window.click("prompt-save-local", cx);
        assert!(window.find("prompt-library-list").visible());
        assert_eq!(
            view.read(cx)
                .data
                .prompts
                .search("New local template")
                .unwrap()
                .len(),
            1
        );
        assert!(view.read(cx).composer.read(cx).value().is_empty());
        window.click(button("prompt-edit", first), cx);
        window.click("prompt-editor-title", cx);
        window.press("ctrl-a", cx);
        window.input("Saved title", cx);
        reveal(window, "prompt-save-local", cx);
        window.click("prompt-save-local", cx);
        assert_eq!(
            view.read(cx).data.prompts.get(first).unwrap().draft.title,
            "Saved title"
        );
        assert!(window.try_find("prompt-library-editor").is_none());
        let source = view.read(cx).data.prompts.get(first).unwrap().clone();
        window.click(button("prompt-duplicate", first), cx);
        reveal(window, "prompt-save-local", cx);
        window.click("prompt-save-local", cx);
        assert!(!view.read(cx).prompt_editor_open);
        let copy = view
            .read(cx)
            .data
            .prompts
            .search("Saved title (copy)")
            .unwrap();
        assert_eq!(copy.len(), 1);
        assert_ne!(copy[0].id, first);
        assert!(!copy[0].pinned);
        assert_eq!(copy[0].usage_count, 0);
        assert_eq!(copy[0].draft.body, source.draft.body);
        assert_eq!(view.read(cx).data.prompts.get(first).unwrap(), &source);
        assert!(view.read(cx).composer.read(cx).value().is_empty());
        window.click(button("prompt-insert", first), cx);
        assert!(window.find("prompt-variable-form").visible());
        assert!(window.try_find("prompt-library-list").is_none());
        assert!(window.try_find("prompt-library-editor").is_none());
        window.click("prompt-variable-0", cx);
        window.input("agent fixture", cx);
        reveal(window, "prompt-variable-review", cx);
        window.click("prompt-variable-review", cx);
        assert!(window.find("prompt-variable-preview").visible());
        assert!(view.read(cx).composer.read(cx).value().is_empty());
    })
    .unwrap();
    shot(&mut cx, handle, "variables", w, h);
    cx.update_window(handle, |_, window, cx| {
        let (session, review_a, field) = {
            let fill = view.read(cx).prompt_fill.as_ref().unwrap();
            (
                fill.id,
                fill.reviewed.as_ref().unwrap().id,
                fill.fields[0].1.clone(),
            )
        };
        let before = std::fs::read(&path).unwrap();
        let usage = view.read(cx).data.prompts.get(first).unwrap().usage_count;
        field.update(cx, |input, cx| input.set_value("new value B", window, cx));
        window.render_frame(cx);
        assert_eq!(
            window.find("prompt-variable-confirm").disabled(),
            Some(true)
        );
        // Old action after editing without rereview must not even consume the
        // form/fields. The current preview and local input remain separate.
        view.update(cx, |v, cx| {
            v.confirm_prompt_fill(session, review_a, window, cx);
            let fill = v.prompt_fill.as_ref().unwrap();
            assert_eq!(fill.reviewed.as_ref().unwrap().id, review_a);
            assert_eq!(field.read(cx).value().as_ref(), "new value B");
            assert!(v.composer.read(cx).value().is_empty());
            assert_eq!(std::fs::read(&path).unwrap(), before);
        });
        reveal(window, "prompt-variable-review", cx);
        window.click("prompt-variable-review", cx);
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
            v.confirm_prompt_fill(session, review_a, window, cx);
            let review = v.prompt_fill.as_ref().unwrap().reviewed.as_ref().unwrap();
            assert_eq!(review.id, review_b);
            assert_eq!(review.expanded.text, "Review new value B");
            assert!(v.composer.read(cx).value().is_empty());
            assert_eq!(v.data.prompts.get(first).unwrap().usage_count, usage);
            assert_eq!(std::fs::read(&path).unwrap(), before);
        });
        field.update(cx, |input, cx| input.set_value("agent fixture", window, cx));
        window.render_frame(cx);
        reveal(window, "prompt-variable-review", cx);
        window.click("prompt-variable-review", cx);
        let review_c = view
            .read(cx)
            .prompt_fill
            .as_ref()
            .unwrap()
            .reviewed
            .as_ref()
            .unwrap()
            .id;
        assert_ne!(review_c, review_a);
        assert_ne!(review_c, review_b);
        // Even identical A→B→A, then same-content A rereview, has distinct
        // presentation identity. Neither old confirmation can authorize C/D.
        window.click("prompt-variable-review", cx);
        let review_d = view
            .read(cx)
            .prompt_fill
            .as_ref()
            .unwrap()
            .reviewed
            .as_ref()
            .unwrap()
            .id;
        assert_ne!(review_d, review_c);
        view.update(cx, |v, cx| {
            for stale in [review_a, review_b, review_c] {
                v.confirm_prompt_fill(session, stale, window, cx);
                let review = v.prompt_fill.as_ref().unwrap().reviewed.as_ref().unwrap();
                assert_eq!(review.id, review_d);
                assert_eq!(review.expanded.text, "Review agent fixture");
                assert!(v.composer.read(cx).value().is_empty());
                assert_eq!(v.data.prompts.get(first).unwrap().usage_count, usage);
                assert_eq!(std::fs::read(&path).unwrap(), before);
            }
        });
        window.render_frame(cx);
        reveal(window, "prompt-variable-confirm", cx);
        window.click("prompt-variable-confirm", cx);
        assert_eq!(
            view.read(cx).data.prompts.get(first).unwrap().usage_count,
            usage + 1
        );
        assert!(window.find("prompt-library-list").visible());
        assert_eq!(
            view.read(cx).composer.read(cx).value().as_ref(),
            "Review agent fixture"
        );
        assert!(view.read(cx).prompt_fill.is_none());
        window.click("prompt-new-local", cx);
        window.click("prompt-editor-title", cx);
        window.input("Discard on close", cx);
        window.click("workbench-tool-close", cx);
        assert!(!view.read(cx).prompt_editor_open);
    })
    .unwrap();
    // Let the closed Dialog complete its native exit transition before
    // reopening (otherwise both retained animation layers share stable IDs).
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("workbench-prompts", cx);
        assert!(window.find("prompt-library-list").visible());
        assert!(window.try_find("prompt-library-editor").is_none());
        assert_eq!(
            view.read(cx).composer.read(cx).value().as_ref(),
            "Review agent fixture"
        );
        assert!(
            view.read(cx)
                .data
                .prompts
                .search("Discard on close")
                .unwrap()
                .is_empty()
        );
        assert!(view.read(cx).selection == Selection::Account(aid));
        assert!(view.read(cx).data.messages(aid).is_empty());
        assert!(view.read(cx).credentials.is_empty());
        assert!(view.read(cx).busy.is_empty());
    })
    .unwrap();
    let persisted = std::fs::read_to_string(path).unwrap();
    assert!(persisted.contains("New local template") && persisted.contains("Saved title"));
    assert!(!persisted.contains("Discard on close") && !persisted.contains("agent fixture"));
}

#[test]
fn native_settings_prompt_library_management_only() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(settings_prompt_exercise)
        .unwrap()
        .join()
        .unwrap();
}
fn settings_prompt_exercise() {
    use gpui_kit::Focusable as _;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let store = Store::new(path.clone()).lock().unwrap();
    let mut data = Snapshot::default();
    let mut a = Account::new(
        "Fixture direct",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    a.remote_profile = Some("fixture-direct-profile".into());
    a.remote_room = Some("fixture-direct-room".into());
    let direct = a.id;
    data.add_account(a).unwrap();
    let mut b = Account::new(
        "Fixture group bot",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    b.remote_profile = Some("fixture-group-profile".into());
    b.remote_room = Some("fixture-group-room".into());
    let member = b.id;
    data.add_account(b).unwrap();
    let group = data
        .create_owned_room("Fixture group", vec![member], conclave::RoomMode::Manual)
        .unwrap();
    let template = data
        .prompts
        .create(
            PromptDraft::new("Local template", "Local payload", None, None, None).unwrap(),
            1,
        )
        .unwrap();
    store.save(&data).unwrap();
    let original = std::fs::read(&path).unwrap();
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
            move |w, cx| {
                let view = cx.new(move |cx| View::new(store, data, w, cx));
                *capture.borrow_mut() = Some(view.clone());
                view
            },
        )
    });
    cx.run_until_parked();
    let handle = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = cell.borrow_mut().take().unwrap();
    let insert = SharedString::from(format!("prompt-insert-{template}"));
    // Start with an empty selected direct draft. Native search selects the
    // exact General Settings item, rather than fake sidebar or modal controls.
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click(SharedString::from(format!("account-{direct}")), cx);
        w.click("app-settings-open", cx);
        crate::app_settings::click_settings_page(w, "General & Security", cx);
        let state = view.read(cx).app_settings_state.clone();
        state.read(cx).focus_handle(cx).focus(w, cx);
        w.input("prompt library", cx);
        w.render_frame(cx);
        assert!(w.find("settings-prompt-library").visible());
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.click("settings-prompt-library", cx);
        w.render_frame(cx);
        assert!(w.find("prompt-library-list").visible());
        assert_eq!(w.find(insert.clone()).disabled(), Some(true));
        let pin = view.read(cx).prompt_row_pin(template, cx).unwrap();
        view.update(cx, |v, cx| v.prompt_insert(&pin, w, cx));
        assert!(view.read(cx).composer.read(cx).value().is_empty());
        assert_eq!(std::fs::read(&path).unwrap(), original);
        assert_eq!(
            view.read(cx)
                .data
                .prompts
                .get(template)
                .unwrap()
                .usage_count,
            0
        );
        w.click("prompt-new-local", cx);
        w.click("prompt-editor-title", cx);
        w.input("Managed from Settings", cx);
        w.click("prompt-editor-body", cx);
        w.input("Local template only", cx);
        reveal(w, "prompt-save-local", cx);
        w.click("prompt-save-local", cx);
        assert!(w.find("prompt-library-list").visible());
        assert_eq!(
            view.read(cx)
                .data
                .prompts
                .search("Managed from Settings")
                .unwrap()
                .len(),
            1
        );
        w.click("workbench-tool-close", cx);
    })
    .unwrap();
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    // Keep Settings and exact query on close; a later direct draft remains
    // untouched even when a local management dialog is opened and closed.
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(view.read(cx).app_settings_open);
        assert_eq!(
            view.read(cx).app_settings_state.read(cx).query(cx).as_ref(),
            "prompt library"
        );
        view.update(cx, |v, cx| {
            v.composer
                .update(cx, |i, cx| i.set_value("Preserved local draft", w, cx));
            cx.notify();
        });
        w.click("settings-prompt-library", cx);
        w.render_frame(cx);
        assert!(w.find("prompt-library-list").visible());
        w.click("workbench-tool-close", cx);
    })
    .unwrap();
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(
            view.read(cx).composer.read(cx).value().as_ref(),
            "Preserved local draft"
        );
        w.click("app-settings-back", cx);
        assert!(!view.read(cx).app_settings_open);
        view.update(cx, |v, cx| {
            v.composer.update(cx, |i, cx| i.set_value("", w, cx));
            cx.notify();
        });
        w.click(SharedString::from(format!("room-{group}")), cx);
        view.update(cx, |v, cx| {
            v.group_watch = None;
            cx.notify();
        });
        assert!(view.read(cx).selection == Selection::Room(group));
        w.click("app-settings-open", cx);
        crate::app_settings::click_settings_page(w, "General & Security", cx);
        let state = view.read(cx).app_settings_state.clone();
        state.read(cx).focus_handle(cx).focus(w, cx);
        w.input("prompt library", cx);
        w.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    let mut stale_settings_pin = None;
    cx.update_window(handle, |_, w, cx| {
        w.click("settings-prompt-library", cx);
        w.render_frame(cx);
        assert_eq!(w.find(insert.clone()).disabled(), Some(true));
        let saved = std::fs::read(&path).unwrap();
        let pin = view.read(cx).prompt_row_pin(template, cx).unwrap();
        view.update(cx, |v, cx| v.prompt_insert(&pin, w, cx));
        stale_settings_pin = Some(pin);
        assert!(view.read(cx).composer.read(cx).value().is_empty());
        assert_eq!(std::fs::read(&path).unwrap(), saved);
        let settings = view.read(cx).app_settings_state.clone();
        settings.update(cx, |s, cx| s.set_query("appearance", w, cx));
        w.render_frame(cx);
        assert!(w.try_find("prompt-library-list").is_none());
    })
    .unwrap();
    cx.run_until_parked();
    // Returning to the old query after a distinct native event does not
    // revive an old management origin or permit destructive local actions.
    cx.update_window(handle, |_, w, cx| {
        let settings = view.read(cx).app_settings_state.clone();
        settings.update(cx, |s, cx| s.set_query("prompt library", w, cx));
        w.render_frame(cx);
        assert!(w.try_find("prompt-library-list").is_none());
        let before = std::fs::read(&path).unwrap();
        view.update(cx, |v, cx| {
            v.prompt_pin_row(stale_settings_pin.as_ref().unwrap(), true, cx)
        });
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert!(!view.read(cx).data.prompts.get(template).unwrap().pinned);
        w.click("workbench-tool-close", cx);
        assert!(view.read(cx).app_settings_open);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|app| {
        let v = view.read(app);
        assert!(v.busy.is_empty() && v.dot_live.is_none() && v.dot_watch.is_none());
        assert!(v.data.messages(direct).is_empty() && v.data.messages(member).is_empty());
    });
}

#[test]
fn native_prompt_library_exact_row_actions() {
    std::thread::Builder::new()
        .name("prompt-row-scope-fixture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_prompt_row_actions)
        .unwrap()
        .join()
        .unwrap();
}
fn exercise_prompt_row_actions() {
    use super::prompt_actions::RowPin;
    use conclave::{Id, RoomMode};
    use gpui_kit::{Context, Focusable as _, Window};
    fn reject_stale(v: &mut View, pin: &Rc<RowPin>, w: &mut Window, cx: &mut Context<View>) {
        let before = std::fs::read(v.store.path()).unwrap();
        let templates = v.data.prompts.clone();
        let composer = v.composer.read(cx).value().to_string();
        let review = v.prompt_delete_review.as_ref().map(|r| r.id());
        v.prompt_insert(pin, w, cx);
        v.prompt_begin_edit(pin, w, cx);
        v.prompt_pin_row(pin, true, cx);
        v.begin_prompt_delete(pin, cx);
        assert!(!v.prompt_editor_open && v.prompt_fill.is_none());
        assert_eq!(v.prompt_delete_review.as_ref().map(|r| r.id()), review);
        assert_eq!(v.data.prompts, templates);
        assert_eq!(v.composer.read(cx).value().as_ref(), composer);
        assert_eq!(std::fs::read(v.store.path()).unwrap(), before);
    }
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let mut ids = Vec::new();
    for name in ["Direct fixture", "Group member A", "Group member B"] {
        let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some(format!("fixture-profile-{}", a.id));
        a.remote_room = Some(format!("fixture-room-{}", a.id));
        ids.push(a.id);
        data.add_account(a).unwrap();
    }
    let [direct, a, b]: [Id; 3] = ids.try_into().unwrap();
    let group = data
        .create_owned_room("Group fixture", vec![a, b], RoomMode::Manual)
        .unwrap();
    let draft = |title: &str, body: &str| PromptDraft::new(title, body, None, None, None).unwrap();
    let first = data
        .prompts
        .create(draft("Alpha row", "Old alpha"), 1)
        .unwrap();
    let second = data
        .prompts
        .create(draft("Beta row", "Exact beta"), 1)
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
                    size: size(px(1440.), px(1000.)),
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
    let handle = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = cell.borrow_mut().take().unwrap();
    let button = |prefix: &str, id| SharedString::from(format!("{prefix}-{id}"));
    let mut old_dialog = None;
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click(button("account", direct), cx);
        w.click("workbench-prompts", cx);
        let old = view.read(cx).prompt_row_pin(first, cx).unwrap();
        view.update(cx, |v, cx| {
            v.data
                .prompts
                .update(
                    first,
                    draft("Alpha changed", "Current alpha"),
                    conclave::now_ms(),
                )
                .unwrap();
            v.store.save(&v.data).unwrap();
            reject_stale(v, &old, w, cx);
        });
        w.render_frame(cx);
        let before_pin = view.read(cx).prompt_row_pin(first, cx).unwrap();
        w.click(button("prompt-pin", first), cx);
        assert!(view.read(cx).data.prompts.get(first).unwrap().pinned);
        view.update(cx, |v, cx| reject_stale(v, &before_pin, w, cx));
        w.render_frame(cx);
        w.click(button("prompt-delete", first), cx);
        let r1 = view.read(cx).prompt_delete_review.as_ref().unwrap().id();
        w.click(button("prompt-delete-cancel", first), cx);
        w.click(button("prompt-delete", first), cx);
        let r2 = view.read(cx).prompt_delete_review.as_ref().unwrap().id();
        assert_ne!(r1, r2);
        view.update(cx, |v, cx| {
            let before = std::fs::read(v.store.path()).unwrap();
            v.confirm_prompt_delete(r1, cx);
            v.cancel_prompt_delete(r1, cx);
            assert_eq!(v.prompt_delete_review.as_ref().unwrap().id(), r2);
            assert_eq!(std::fs::read(v.store.path()).unwrap(), before);
        });
        w.render_frame(cx);
        w.click(button("prompt-delete", second), cx);
        let r3 = view.read(cx).prompt_delete_review.as_ref().unwrap().id();
        view.update(cx, |v, cx| {
            let before = std::fs::read(v.store.path()).unwrap();
            v.confirm_prompt_delete(r2, cx);
            v.cancel_prompt_delete(r2, cx);
            assert_eq!(v.prompt_delete_review.as_ref().unwrap().id(), r3);
            assert_eq!(std::fs::read(v.store.path()).unwrap(), before);
        });
        w.render_frame(cx);
        w.click(button("prompt-delete-cancel", second), cx);
        w.click(button("prompt-delete", first), cx);
        let r4 = view.read(cx).prompt_delete_review.as_ref().unwrap().id();
        view.update(cx, |v, cx| {
            v.data
                .prompts
                .update(
                    first,
                    draft("Alpha newest", "Newest alpha"),
                    conclave::now_ms(),
                )
                .unwrap();
            v.store.save(&v.data).unwrap();
            let before = std::fs::read(v.store.path()).unwrap();
            v.confirm_prompt_delete(r4, cx);
            assert_eq!(v.prompt_delete_review.as_ref().unwrap().id(), r4);
            assert_eq!(
                v.data.prompts.get(first).unwrap().draft.body,
                "Newest alpha"
            );
            assert_eq!(std::fs::read(v.store.path()).unwrap(), before);
        });
        w.render_frame(cx);
        w.click(button("prompt-delete", first), cx);
        let r5 = view.read(cx).prompt_delete_review.as_ref().unwrap().id();
        assert_ne!(r4, r5);
        // Real keyboard traversal and Enter on the exact current reviewed row.
        let focus = view.read(cx).prompt_query.read(cx).focus_handle(cx);
        focus.focus(w, cx);
        w.render_frame(cx);
        let confirm = button("prompt-delete-confirm", first);
        for _ in 0..32 {
            if w.find(confirm.clone()).focused() == Some(true) {
                break;
            }
            w.press("tab", cx);
        }
        assert_eq!(w.find(confirm).focused(), Some(true));
        w.press("enter", cx);
        assert!(view.read(cx).data.prompts.get(first).is_err());
        assert!(view.read(cx).data.prompts.get(second).is_ok());
        assert!(view.read(cx).prompt_delete_review.is_none());
        old_dialog = Some(view.read(cx).prompt_row_pin(second, cx).unwrap());
        w.click("workbench-tool-close", cx);
    })
    .unwrap();
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("workbench-prompts", cx);
        view.update(cx, |v, cx| {
            reject_stale(v, old_dialog.as_ref().unwrap(), w, cx)
        });
        let old_generation = view.read(cx).prompt_row_pin(second, cx).unwrap();
        view.update(cx, |v, cx| {
            // A synthetic credential exists only during this synchronous
            // assertion; no worker, transport or actual account is started.
            v.credentials
                .set(direct, "local-fixture-only".into())
                .unwrap();
            reject_stale(v, &old_generation, w, cx);
            v.credentials.remove(direct);
            assert!(v.credentials.is_empty() && v.busy.is_empty());
        });
        w.render_frame(cx);
        w.click(button("prompt-edit", second), cx);
        assert!(view.read(cx).prompt_editor_open);
        view.update(cx, |v, cx| {
            v.data
                .prompts
                .update(
                    second,
                    draft("Beta newest", "Exact beta newest"),
                    conclave::now_ms(),
                )
                .unwrap();
            v.store.save(&v.data).unwrap();
            let before = std::fs::read(v.store.path()).unwrap();
            let editor_pin = v.prompt_editor_pin(cx).unwrap();
            v.prompt_save(&editor_pin, w, cx);
            assert!(v.prompt_editor_open);
            assert_eq!(
                v.data.prompts.get(second).unwrap().draft.body,
                "Exact beta newest"
            );
            assert_eq!(std::fs::read(v.store.path()).unwrap(), before);
        });
        w.render_frame(cx);
        reveal(w, "prompt-reset-local", cx);
        w.click("prompt-reset-local", cx);
        w.click("workbench-tool-close", cx);
    })
    .unwrap();
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click(button("room", group), cx);
        view.update(cx, |v, cx| {
            v.group_watch = None;
            cx.notify();
        });
        w.click("workbench-prompts", cx);
        let old_roster = view.read(cx).prompt_row_pin(second, cx).unwrap();
        view.update(cx, |v, cx| {
            v.data.add_owned_member(group, direct).unwrap();
            v.store.save(&v.data).unwrap();
            reject_stale(v, &old_roster, w, cx);
        });
        w.render_frame(cx);
        let usage = view.read(cx).data.prompts.get(second).unwrap().usage_count;
        w.click(button("prompt-insert", second), cx);
        let v = view.read(cx);
        assert_eq!(v.composer.read(cx).value().as_ref(), "Exact beta newest");
        assert_eq!(v.data.prompts.get(second).unwrap().usage_count, usage + 1);
        assert!(v.data.rooms[0].messages.is_empty() && v.data.rooms[0].queue.is_empty());
        assert!(v.busy.is_empty() && v.credentials.is_empty());
    })
    .unwrap();
    cx.run_until_parked();
    let image = cx
        .capture_screenshot(handle)
        .expect("actual prompt row action frame");
    assert!(image.pixels().any(|p| p.0 != image.get_pixel(0, 0).0));
    println!(
        "Prompt row witness: revision/dialog/generation/group roster stale actions rejected; exact delete review pointer and keyboard; local-only insertion."
    );
}
