//! Actual native Settings & accounts arrangement and routing at standard and
//! narrow desktop sizes. Synthetic local IDs only, no credentials or network.
use super::{DotPane, Selection, View};
use conclave::{Account, Provider, RoomMode, Snapshot, Store, room_ownership::RoomOwner};
use gpui_kit::{
    AppContext as _, Bounds, Entity, Focusable as _, SharedString, WindowBounds, WindowOptions, px,
    size, test::TestWindowExt,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[test]
fn settings_accounts_standard_layout_offscreen() {
    run(1440., 900., "CONCLAVE_SETTINGS_STANDARD_SCREENSHOT");
}
#[test]
fn settings_accounts_compact_layout_offscreen() {
    run(1024., 768., "CONCLAVE_SETTINGS_COMPACT_SCREENSHOT");
}
fn run(width: f32, height: f32, screenshot: &'static str) {
    std::thread::Builder::new()
        .name("conclave-settings-layout-fixture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || exercise(width, height, screenshot))
        .expect("settings fixture thread")
        .join()
        .expect("settings fixture completed");
}
fn exercise(width: f32, height: f32, screenshot: &str) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let mut ids = Vec::new();
    // Deliberately not inserted in the alphabetical/provider order.
    for (name, suffix, provider) in [
        ("Zulu direct", "direct", Provider::Dot),
        ("Local gateway", "local", Provider::Hermes),
        ("Alpha grouped", "grouped", Provider::Dot),
    ] {
        let mut a = Account::new(
            name,
            provider,
            provider.default_url(),
            provider.default_model(),
        )
        .unwrap();
        if provider == Provider::Dot {
            a.remote_profile = Some(format!("fixture-profile-{suffix}"));
            a.remote_room = Some(format!("fixture-room-{suffix}"));
        }
        ids.push(a.id);
        data.add_account(a).unwrap();
    }
    let (direct, gateway, member) = (ids[0], ids[1], ids[2]);
    let group = data
        .create_owned_room("Fixture coordination group", vec![member], RoomMode::Manual)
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
    let button = |prefix: &str, id| SharedString::from(format!("{prefix}-{id}"));
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("app-settings-open", cx);
        w.render_frame(cx);
        assert!(view.read(cx).app_settings_open);
        assert!(w.find("app-settings-back").visible());
        assert!(w.find("app-settings-accounts").visible());
        assert!(w.try_find("workbench-container").is_none());
        assert!(w.find("app-settings-manage").visible());
        assert!(w.find("app-settings-create-group").visible());
        assert!(w.try_find(button("app-account-row", member)).is_none());
        w.click("app-settings-manage", cx);
        w.render_frame(cx);
        // The center contains every actual local account, including a
        // group-owned one that intentionally has no separate sidebar DM.
        let first = w.find(button("app-account-row", member));
        let second = w.find(button("app-account-row", direct));
        assert!(first.visible() && second.visible());
        assert!(first.bounds().origin.y < second.bounds().origin.y);
        // Native Settings virtualizes group rows; not every account has to
        // be rendered in a compact viewport. Scroll via the real list or
        // use native search before selecting an offscreen account.
        if let Some(third) = w.try_find(button("app-account-row", gateway)) {
            assert!(second.bounds().origin.y < third.bounds().origin.y);
        }
        assert!(w.try_find(button("account", member)).is_none());
        for id in [direct, member] {
            assert!(w.find(button("app-account-open", id)).visible());
            assert!(w.find(button("app-account-settings", id)).visible());
        }
        assert!(
            view.read(cx)
                .data
                .accounts
                .iter()
                .all(|a| !view.read(cx).credentials.contains(a.id))
        );
        assert_eq!(
            view.read(cx).data.room_owner(member).unwrap(),
            RoomOwner::Group(group)
        );
    })
    .unwrap();
    cx.run_until_parked();
    let output = cx
        .capture_screenshot(handle)
        .expect("real WGPU settings overview");
    assert!(output.pixels().any(|p| p.0 != output.get_pixel(0, 0).0));
    if let Some(path) = std::env::var_os(screenshot) {
        output.save(path).unwrap();
    }
    let dimensions = output.dimensions();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let direct_pin = view.read(cx).settings_account_row_pin(direct, cx).unwrap();
        let state = view.read(cx).app_settings_state.clone();
        state.read(cx).focus_handle(cx).focus(w, cx);
        w.input("Local gateway", cx);
        w.render_frame(cx);
        assert_eq!(state.read(cx).query(cx).as_ref(), "Local gateway");
        assert!(w.find(button("app-account-row", gateway)).visible());
        assert!(w.try_find(button("app-account-row", member)).is_none());
        w.press("escape", cx);
        w.render_frame(cx);
        assert!(state.read(cx).query(cx).is_empty());
        // Custom account rows are native Kit SettingItems. Their visible
        // owning group and credential/action labels must be searchable by
        // the same exact keywords used by the action guard.
        w.input("Fixture coordination group", cx);
        w.render_frame(cx);
        assert!(w.find(button("app-account-row", member)).visible());
        assert!(w.try_find(button("app-account-row", direct)).is_none());
        assert!(w.try_find(button("app-account-row", gateway)).is_none());
        assert_eq!(
            w.find(button("app-account-open", member)).label(),
            Some("Open group for Alpha grouped")
        );
        assert_eq!(
            w.find(button("app-account-settings", member)).label(),
            Some("Settings for Alpha grouped")
        );
        view.update(cx, |v, cx| {
            v.app_settings_account_route(&direct_pin, false, w, cx)
        });
        assert!(view.read(cx).app_settings_open);
        assert!(view.read(cx).selection == Selection::Workspace);
        w.press("escape", cx);
        w.render_frame(cx);
        // Synthetic session credential only, not sent or persisted. Presence
        // is a local label, never a claim of verified provider login.
        view.update(cx, |v, cx| {
            v.credentials
                .set(direct, "fixture-private-session-secret".into())
                .unwrap();
            cx.notify();
        });
        w.render_frame(cx);
        w.input("Session credential present", cx);
        w.render_frame(cx);
        assert!(w.find(button("app-account-row", direct)).visible());
        assert!(w.try_find(button("app-account-row", member)).is_none());
        assert_eq!(
            w.find(button("app-account-clear", direct)).label(),
            Some("Clear session credential for Zulu direct")
        );
        w.press("escape", cx);
        w.render_frame(cx);
        w.input("Clear session credential", cx);
        w.render_frame(cx);
        assert!(w.find(button("app-account-clear", direct)).visible());
        assert!(w.try_find(button("app-account-row", member)).is_none());
        w.press("escape", cx);
        w.render_frame(cx);
        w.input("fixture-private-session-secret", cx);
        w.render_frame(cx);
        assert!(w.try_find(button("app-account-row", direct)).is_none());
        w.press("escape", cx);
        w.render_frame(cx);
        w.input("fixture-profile-direct", cx);
        w.render_frame(cx);
        assert!(w.try_find(button("app-account-row", direct)).is_none());
        w.press("escape", cx);
        w.render_frame(cx);
        view.update(cx, |v, cx| {
            v.credentials.remove(direct);
            v.data
                .accounts
                .iter_mut()
                .find(|a| a.id == gateway)
                .unwrap()
                .name = "Zulu direct".into();
            cx.notify();
        });
        w.render_frame(cx);
        w.input("Zulu direct", cx);
        w.render_frame(cx);
        let direct_label = format!("Settings for Zulu direct (ChatGPT Dot, local ID {direct})");
        let gateway_label = format!("Settings for Zulu direct (Hermes, local ID {gateway})");
        assert_eq!(
            w.find(button("app-account-settings", direct)).label(),
            Some(direct_label.as_str())
        );
        assert_eq!(
            w.find(button("app-account-settings", gateway)).label(),
            Some(gateway_label.as_str())
        );
        w.press("escape", cx);
        w.render_frame(cx);
        view.update(cx, |v, cx| {
            v.data
                .accounts
                .iter_mut()
                .find(|a| a.id == gateway)
                .unwrap()
                .name = "Local gateway".into();
            cx.notify();
        });
        w.render_frame(cx);
        assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
        // Search may have selected another page when no row matched; return
        // by the real native sidebar before the existing provider drilldown.
        crate::app_settings::click_settings_page(w, "Bot Connections", cx);
        w.click("app-settings-dot", cx);
        w.render_frame(cx);
        assert!(w.find(button("app-account-row", member)).visible());
        assert!(w.try_find(button("app-account-row", gateway)).is_none());
        w.click("app-settings-provider-back", cx);
        crate::app_settings::click_settings_page(w, "Password Vault", cx);
        for id in ["vault-open", "vault-save", "vault-lock"] {
            assert!(w.find(id).visible());
        }
        assert!(w.try_find("appearance-light").is_none());
        crate::app_settings::click_settings_page(w, "General & Security", cx);
        for id in ["appearance-light", "appearance-dark", "appearance-system"] {
            assert!(w.find(id).visible());
        }
        assert!(w.try_find("vault-open").is_none());
        crate::app_settings::click_settings_page(w, "Bot Connections", cx);
        w.render_frame(cx);
        w.click(button("app-account-open", direct), cx);
        w.render_frame(cx);
        assert!(!view.read(cx).app_settings_open);
        assert!(view.read(cx).selection == Selection::Account(direct));
        assert!(view.read(cx).dot_pane == DotPane::Chat);
        w.click("app-settings-open", cx);
        w.render_frame(cx);
        crate::app_settings::click_settings_page(w, "Bot Connections", cx);
        w.render_frame(cx);
        // Account Settings is not a send or implicit sign-in action.
        w.click(button("app-account-settings", direct), cx);
        w.render_frame(cx);
        assert!(view.read(cx).selection == Selection::Account(direct));
        assert!(view.read(cx).dot_pane == DotPane::Settings);
        assert!(view.read(cx).inspector);
        assert!(!view.read(cx).group_management);
        // A draft on the direct chat must survive an attempted settings
        // navigation into another account's group-management route.
        view.update(cx, |v, cx| {
            v.composer
                .update(cx, |i, cx| i.set_value("Synthetic unsent draft", w, cx));
            cx.notify();
        });
        w.render_frame(cx);
        w.click("app-settings-open", cx);
        w.render_frame(cx);
        crate::app_settings::click_settings_page(w, "Bot Connections", cx);
        w.render_frame(cx);
        w.click(button("app-account-settings", member), cx);
        w.render_frame(cx);
        assert!(view.read(cx).app_settings_open);
        assert!(view.read(cx).selection == Selection::Account(direct));
        assert!(view.read(cx).status.contains("draft"));
        assert_eq!(
            view.read(cx).composer.read(cx).value().as_ref(),
            "Synthetic unsent draft"
        );
        w.click("app-settings-back", cx);
        assert!(!view.read(cx).app_settings_open);
        view.update(cx, |v, cx| {
            v.composer.update(cx, |i, cx| i.set_value("", w, cx));
            cx.notify();
        });
        w.render_frame(cx);
        w.click("app-settings-open", cx);
        w.render_frame(cx);
        crate::app_settings::click_settings_page(w, "Bot Connections", cx);
        w.render_frame(cx);
        w.click(button("app-account-settings", member), cx);
        w.render_frame(cx);
        assert!(!view.read(cx).app_settings_open);
        assert!(view.read(cx).selection == Selection::Account(member));
        assert!(view.read(cx).group_management);
        assert!(view.read(cx).dot_pane == DotPane::Settings);
        assert!(w.find("return-to-owned-group").visible());
        assert!(
            w.try_find("send").is_none(),
            "group management must not expose DM Send"
        );
        w.click("return-to-owned-group", cx);
        w.render_frame(cx);
        assert!(view.read(cx).selection == Selection::Room(group));
        w.click("app-settings-open", cx);
        w.render_frame(cx);
        crate::app_settings::click_settings_page(w, "Bot Connections", cx);
        w.render_frame(cx);
        w.click(button("app-account-open", member), cx);
        w.render_frame(cx);
        assert!(view.read(cx).selection == Selection::Room(group));
        assert!(!view.read(cx).group_management);
        w.click("app-settings-open", cx);
        w.render_frame(cx);
        crate::app_settings::click_settings_page(w, "Bot Connections", cx);
        w.render_frame(cx);
        let state = view.read(cx).app_settings_state.clone();
        state.read(cx).focus_handle(cx).focus(w, cx);
        w.input("Local gateway", cx);
        w.render_frame(cx);
        w.click(button("app-account-settings", gateway), cx);
        w.render_frame(cx);
        assert!(view.read(cx).selection == Selection::Account(gateway));
        assert!(view.read(cx).inspector);
        assert!(!view.read(cx).group_management);
        w.click("app-settings-open", cx);
        w.render_frame(cx);
        w.click("app-settings-accounts", cx);
        assert!(view.read(cx).selection == Selection::Workspace);
        let v = view.read(cx);
        assert!(
            v.data
                .accounts
                .iter()
                .all(|a| !v.credentials.contains(a.id))
        );
        assert!(v.busy.is_empty() && v.dot_live.is_none() && v.dot_watch.is_none());
        assert!(
            v.data
                .accounts
                .iter()
                .all(|a| v.data.messages(a.id).is_empty())
        );
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
    })
    .unwrap();
    exercise_vault_scope(&mut cx, handle, &view, direct, &baseline);
    exercise_account_row_scope(&mut cx, handle, &view, direct, member, group, &baseline);
    // Optional actual screenshots of each native Settings page. Keep the
    // interactive fixture and capture together so no mock UI is substituted.
    if let Some(path) = std::env::var_os(screenshot) {
        let path = std::path::PathBuf::from(path);
        let stem = path.file_stem().unwrap().to_string_lossy();
        for (page, suffix) in [
            ("Overview", "overview"),
            ("ChatGPT Dot accounts", "dot"),
            ("Password Vault", "vault"),
            ("General & Security", "general"),
        ] {
            cx.update_window(handle, |_, w, app| {
                w.render_frame(app);
                if !view.read(app).app_settings_open {
                    w.click("app-settings-open", app);
                    w.render_frame(app);
                }
                crate::app_settings::click_settings_page(w, page, app);
            })
            .unwrap();
            cx.run_until_parked();
            let image = cx.capture_screenshot(handle).unwrap();
            assert_eq!(image.dimensions(), dimensions);
            image
                .save(path.with_file_name(format!("{stem}-{suffix}.png")))
                .unwrap();
        }
    }
    println!(
        "Settings accounts: actual sorted local list, group/direct Open and settings-only management, draft fence, vault/appearance reachable, sidebar Back/Workspace; physical {dimensions:?}; no credentials/network/persisted mutation"
    );
}

/// Native event/observer boundaries mirror separate real user input events.
/// No actual encrypted vault operation or provider connection is attempted.
fn exercise_vault_scope(
    cx: &mut gpui_kit::HeadlessAppContext,
    handle: gpui_kit::AnyWindowHandle,
    view: &Entity<View>,
    direct: conclave::Id,
    baseline: &[u8],
) {
    let input = cx.update(|app| view.read(app).vault_pass.clone());
    let open_vault = |cx: &mut gpui_kit::HeadlessAppContext| {
        cx.update_window(handle, |_, w, app| {
            w.render_frame(app);
            if !view.read(app).app_settings_open {
                w.click("app-settings-open", app);
            }
            crate::app_settings::click_settings_page(w, "Password Vault", app);
        })
        .unwrap();
        cx.run_until_parked();
    };
    open_vault(cx);
    let stale_pin = cx
        .update_window(handle, |_, w, app| {
            input.read(app).focus_handle(app).focus(w, app);
            w.input("synthetic-draft-only", app);
            assert!(!input.read(app).value().is_empty());
            view.read(app).app_settings_scope_pin(app)
        })
        .unwrap();
    cx.update_window(handle, |_, w, app| {
        crate::app_settings::click_settings_page(w, "General & Security", app);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, app| {
        assert!(input.read(app).value().is_empty());
        // Explicitly invoke the previous page's event; no hidden unlock/save
        // or local clear may start with an abandoned scope pin.
        view.update(app, |v, cx| {
            v.credentials
                .set(direct, "fixture-not-real".into())
                .unwrap();
            v.vault_action_from_settings(&stale_pin, true, w, cx);
            v.vault_action_from_settings(&stale_pin, false, w, cx);
            v.clear_session_credentials_from_settings(&stale_pin, cx);
            assert!(v.credentials.contains(direct));
            assert!(!v.vault_busy);
            assert!(!v.store.path().with_file_name("credentials.vault").exists());
        });
    })
    .unwrap();
    open_vault(cx);
    cx.update_window(handle, |_, w, app| {
        assert!(input.read(app).value().is_empty());
        input.read(app).focus_handle(app).focus(w, app);
        w.press("ctrl-z", app);
        assert!(
            input.read(app).value().is_empty(),
            "old text must not be undoable"
        );
        view.update(app, |v, cx| {
            assert!(v.vault_settings_visible(cx));
            assert!(v.app_settings_scope_pin(cx) != stale_pin);
            v.clear_session_credentials_from_settings(&stale_pin, cx);
            assert!(v.credentials.contains(direct));
        });
        w.render_frame(app);
        // Current actual Button still performs the existing fenced local
        // clear, using only a synthetic direct-account session value.
        w.click("vault-lock", app);
        assert!(!view.read(app).credentials.contains(direct));
        assert_eq!(
            std::fs::read(view.read(app).store.path()).unwrap(),
            baseline
        );
        input.read(app).focus_handle(app).focus(w, app);
        w.input("synthetic-search-draft", app);
        assert!(!input.read(app).value().is_empty());
        let state = view.read(app).app_settings_state.clone();
        state.read(app).focus_handle(app).focus(w, app);
        w.input("unlock", app);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, app| {
        // A query still showing the complete Vault workflow is not departure.
        assert!(view.read(app).vault_settings_visible(app));
        assert!(w.find("vault-open").visible());
        assert!(!input.read(app).value().is_empty());
        w.press("escape", app);
        w.input("Local gateway", app);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, app| {
        assert!(w.try_find("vault-open").is_none());
        assert!(input.read(app).value().is_empty());
        w.press("escape", app);
    })
    .unwrap();
    for exit in [
        "app-settings-back".to_owned(),
        format!("account-{direct}"),
        "new-room".into(),
    ] {
        open_vault(cx);
        cx.update_window(handle, |_, w, app| {
            input.read(app).focus_handle(app).focus(w, app);
            w.input("synthetic-abandoned-draft", app);
            assert!(!input.read(app).value().is_empty());
            w.click(SharedString::from(exit.clone()), app);
            assert!(!view.read(app).app_settings_open);
            assert!(input.read(app).value().is_empty());
        })
        .unwrap();
        cx.run_until_parked();
    }
    cx.update_window(handle, |_, w, app| {
        assert!(view.read(app).room_creating);
        w.click("workspace", app);
        let v = view.read(app);
        assert!(!v.room_creating && !v.app_settings_open);
        assert!(v.credentials.is_empty() && !v.vault_busy && v.busy.is_empty());
        assert!(!v.store.path().with_file_name("credentials.vault").exists());
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
    })
    .unwrap();
}

/// Invoke the four event handlers with the exact previously displayed row.
/// Any stale invocation must be a no-op before even opening a review.
fn assert_stale_row(
    v: &mut View,
    pin: &crate::app_settings::SettingsAccountRowPin,
    w: &mut gpui_kit::Window,
    cx: &mut gpui_kit::Context<View>,
) {
    assert!(!v.settings_account_row_current(pin, cx));
    let (selection, management) = (v.selection, v.group_management);
    v.app_settings_account_route(pin, false, w, cx);
    v.app_settings_account_route(pin, true, w, cx);
    v.open_account_rename(pin, w, cx);
    v.open_account_clear(pin, w, cx);
    assert!(v.app_settings_open && v.selection == selection && v.group_management == management);
    assert!(v.rename_dialog.is_none() && v.clear_account_dialog.is_none());
    assert!(v.busy.is_empty() && !v.vault_busy);
}

fn exercise_account_row_scope(
    cx: &mut gpui_kit::HeadlessAppContext,
    handle: gpui_kit::AnyWindowHandle,
    view: &Entity<View>,
    direct: conclave::Id,
    member: conclave::Id,
    group: conclave::Id,
    baseline: &[u8],
) {
    cx.update_window(handle, |_, w, app| {
        w.render_frame(app);
        w.click("app-settings-open", app);
        crate::app_settings::click_settings_page(w, "Bot Connections", app);
    })
    .unwrap();
    cx.run_until_parked();
    let old_page = cx.update(|app| {
        view.read(app)
            .settings_account_row_pin(direct, app)
            .unwrap()
    });
    cx.update_window(handle, |_, w, app| {
        crate::app_settings::click_settings_page(w, "Password Vault", app);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, app| {
        crate::app_settings::click_settings_page(w, "Bot Connections", app);
    })
    .unwrap();
    cx.run_until_parked();
    let old_query = cx
        .update_window(handle, |_, w, app| {
            view.update(app, |v, cx| assert_stale_row(v, &old_page, w, cx));
            let pin = view
                .read(app)
                .settings_account_row_pin(direct, app)
                .unwrap();
            let state = view.read(app).app_settings_state.clone();
            state.read(app).focus_handle(app).focus(w, app);
            w.input("Zulu direct", app);
            pin
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, app| {
        assert!(
            w.find(SharedString::from(format!("app-account-open-{direct}")))
                .visible()
        );
        w.press("escape", app);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, app| {
        view.update(app, |v, cx| {
            assert_stale_row(v, &old_query, w, cx);
            let original = v.data.clone();
            // The label was Open chat. A later group join must not route
            // this stale action to a different conversation.
            let direct_pin = v.settings_account_row_pin(direct, cx).unwrap();
            v.data.add_owned_member(group, direct).unwrap();
            assert_stale_row(v, &direct_pin, w, cx);
            v.data = original.clone();
            // Same group UUID after a leave/rejoin is a different member
            // epoch; stale Open group/management/review is not authorized.
            let member_pin = v.settings_account_row_pin(member, cx).unwrap();
            v.data.remove_owned_member(group, member).unwrap();
            assert_stale_row(v, &member_pin, w, cx);
            v.data.add_owned_member(group, member).unwrap();
            assert_stale_row(v, &member_pin, w, cx);
            v.data = original.clone();
            // Exact account labels/config and session generations are also
            // part of the displayed row, not just the local UUID.
            let renamed = v.settings_account_row_pin(direct, cx).unwrap();
            v.data.account_mut(direct).unwrap().name = "Different local label".into();
            assert_stale_row(v, &renamed, w, cx);
            v.data = original;
            v.credentials
                .set(direct, "fixture-not-real-one".into())
                .unwrap();
            let credential = v.settings_account_row_pin(direct, cx).unwrap();
            v.credentials
                .set(direct, "fixture-not-real-two".into())
                .unwrap();
            let generation = v.credentials.generation(direct);
            assert_stale_row(v, &credential, w, cx);
            assert_eq!(v.credentials.generation(direct), generation);
            v.credentials.remove(direct);
            cx.notify();
        });
        w.render_frame(app);
        // A newly rendered native row still routes to exactly its direct
        // account. This is an actual pointer event, not a direct handler call.
        w.click(
            SharedString::from(format!("app-account-open-{direct}")),
            app,
        );
        assert!(view.read(app).selection == Selection::Account(direct));
        assert!(!view.read(app).app_settings_open);
        w.click("workspace", app);
        let v = view.read(app);
        assert!(v.credentials.is_empty() && v.busy.is_empty());
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
    })
    .unwrap();
}

/// Exercise actual Vault page Save/Unlock buttons with only synthetic
/// credentials in a temporary workspace. An independently retained record
/// must not become available in this workspace; stale directory leases
/// must not start either operation against a replacement directory.
#[test]
fn native_vault_save_unlock_retains_sibling_records_and_refuses_replaced_workspace() {
    std::thread::Builder::new()
        .name("local-vault-save-unlock-fixture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_vault_save_unlock)
        .unwrap()
        .join()
        .unwrap();
}

fn exercise_vault_save_unlock() {
    use conclave::{Credentials, Id, vault::Vault};
    use std::collections::BTreeSet;

    const PASS: &str = "synthetic vault passphrase only";
    const SESSION_A: &str = "synthetic-session-a-not-real";
    const DORMANT_B: &str = "synthetic-dormant-b-not-real";
    const FOREIGN: &str = "synthetic-other-workspace-not-real";
    let root = tempfile::tempdir().unwrap();
    let live = root.path().join("live");
    let backup = root.path().join("backup");
    let path = live.join("workspace.json");
    let vault_path = live.join("credentials.vault");
    let store = Store::new(path.clone()).lock().unwrap();
    let mut data = Snapshot::default();
    let make = |name| Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    let first = make("Synthetic local account A");
    let second = make("Synthetic local account B");
    let (a, b) = (first.id, second.id);
    data.add_account(first).unwrap();
    data.add_account(second).unwrap();
    store.save(&data).unwrap();
    let baseline = std::fs::read(&path).unwrap();
    let foreign = Id::new_v4();
    let mut seeded = Credentials::default();
    seeded.set(b, DORMANT_B.into()).unwrap();
    seeded.set(foreign, FOREIGN.into()).unwrap();
    Vault::new(vault_path.clone())
        .save_session(PASS, seeded, &BTreeSet::from([b, foreign]))
        .unwrap();
    let seed_bytes = std::fs::read(&vault_path).unwrap();

    let cell = Rc::new(RefCell::new(None::<Entity<View>>));
    let capture = cell.clone();
    let mut cx = gpui_kit::HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(gpui_kit::assets::Assets),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(gpui_kit::init);
    let opening = cx.update(move |app| {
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
            app,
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
    let generation = cx.update(|app| {
        view.update(app, |v, cx| {
            assert!(v.selection == Selection::Workspace);
            v.credentials.set(a, SESSION_A.into()).unwrap();
            assert_eq!(v.credentials.len(), 1);
            cx.notify();
            v.credentials.generation(a).unwrap()
        })
    });
    cx.update_window(handle, |_, w, app| {
        w.render_frame(app);
        w.click("app-settings-open", app);
        crate::app_settings::click_settings_page(w, "Password Vault", app);
    })
    .unwrap();
    cx.run_until_parked();

    let entry = |cx: &mut gpui_kit::HeadlessAppContext, button: &'static str| {
        cx.update_window(handle, |_, w, app| {
            assert!(view.read(app).vault_settings_visible(app));
            let pass = view.read(app).vault_pass.clone();
            pass.update(app, |i, cx| i.set_value(PASS, w, cx));
            w.render_frame(app);
            assert!(w.find(button).visible());
            assert_ne!(w.find(button).disabled(), Some(true));
            w.click(button, app);
        })
        .unwrap();
        cx.run_until_parked();
    };

    entry(&mut cx, "vault-save");
    cx.update(|app| {
        let v = view.read(app);
        assert!(!v.vault_busy && v.busy.is_empty());
        assert!(v.status.contains("Encrypted vault saved"), "{}", v.status);
        assert!(v.vault_pass.read(app).value().is_empty());
        assert!(
            v.credentials
                .get(a)
                .is_some_and(|s| s.as_str() == SESSION_A)
        );
        assert_eq!(v.credentials.generation(a), Some(generation));
        assert_eq!(v.credentials.len(), 1);
        assert!(!v.credentials.contains(b) && !v.credentials.contains(foreign));
    });
    let saved_bytes = std::fs::read(&vault_path).unwrap();
    assert_ne!(seed_bytes, saved_bytes);
    for literal in [PASS, SESSION_A, DORMANT_B, FOREIGN] {
        assert!(
            !saved_bytes
                .windows(literal.len())
                .any(|p| p == literal.as_bytes())
        );
    }
    let retained = Vault::new(vault_path.clone()).open(PASS).unwrap();
    assert_eq!(retained.len(), 3);
    assert!(retained.get(a).is_some_and(|s| s.as_str() == SESSION_A));
    assert!(retained.get(b).is_some_and(|s| s.as_str() == DORMANT_B));
    assert!(retained.get(foreign).is_some_and(|s| s.as_str() == FOREIGN));
    drop(retained);

    cx.update_window(handle, |_, w, app| {
        w.render_frame(app);
        assert_ne!(w.find("vault-lock").disabled(), Some(true));
        w.click("vault-lock", app);
        assert!(view.read(app).credentials.is_empty());
    })
    .unwrap();
    assert_eq!(std::fs::read(&vault_path).unwrap(), saved_bytes);

    entry(&mut cx, "vault-open");
    cx.update(|app| {
        let v = view.read(app);
        assert!(!v.vault_busy && v.busy.is_empty());
        assert!(
            v.status.contains("Vault unlocked into session"),
            "{}",
            v.status
        );
        assert!(v.vault_pass.read(app).value().is_empty());
        assert_eq!(v.credentials.len(), 2);
        assert!(
            v.credentials
                .get(a)
                .is_some_and(|s| s.as_str() == SESSION_A)
        );
        assert!(
            v.credentials
                .get(b)
                .is_some_and(|s| s.as_str() == DORMANT_B)
        );
        assert!(!v.credentials.contains(foreign));
        assert_ne!(v.credentials.generation(a), Some(generation));
    });
    assert_eq!(std::fs::read(&vault_path).unwrap(), saved_bytes);
    assert_eq!(std::fs::read(&path).unwrap(), baseline);

    // The original workspace's live directory is displaced while the View
    // retains its cooperative lease. Neither stale GUI action may resolve
    // a new workspace's identically named vault or start asynchronous crypto.
    std::fs::rename(&live, &backup).unwrap();
    std::fs::create_dir(&live).unwrap();
    let sentinel = b"synthetic replacement directory sentinel";
    std::fs::write(&vault_path, sentinel).unwrap();
    for button in ["vault-save", "vault-open"] {
        entry(&mut cx, button);
        cx.update(|app| {
            let v = view.read(app);
            assert!(!v.vault_busy && v.busy.is_empty());
            assert!(v.status.starts_with("Vault:"), "{}", v.status);
            assert!(
                v.credentials
                    .get(a)
                    .is_some_and(|s| s.as_str() == SESSION_A)
            );
            assert!(
                v.credentials
                    .get(b)
                    .is_some_and(|s| s.as_str() == DORMANT_B)
            );
            assert_eq!(v.credentials.len(), 2);
        });
        assert_eq!(std::fs::read(&vault_path).unwrap(), sentinel);
        assert_eq!(
            std::fs::read(backup.join("credentials.vault")).unwrap(),
            saved_bytes
        );
        assert_eq!(
            std::fs::read(backup.join("workspace.json")).unwrap(),
            baseline
        );
        assert!(!path.exists());
    }
}

/// Vault Save does not replace session credentials. A successful save or a
/// rejected passphrase must leave the exact unsent local attachment review
/// intact when returning from Settings; no provider or portal is invoked.
#[test]
fn native_vault_save_preserves_current_attachment_reviews() {
    std::thread::Builder::new()
        .name("local-vault-save-attachment-fixture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_vault_save_attachment_reviews)
        .unwrap()
        .join()
        .unwrap();
}

fn exercise_vault_save_attachment_reviews() {
    use crate::{PickedDotFiles, PickedDotSelection};
    const PASS: &str = "synthetic vault attachment passphrase";
    const WRONG: &str = "synthetic wrong vault passphrase";
    const CAPTION: &str = "Unsent local attachment caption";
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let vault_path = dir.path().join("credentials.vault");
    let store = Store::new(path.clone()).lock().unwrap();
    let mut data = Snapshot::default();
    let mut account = Account::new(
        "Local attachment fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    account.remote_profile = Some("fixture-attachment-profile".into());
    account.remote_room = Some("fixture-attachment-room".into());
    let aid = account.id;
    data.add_account(account.clone()).unwrap();
    store.save(&data).unwrap();
    let baseline = std::fs::read(&path).unwrap();
    let photo = dir.path().join("fixture.png");
    image::RgbImage::from_pixel(48, 32, image::Rgb([42, 55, 68]))
        .save(&photo)
        .unwrap();
    let file = dir.path().join("fixture.txt");
    std::fs::write(&file, b"Synthetic reviewed local file contents").unwrap();
    let slot = Rc::new(RefCell::new(None::<Entity<View>>));
    let capture = slot.clone();
    let mut cx = gpui_kit::HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(gpui_kit::assets::Assets),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(gpui_kit::init);
    let opening = cx.update(move |app| {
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
            app,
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
    let view = slot.borrow_mut().take().unwrap();
    let generation = cx
        .update_window(handle, |_, w, app| {
            w.render_frame(app);
            w.click(SharedString::from(format!("account-{aid}")), app);
            view.update(app, |v, cx| {
                // Install synthetic credentials after navigation. No observation
                // clock advance or provider action is part of this test.
                v.credentials.set(aid, "fixture-vault-only".into()).unwrap();
                assert!(v.open_inspector_pane(aid, DotPane::Media, w, cx));
                v.inspector = true;
                v.composer.update(cx, |i, cx| i.set_value(CAPTION, w, cx));
                cx.notify();
                v.credentials.generation(aid).unwrap()
            })
        })
        .unwrap();

    for (selected, image) in [(photo, true), (file, false)] {
        cx.update_window(handle, |_, w, app| {
            view.update(app, |v, cx| {
                // Same exact classification used by the real XDG picker
                // completion, only the actual platform chooser is omitted.
                match PickedDotFiles::classify(account.clone(), vec![selected.clone()]).unwrap() {
                    PickedDotSelection::Image(picked) if image => {
                        v.picked_dot_files = Some(picked);
                    }
                    PickedDotSelection::Generic(picked, rows) if !image => {
                        v.picked_dot_files = Some(picked);
                        v.dot_files_input
                            .update(cx, |i, cx| i.set_value(rows, w, cx));
                    }
                    _ => panic!("unexpected fixture selection mode"),
                }
                cx.notify();
            });
            w.render_frame(app);
            assert!(w.find("composer-attachments").visible());
            w.click("composer-attachment-review", app);
            let prepare = if image {
                "dot-prepare-image"
            } else {
                "dot-files-review"
            };
            crate::reveal_inspector_section(w, prepare, app);
            assert_ne!(w.find(prepare).disabled(), Some(true));
            w.click(prepare, app);
        })
        .unwrap();
        cx.run_until_parked();
        let (image_review, file_review) = cx
            .update_window(handle, |_, w, app| {
                w.render_frame(app);
                let v = view.read(app);
                assert!(!v.busy.contains_key(&aid), "{}", v.status);
                let image_review = v.dot_image.as_ref().map(|d| d.image.clone());
                let file_review = v
                    .dot_files
                    .as_ref()
                    .map(|d| (d.review_id, d.journal.clone()));
                assert_eq!(image_review.is_some(), image, "{}", v.status);
                assert_eq!(file_review.is_some(), !image, "{}", v.status);
                assert!(v.picked_dot_files.as_ref().unwrap().paths == vec![selected.clone()]);
                w.click("app-settings-open", app);
                assert!(view.read(app).app_settings_open);
                crate::app_settings::click_settings_page(w, "Password Vault", app);
                (image_review, file_review)
            })
            .unwrap();
        cx.run_until_parked();

        for (pass, success) in [(PASS, true), (WRONG, false)] {
            let disk_before = std::fs::read(&vault_path).ok();
            cx.update_window(handle, |_, w, app| {
                assert!(view.read(app).vault_settings_visible(app));
                let input = view.read(app).vault_pass.clone();
                input.update(app, |i, cx| i.set_value(pass, w, cx));
                w.render_frame(app);
                assert!(w.find("vault-save").visible());
                assert_ne!(w.find("vault-save").disabled(), Some(true));
                w.click("vault-save", app);
            })
            .unwrap();
            cx.run_until_parked();
            cx.update(|app| {
                let v = view.read(app);
                assert!(!v.vault_busy && v.busy.is_empty());
                if success {
                    assert!(v.status.contains("Encrypted vault saved"), "{}", v.status);
                } else {
                    assert!(v.status.starts_with("Vault:"), "{}", v.status);
                }
                assert_eq!(v.credentials.generation(aid), Some(generation));
                assert_eq!(v.composer.read(app).value().as_ref(), CAPTION);
                assert!(v.dot_picker_request.is_none());
                let grant = v
                    .picked_dot_files
                    .as_ref()
                    .expect("selection marker retained");
                assert_eq!(grant.target, account);
                assert_eq!(grant.image, image);
                assert!(
                    grant.paths == vec![selected.clone()],
                    "Vault Save invalidated the selected path"
                );
                if let Some(expected) = &image_review {
                    let current = v.dot_image.as_ref().expect("reviewed image retained");
                    assert!(Arc::ptr_eq(expected, &current.image));
                } else {
                    let current = v.dot_files.as_ref().expect("reviewed files retained");
                    let (expected_id, expected_journal) = file_review.as_ref().unwrap();
                    assert_eq!(&current.review_id, expected_id);
                    assert_eq!(&current.journal, expected_journal);
                    assert_eq!(current.prepared.receipts(), &expected_journal.files);
                    assert_eq!(current.prompt, CAPTION);
                    assert_eq!(current.prepared.target(), &account);
                }
                assert_eq!(std::fs::read(&path).unwrap(), baseline);
                assert!(v.dot_live.is_none() && v.dot_watch.is_none());
            });
            let disk_after = std::fs::read(&vault_path).unwrap();
            if !success {
                assert!(
                    disk_before
                        .as_ref()
                        .is_some_and(|before| before == &disk_after)
                );
            }
        }
        cx.update_window(handle, |_, w, app| {
            w.render_frame(app);
            w.click("app-settings-back", app);
            w.render_frame(app);
            let v = view.read(app);
            assert!(!v.app_settings_open && v.selection == Selection::Account(aid));
            assert!(w.find("composer-attachments").visible());
            assert!(v.attachment_draft_pending(app));
            // Save retains the existing draft even after returning to chat.
            if let Some(expected) = &image_review {
                assert!(Arc::ptr_eq(expected, &v.dot_image.as_ref().unwrap().image));
            } else {
                assert_eq!(
                    v.dot_files.as_ref().unwrap().review_id,
                    file_review.as_ref().unwrap().0
                );
            }
            w.click("app-settings-open", app);
            crate::app_settings::click_settings_page(w, "Password Vault", app);
            w.render_frame(app);
            // Unlock and explicit clear retain their distinct old invalidation
            // behavior. This fixture never sends or reuses an invalid grant.
            if image {
                let input = view.read(app).vault_pass.clone();
                input.update(app, |i, cx| i.set_value(PASS, w, cx));
                w.render_frame(app);
                w.click("vault-open", app);
            } else {
                w.click("vault-lock", app);
            }
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, app| {
            let v = view.read(app);
            assert!(
                v.picked_dot_files
                    .as_ref()
                    .is_some_and(|grant| grant.paths.is_empty())
            );
            assert!(
                v.dot_image.is_none() && v.dot_files.is_none() && v.dot_picker_request.is_none()
            );
            assert_eq!(v.composer.read(app).value().as_ref(), CAPTION);
            if image {
                assert!(
                    v.status.contains("Vault unlocked into session"),
                    "{}",
                    v.status
                );
                assert_eq!(v.credentials.generation(aid), Some(generation));
            } else {
                assert!(
                    v.status.contains("Session credentials cleared"),
                    "{}",
                    v.status
                );
                assert!(v.credentials.is_empty());
            }
            w.render_frame(app);
            w.click("app-settings-back", app);
            // Explicit fixture teardown, not a route change or send.
            view.update(app, |v, cx| v.discard_dot_files(w, cx));
        })
        .unwrap();
    }
    cx.update(|app| {
        let v = view.read(app);
        assert_eq!(v.composer.read(app).value().as_ref(), CAPTION);
        assert!(v.busy.is_empty() && v.dot_watch.is_none() && v.dot_live.is_none());
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
    });
}
