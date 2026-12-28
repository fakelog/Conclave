//! Native Workspace Accounts setup navigation; local synthetic records only.
use super::{AppSettingsPage, Selection, View};
use conclave::{Account, Id, Provider, RoomMode, Snapshot, Store, room_ownership::RoomOwner};
use gpui_kit::{
    AppContext as _, Bounds, Entity, SharedString, WindowBounds, WindowOptions, px, size,
    test::TestWindowExt,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[test]
fn workspace_dot_accounts_setup_local_navigation_native() {
    for (width, height) in [(1440., 900.), (1024., 768.)] {
        std::thread::Builder::new()
            .name(format!("workspace-account-setup-{width}"))
            .stack_size(64 * 1024 * 1024)
            .spawn(move || exercise(width, height))
            .unwrap()
            .join()
            .unwrap();
    }
}

fn exercise(width: f32, height: f32) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let make = |name: &str, route: Option<&str>| {
        let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        if let Some(suffix) = route {
            a.remote_profile = Some(format!("profile-{suffix}"));
            a.remote_room = Some(format!("room-{suffix}"));
        }
        a
    };
    let grouped = make("A Grouped fixture", Some("grouped"));
    let idle = make("B Idle unconfigured fixture", None);
    let conflict_a = make("C Legacy conflict A", Some("same-conflict"));
    let mut conflict_b = make("C Legacy conflict B", Some("alias"));
    conflict_b.remote_profile = conflict_a.remote_profile.clone();
    let ready = make("D Configured fixture", Some("ready"));
    for a in [&grouped, &idle, &conflict_a, &ready] {
        data.add_account(a.clone()).unwrap();
    }
    let gid = data
        .create_owned_room("Setup group", vec![grouped.id], RoomMode::Manual)
        .unwrap();
    data.create_owned_room(
        "Legacy conflict group",
        vec![conflict_a.id],
        RoomMode::Manual,
    )
    .unwrap();
    // The current add_account rejects this alias; construct only a legacy
    // persisted fixture to exercise the repairable conflicted management row.
    data.accounts.push(conflict_b.clone());
    assert_eq!(data.room_owner(grouped.id).unwrap(), RoomOwner::Group(gid));
    assert!(data.room_owner(conflict_a.id).is_err());
    assert!(data.room_owner(conflict_b.id).is_err());
    let mut spares = Vec::new();
    for n in 0..5 {
        let a = make(&format!("Z Spare {n}"), None);
        spares.push(a.id);
        data.add_account(a).unwrap();
    }
    let non_dot = Account::new(
        "Non-Dot fixture",
        Provider::Hermes,
        Provider::Hermes.default_url(),
        Provider::Hermes.default_model(),
    )
    .unwrap();
    let non_dot_id = non_dot.id;
    data.add_account(non_dot).unwrap();
    data.validate().unwrap();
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
    let row = |id: Id| SharedString::from(format!("workspace-account-setup-{id}"));
    let review = |id: Id| SharedString::from(format!("workspace-account-setup-review-{id}"));
    let grouped_id = grouped.id;
    let idle_id = idle.id;
    let ready_id = ready.id;
    let stale = cx
        .update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                // Presence only; no live checks or provider URLs are used.
                v.credentials
                    .set(ready_id, "synthetic-local-setup-fixture".into())
                    .unwrap();
                cx.notify();
            });
            w.render_frame(cx);
            crate::desktop_workspace_dashboard_layout_smoke::reveal_workspace_button(
                w,
                review(grouped_id),
                cx,
            );
            w.render_frame(cx);
            let labels: Vec<_> = gpui_kit::base::test_support::texts(w)
                .into_iter()
                .filter(|t| t.path().contains(&"workspace-accounts-setup".into()))
                .map(|t| t.text().to_string())
                .collect();
            for expected in [
                "9 need local setup · 10 Dot accounts",
                "1: Local prerequisites present; remote not checked",
                "A Grouped fixture",
                "B Idle unconfigured fixture",
                "Group-owned",
                "No session credential · No pinned Dot profile · No pinned DM room",
                "No session credential · Ownership conflict",
            ] {
                assert!(
                    labels.iter().any(|x| x == expected),
                    "Missing setup card text: {expected}; {labels:?}"
                );
            }
            assert!(labels.iter().all(|x| {
                !["Online", "Busy", "Healthy", "All accounts are healthy."].contains(&x.as_str())
            }));
            for id in [grouped_id, idle_id, conflict_a.id, conflict_b.id] {
                assert_eq!(w.find_all(row(id)).len(), 1);
            }
            for id in &spares[..4] {
                assert_eq!(w.find_all(row(*id)).len(), 1);
            }
            assert!(w.try_find(row(spares[4])).is_none());
            assert!(w.try_find(row(ready_id)).is_none());
            assert!(w.try_find(row(non_dot_id)).is_none());
            view.read(cx)
                .workspace_account_setup_pin(grouped_id, cx)
                .unwrap()
        })
        .unwrap();
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            // Exact changed account, credential generation, and membership
            // epoch each independently reject the retained action.
            v.data.account_mut(grouped_id).unwrap().name = "Renamed fixture".into();
            v.open_workspace_account_setup(&stale, w, cx);
            assert!(!v.app_settings_open);
            v.data.account_mut(grouped_id).unwrap().name = grouped.name.clone();
            v.credentials
                .set(grouped_id, "synthetic-rotated-fixture".into())
                .unwrap();
            v.open_workspace_account_setup(&stale, w, cx);
            assert!(!v.app_settings_open);
            v.credentials.remove(grouped_id);
            let group = v.data.rooms.iter_mut().find(|r| r.id == gid).unwrap();
            let previous = group.member_epochs[&grouped_id];
            group.member_epochs.get_mut(&grouped_id).unwrap().id = Id::new_v4();
            v.open_workspace_account_setup(&stale, w, cx);
            assert!(!v.app_settings_open);
            v.data
                .rooms
                .iter_mut()
                .find(|r| r.id == gid)
                .unwrap()
                .member_epochs
                .insert(grouped_id, previous);
            v.composer
                .update(cx, |input, cx| input.set_value("Unsent fixture", w, cx));
            v.open_workspace_account_setup(&stale, w, cx);
            assert!(!v.app_settings_open);
            assert_eq!(v.composer.read(cx).value().as_ref(), "Unsent fixture");
            v.composer
                .update(cx, |input, cx| input.set_value("", w, cx));
            assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
            cx.notify();
        });
        // Actual lens ABA invalidates a retained row even with unchanged
        // account, credential absence and membership.
        w.render_frame(cx);
        w.within("workspace-lens-tabs").click(1usize, cx);
        w.within("workspace-lens-tabs").click(0usize, cx);
        view.update(cx, |v, cx| {
            v.open_workspace_account_setup(&stale, w, cx);
            assert!(!v.app_settings_open);
        });
        // Fresh visible grouped row opens only Settings, scoped by local ID.
        w.render_frame(cx);
        crate::desktop_workspace_dashboard_layout_smoke::reveal_workspace_button(
            w,
            review(grouped_id),
            cx,
        );
        w.click(review(grouped_id), cx);
        w.render_frame(cx);
        let v = view.read(cx);
        assert!(v.app_settings_open);
        assert!(v.selection == Selection::Workspace);
        assert!(!v.group_management);
        assert!(v.app_settings_page(cx) == AppSettingsPage::DotAccounts);
        assert_eq!(
            v.app_settings_state.read(cx).query(cx).as_ref(),
            grouped_id.to_string()
        );
        assert!(v.app_settings_account_visible(grouped_id, cx));
        assert!(!v.app_settings_account_visible(idle_id, cx));
        assert!(
            w.find(SharedString::from(format!(
                "app-account-settings-{grouped_id}"
            )))
            .visible()
        );
        assert!(v.dot_watch.is_none() && v.group_watch.is_none() && v.dot_live.is_none());
        assert!(v.busy.is_empty());
        assert!(v.credentials.contains(ready_id));
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
        // Stale Workspace row may not overwrite the current Settings query.
        view.update(cx, |v, cx| {
            v.open_workspace_account_setup(&stale, w, cx);
            assert_eq!(
                v.app_settings_state.read(cx).query(cx).as_ref(),
                grouped_id.to_string()
            );
            assert!(v.app_settings_open);
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| v.navigate(Selection::Workspace, w, cx));
        w.render_frame(cx);
        crate::desktop_workspace_dashboard_layout_smoke::reveal_workspace_button(
            w,
            review(conflict_a.id),
            cx,
        );
        // A conflicted local row may be inspected, not routed into a DM.
        w.click(review(conflict_a.id), cx);
        w.render_frame(cx);
        let v = view.read(cx);
        assert!(v.app_settings_open && v.selection == Selection::Workspace);
        assert!(v.app_settings_account_visible(conflict_a.id, cx));
        assert!(v.settings_account_row_pin(conflict_a.id, cx).is_none());
        assert_eq!(
            w.find(SharedString::from(format!(
                "app-account-settings-{}",
                conflict_a.id
            )))
            .disabled(),
            Some(true)
        );
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
        assert!(v.busy.is_empty());
    })
    .unwrap();
}
