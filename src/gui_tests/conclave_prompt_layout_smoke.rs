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
    for _ in 0..12 {
        if window.try_find(id.clone()).is_some_and(|e| e.visible()) {
            return;
        }
        window.scroll(
            "workbench-tool-dialog",
            ScrollDelta::Pixels(point(px(0.), px(-140.))),
            cx,
        );
    }
    assert!(window.find(id).visible());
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
        reveal(window, "prompt-variable-confirm", cx);
        window.click("prompt-variable-confirm", cx);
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
