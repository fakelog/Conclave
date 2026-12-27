//! Synthetic structural preview with actual GPUI offscreen pointer events.
use super::{DotPane, Selection, View, WorkbenchPage};
use conclave::{Account, Delivery, Message, Provider, Role, RoomMode, Snapshot, Store};
use gpui_kit::{
    AppContext as _, Bounds, Entity, ScrollDelta, SharedString, WindowBounds, WindowOptions, point,
    px, size,
    test::{TestQueryExt, TestWindowExt},
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[test]
fn responsive_workbench_layout_offscreen() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            for (width, height) in [(1440., 900.), (1024., 768.)] {
                exercise(width, height);
            }
        })
        .unwrap()
        .join()
        .unwrap()
}

fn exercise(width: f32, height: f32) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let mut ids = Vec::new();
    for (name, suffix) in [
        ("Research assistant", "research"),
        ("Project coordinator", "coord"),
        ("Code reviewer", "code"),
    ] {
        let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some(format!("fixture-profile-{suffix}"));
        a.remote_room = Some(format!("fixture-room-{suffix}"));
        ids.push(a.id);
        data.add_account(a).unwrap();
    }
    let local = Account::new(
        "Deferred provider",
        Provider::Hermes,
        Provider::Hermes.default_url(),
        Provider::Hermes.default_model(),
    )
    .unwrap();
    let local_id = local.id;
    data.add_account(local).unwrap();
    let direct = ids[0];
    let room = data
        .create_owned_room("Release planning", vec![ids[1], ids[2]], RoomMode::Manual)
        .unwrap();
    for (role, body) in [
        (
            Role::User,
            "Please prepare a concise summary of the local review checklist.",
        ),
        (
            Role::Assistant,
            "Here is the draft checklist:\n\n- Verify each input and expected result.\n- Record any unresolved questions.\n- Keep the final review local until you approve sharing.",
        ),
        (
            Role::User,
            "Thanks. Keep the next step focused on the interface.",
        ),
        (
            Role::Assistant,
            "Understood. I will separate navigation, conversation and local tools so the main chat stays readable.",
        ),
    ] {
        data.append(
            direct,
            Message::new(role, body.into(), None, Delivery::Accepted).unwrap(),
        )
        .unwrap();
    }
    store.save(&data).unwrap();
    let before = std::fs::read(store.path()).unwrap();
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
    let capture_frame = |cx: &mut gpui_kit::HeadlessAppContext, suffix: &str| {
        cx.advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| w.render_frame(cx))
            .unwrap();
        let image = cx.capture_screenshot(handle).expect("actual GPUI frame");
        assert!(image.pixels().any(|p| p.0 != image.get_pixel(0, 0).0));
        if let Ok(root) = std::env::var("CONCLAVE_LAYOUT_SCREENSHOT_DIR") {
            image
                .save(format!(
                    "{root}/layout-{}x{}-{suffix}.png",
                    width as u32, height as u32
                ))
                .unwrap();
        }
        println!(
            "Actual GPUI logical {width}x{height}, screenshot {}x{} ({suffix})",
            image.width(),
            image.height()
        );
    };
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click(SharedString::from(format!("account-{direct}")), cx);
        view.update(cx, |v, cx| {
            v.dot_pane = DotPane::Chat;
            cx.notify()
        });
        w.render_frame(cx);
        assert!(view.read(cx).selection == Selection::Account(direct));
        assert_eq!(view.read(cx).workbench_page, WorkbenchPage::Chat);
        for id in [
            "dot-pane-Chat",
            "workbench-category-Overview",
            "workbench-category-Memory",
            "workbench-category-Pages",
            "workbench-prompts",
            "workbench-context",
            "workbench-export",
            "app-settings-open",
            "dot-chat-connect",
            "direct-search-toggle",
            "toggle-inspector",
        ] {
            assert!(w.find(id).visible(), "{width}: {id}");
        }
        for id in [
            "workbench-category-Workspace",
            "workbench-category-Advanced",
            "read-context",
            "review-transcript-html",
            "vault-open",
            "appearance-dark",
        ] {
            assert!(w.try_find(id).is_none(), "{width}: hidden {id}");
        }
    })
    .unwrap();
    capture_frame(&mut cx, "chat");
    cx.update_window(handle, |_, w, cx| {
        w.click("collapse-workbench-section", cx);
        assert!(w.try_find("open-dot-outbox").is_none());
        w.click("collapse-workbench-section", cx);
        w.click("workbench-category-Memory", cx);
        assert!(w.find("dot-memory-count").visible());
        w.click("workbench-category-Pages", cx);
        assert!(w.find("dot-library-read").visible());
        crate::reveal_inspector_section(w, "dot-pane-Media", cx);
        crate::open_inspector_section(w, "dot-pane-Media", cx);
        assert!(
            w.try_find("dot-prepare-image").is_some(),
            "Media section exists"
        );
        let mut scroll_steps = 0;
        while !w.find("dot-prepare-image").visible() && scroll_steps < 12 {
            w.scroll(
                "workbench-scroll",
                ScrollDelta::Pixels(point(px(0.), px(-180.))),
                cx,
            );
            scroll_steps += 1;
        }
        assert!(
            w.find("dot-prepare-image").visible(),
            "Media prepare is reachable by actual scroll"
        );
        assert!(
            w.find("workbench-category-Overview").visible(),
            "category header stays fixed when body scrolls"
        );
        println!(
            "Media prepare reached at {width}x{height} after {scroll_steps} actual scroll steps"
        );
        if scroll_steps > 0 {
            w.scroll(
                "workbench-scroll",
                ScrollDelta::Pixels(point(px(0.), px(2160.))),
                cx,
            );
        }
    })
    .unwrap();
    cx.update_window(handle, |_, w, cx| {
        w.click("workbench-prompts", cx);
        w.render_frame(cx);
        assert!(w.find("workbench-tool-dialog").visible());
        assert!(w.find("prompt-library-list").visible());
        assert!(w.try_find("prompt-save-local").is_none());
        w.click("prompt-new-local", cx);
        assert!(w.find("prompt-library-editor").visible());
        assert!(w.try_find("prompt-library-list").is_none());
        for _ in 0..12 {
            if w.find("prompt-reset-local").visible() {
                break;
            }
            w.scroll(
                "workbench-tool-dialog",
                ScrollDelta::Pixels(point(px(0.), px(-140.))),
                cx,
            );
        }
        assert!(w.find("prompt-reset-local").visible());
        w.click("prompt-reset-local", cx);
        w.click("workbench-tool-close", cx);
        assert!(view.read(cx).workbench_tool.is_none());
    })
    .unwrap();
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(
            w.try_find("workbench-tool-close").is_none(),
            "dialog exit completed"
        );
        w.click("workbench-context", cx);
        w.render_frame(cx);
        assert!(w.find("read-context").visible());
        w.click("workbench-tool-close", cx);
        assert!(view.read(cx).workbench_tool.is_none());
    })
    .unwrap();
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(
            w.try_find("workbench-tool-close").is_none(),
            "dialog exit completed"
        );
        w.click("workbench-export", cx);
        w.render_frame(cx);
        assert!(
            view.read(cx).workbench_tool.is_none(),
            "header opens menu, not a dialog"
        );
    })
    .unwrap();
    capture_frame(&mut cx, "export-menu");
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let html = w
            .find_all_by_label("Review private HTML export")
            .into_iter()
            .find(|item| item.role() == Some(gpui_kit::Role::MenuItem))
            .expect("exact HTML menu item");
        assert!(html.visible());
        w.within("popup-menu")
            .click(html.path().last().unwrap().clone(), cx);
        w.render_frame(cx);
        w.render_frame(cx);
        assert!(w.find("review-transcript-html").visible());
        assert!(w.try_find("read-context").is_none());
    })
    .unwrap();
    capture_frame(&mut cx, "export");
    cx.update_window(handle, |_, w, cx| {
        w.click("workbench-tool-close", cx);
        assert!(view.read(cx).workbench_tool.is_none());
    })
    .unwrap();
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(
            w.try_find("workbench-tool-close").is_none(),
            "dialog exit completed"
        );
        // Open an actual standard menu and drive Copy via the native
        // menu keyboard selection. No dialog or filesystem action expected.
        w.click("workbench-export", cx);
        w.render_frame(cx);
        let labels = w
            .find_all_by_role(gpui_kit::Role::MenuItem)
            .into_iter()
            .filter_map(|row| row.label().map(str::to_owned))
            .collect::<Vec<_>>();
        assert_eq!(
            labels,
            vec![
                "Export as Markdown (.md)",
                "Export as JSON (.json)",
                "Copy as Markdown",
                "Review private HTML export"
            ]
        );
        w.press("down", cx);
        w.press("down", cx);
        w.press("down", cx);
        w.press("enter", cx);
        w.render_frame(cx);
        assert!(view.read(cx).status.contains("copied as Markdown"));
        assert!(view.read(cx).workbench_tool.is_none());
        assert!(
            cx.read_from_clipboard()
                .and_then(|item| item.text())
                .unwrap()
                .contains("local review checklist")
        );
        w.click("workbench-export", cx);
        w.render_frame(cx);
        w.press("escape", cx);
        w.render_frame(cx);
        assert!(view.read(cx).workbench_tool.is_none());
        assert!(w.find_all_by_role(gpui_kit::Role::MenuItem).is_empty());
        w.click("workbench-export", cx);
        w.render_frame(cx);
        let md = w.find_by_label("Export as Markdown (.md)");
        w.within("popup-menu")
            .click(md.path().last().unwrap().clone(), cx);
        w.render_frame(cx);
        assert!(w.find("save-transcript").visible());
        assert!(w.try_find("review-transcript-html").is_none());
        let md_path = dir.path().join("selected.md");
        view.update(cx, |v, cx| {
            v.export_path.update(cx, |input, cx| {
                input.set_value(md_path.display().to_string(), w, cx)
            })
        });
        w.render_frame(cx);
        assert!(!md_path.exists());
        w.click("save-transcript", cx);
        assert!(
            std::fs::read_to_string(&md_path)
                .unwrap()
                .contains("local review checklist")
        );
        w.click("workbench-tool-close", cx);
        assert!(view.read(cx).workbench_tool.is_none());
    })
    .unwrap();
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.try_find("save-transcript").is_none());
        w.click("workbench-export", cx);
        w.render_frame(cx);
        let json = w.find_by_label("Export as JSON (.json)");
        w.within("popup-menu")
            .click(json.path().last().unwrap().clone(), cx);
        w.render_frame(cx);
        let json_path = dir.path().join("selected.json");
        let changed_path = dir.path().join("changed.json");
        view.update(cx, |v, cx| {
            v.export_path.update(cx, |input, cx| {
                input.set_value(json_path.display().to_string(), w, cx)
            })
        });
        w.render_frame(cx);
        assert!(w.find("review-transcript-json").visible());
        assert!(w.try_find("review-transcript-html").is_none());
        w.click("review-transcript-json", cx);
        w.render_frame(cx);
        assert!(view.read(cx).json_export_review.is_some());
        assert!(!json_path.exists());
        view.update(cx, |v, cx| {
            v.export_path.update(cx, |input, cx| {
                input.set_value(changed_path.display().to_string(), w, cx)
            })
        });
        w.render_frame(cx);
        // If preview makes the dialog scroll at this size, scroll its exact
        // owner, not the conversation behind the modal.
        if !w.find("confirm-transcript-json").visible() {
            w.scroll(
                "workbench-tool-dialog",
                ScrollDelta::Pixels(point(px(0.), px(-240.))),
                cx,
            );
        }
        w.click("confirm-transcript-json", cx);
        assert!(!json_path.exists() && !changed_path.exists());
        assert!(view.read(cx).json_export_review.is_none());
        view.update(cx, |v, cx| {
            v.export_path.update(cx, |input, cx| {
                input.set_value(json_path.display().to_string(), w, cx)
            })
        });
        w.render_frame(cx);
        if !w.find("review-transcript-json").visible() {
            w.scroll(
                "workbench-tool-dialog",
                ScrollDelta::Pixels(point(px(0.), px(300.))),
                cx,
            );
        }
        w.click("review-transcript-json", cx);
        w.render_frame(cx);
        let expected = view
            .read(cx)
            .json_export_review
            .as_ref()
            .unwrap()
            .json()
            .to_owned();
        if !w.find("confirm-transcript-json").visible() {
            w.scroll(
                "workbench-tool-dialog",
                ScrollDelta::Pixels(point(px(0.), px(-240.))),
                cx,
            );
        }
        w.click("confirm-transcript-json", cx);
        assert_eq!(std::fs::read_to_string(&json_path).unwrap(), expected);
        let doc: serde_json::Value = serde_json::from_str(&expected).unwrap();
        assert_eq!(doc["schemaVersion"], 2);
        assert_eq!(doc["kind"], "bot");
        assert!(expected.contains("local review checklist"));
        w.click("workbench-tool-close", cx);
        assert!(view.read(cx).workbench_tool.is_none());
    })
    .unwrap();
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.try_find("confirm-transcript-json").is_none());
        w.click("app-settings-open", cx);
        crate::app_settings::click_settings_page(w, "Password Vault", cx);
        assert!(w.find("vault-open").visible());
        crate::app_settings::click_settings_page(w, "General & Security", cx);
        assert!(w.find("appearance-dark").visible());
        assert!(w.try_find("review-transcript-html").is_none());
    })
    .unwrap();
    capture_frame(&mut cx, "settings");
    cx.update_window(handle, |_, w, cx| {
        w.click("app-settings-back", cx);
        assert!(!view.read(cx).app_settings_open);
        w.click(SharedString::from(format!("room-{room}")), cx);
        assert_eq!(view.read(cx).workbench_page, WorkbenchPage::Chat);
        assert!(w.find("group-members-workbench").visible());
        assert!(w.find("observe-group").visible());
        assert!(w.try_find("workbench-category-Memory").is_none());
        assert!(w.try_find("workbench-category-Advanced").is_none());
        assert!(w.try_find("vault-open").is_none());
        assert!(view.read(cx).busy.is_empty());
        assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), before);
    })
    .unwrap();
    capture_frame(&mut cx, "group");
    // Visibility-only regressions. No action here contacts any provider.
    cx.update_window(handle, |_, w, cx| {
        w.click(SharedString::from(format!("account-{direct}")), cx);
        // Simulate the already-open Native surface to check the target
        // transition independently from advanced category navigation.
        view.update(cx, |v, cx| {
            v.dot_pane = DotPane::Native;
            cx.notify();
        });
        w.render_frame(cx);
        w.click(SharedString::from(format!("account-{local_id}")), cx);
        assert!(view.read(cx).dot_pane == DotPane::Chat);
        assert!(view.read(cx).selection == Selection::Account(local_id));
        assert_eq!(view.read(cx).workbench_page, WorkbenchPage::Chat);
        // Modal opens above the unchanged Settings surface, not instead of it.
        w.click("app-settings-open", cx);
        w.click("app-settings-manage", cx);
        w.click("app-settings-new-bot", cx);
        assert!(view.read(cx).app_settings_open && view.read(cx).adding);
        assert!(w.find("add-bot-dialog").visible());
        assert!(w.find("cancel-add").visible());
        let unchanged = std::fs::read(view.read(cx).store.path()).unwrap();
        let account_count = view.read(cx).data.accounts.len();
        view.update(cx, |v, cx| {
            v.add_secret.update(cx, |i, cx| {
                i.set_value("synthetic new-account draft", w, cx)
            });
        });
        w.click("cancel-add", cx);
        assert!(!view.read(cx).adding && view.read(cx).add_dialog.is_none());
        assert!(view.read(cx).app_settings_open);
        assert!(view.read(cx).add_secret.read(cx).value().is_empty());
        w.click("app-settings-back", cx);
        // Sidebar entry enters the same dialog. Escape and actual close-X
        // clear the isolated credential without modifying prior account.
        w.click("add", cx);
        view.update(cx, |v, cx| {
            v.add_secret
                .update(cx, |i, cx| i.set_value("synthetic escape", w, cx));
        });
        w.press("escape", cx);
        assert!(!view.read(cx).adding && view.read(cx).add_dialog.is_none());
        assert!(view.read(cx).add_secret.read(cx).value().is_empty());
        w.click("add", cx);
        view.update(cx, |v, cx| {
            v.add_secret
                .update(cx, |i, cx| i.set_value("synthetic close X", w, cx));
        });
        w.click("close", cx);
        assert!(!view.read(cx).adding && view.read(cx).add_dialog.is_none());
        assert!(view.read(cx).add_secret.read(cx).value().is_empty());
        // An explicit keyboard navigation / direct route change may close
        // the dialog; normal pointer clicks underneath cannot select targets.
        w.click("add", cx);
        view.update(cx, |v, cx| {
            v.add_secret
                .update(cx, |i, cx| i.set_value("synthetic same route", w, cx));
            v.navigate(Selection::Account(local_id), w, cx);
        });
        assert!(!view.read(cx).adding && view.read(cx).add_dialog.is_none());
        assert!(view.read(cx).add_secret.read(cx).value().is_empty());
        assert!(view.read(cx).secret.read(cx).value().is_empty());
        assert_eq!(view.read(cx).data.accounts.len(), account_count);
        assert_eq!(
            std::fs::read(view.read(cx).store.path()).unwrap(),
            unchanged
        );
        w.click("app-settings-open", cx);
        w.click("new-room", cx);
        assert!(!view.read(cx).app_settings_open && view.read(cx).room_creating);
        assert!(w.find("create-room").visible());
        assert!(w.try_find("unlock").is_none());
        w.click(SharedString::from(format!("account-{local_id}")), cx);
        assert!(!view.read(cx).room_creating);
        // Add with old auxiliary page and hidden inspector: new account must
        // get its own default connection pane and visible workbench.
        view.update(cx, |v, cx| {
            v.workbench_page = WorkbenchPage::Export;
            v.inspector = false;
            cx.notify();
        });
        view.update(cx, |v, cx| {
            v.composer
                .update(cx, |i, cx| i.set_value("keep draft", w, cx))
        });
        w.click("add", cx);
        assert!(!view.read(cx).adding);
        assert_eq!(
            view.read(cx).composer.read(cx).value().as_ref(),
            "keep draft"
        );
        view.update(cx, |v, cx| {
            v.composer.update(cx, |i, cx| i.set_value("", w, cx))
        });
        w.click("add", cx);
        view.update(cx, |v, cx| {
            v.choose_provider(Provider::Dot, w, cx);
            v.name
                .update(cx, |i, cx| i.set_value("Local only new account", w, cx));
        });
        w.click("save-account", cx);
        assert!(!view.read(cx).adding && view.read(cx).inspector);
        assert_eq!(view.read(cx).workbench_page, WorkbenchPage::Chat);
        assert!(view.read(cx).dot_pane == DotPane::Settings);
        assert!(view.read(cx).busy.is_empty());
        assert!(view.read(cx).secret.read(cx).value().is_empty());
        assert!(view.read(cx).add_secret.read(cx).value().is_empty());
        assert_eq!(view.read(cx).data.accounts.len(), account_count + 1);
        assert!(view.read(cx).add_dialog.is_none());
    })
    .unwrap();
}
