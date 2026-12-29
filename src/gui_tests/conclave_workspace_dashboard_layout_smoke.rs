//! Real GPUI workspace dashboard pointer and WGPU regression. Local synthetic
//! journals/worker markers only; no credentials, adapters or remote statuses.
use super::{Selection, View};
use conclave::{
    Account, Delivery, Message, Provider, Role, RoomMode, Snapshot, Store,
    dot_native_journal::{NativeMode, NativeState},
    room::PauseReason,
    workspace_status::{Target, summarize},
};
use gpui_kit::{
    AppContext as _, Bounds, Entity, SharedString, WindowBounds, WindowOptions, px, size,
    test::TestWindowExt,
};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{Arc, atomic::AtomicBool},
};

#[test]
fn workspace_dashboard_standard_layout_offscreen() {
    run_layout(1440., 900., "CONCLAVE_WORKSPACE_STANDARD_SCREENSHOT");
}
#[test]
fn workspace_dashboard_compact_layout_offscreen() {
    run_layout(1024., 768., "CONCLAVE_WORKSPACE_COMPACT_SCREENSHOT");
}
fn run_layout(width: f32, height: f32, screenshot: &'static str) {
    std::thread::Builder::new()
        .name("conclave-dashboard-layout-fixture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || exercise_dashboard(width, height, screenshot))
        .expect("dashboard fixture thread")
        .join()
        .expect("dashboard fixture completed");
}
fn exercise_dashboard(width: f32, height: f32, screenshot: &str) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let mut ids = Vec::new();
    for (name, suffix) in [
        ("Fixture group worker A", "a"),
        ("Fixture group worker B", "b"),
        ("Fixture native direct", "native"),
        ("Fixture archived only", "archive"),
    ] {
        let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some(format!("fixture-profile-{suffix}"));
        a.remote_room = Some(format!("fixture-room-{suffix}"));
        ids.push(a.id);
        data.add_account(a).unwrap();
    }
    let (a, b, native, archived) = (ids[0], ids[1], ids[2], ids[3]);
    let unknown = Message::new(
        Role::User,
        "Synthetic unresolved delivery".into(),
        None,
        Delivery::Unknown,
    )
    .unwrap();
    data.append(a, unknown).unwrap();
    for id in [b, archived] {
        let mut reviewed = Message::new(
            Role::User,
            "Synthetic archived unknown (not resolved remotely)".into(),
            None,
            Delivery::Unknown,
        )
        .unwrap();
        reviewed.outbox_reviewed_at_ms = Some(conclave::now_ms().max(1));
        data.append(id, reviewed).unwrap();
    }
    let owner = data
        .create_owned_room("Fixture owned group", vec![a, b], RoomMode::Manual)
        .unwrap();
    let room = data.rooms.iter_mut().find(|r| r.id == owner).unwrap();
    let final_message = Message::new(
        Role::Assistant,
        "[FINAL] Synthetic group deliverable".into(),
        Some(a),
        Delivery::Accepted,
    )
    .unwrap();
    let final_id = final_message.id;
    room.messages.push(final_message);
    room.submit("Synthetic queued group prompt".into(), &[a, b])
        .unwrap();
    room.paused = Some(PauseReason::DeliveryUnknown);
    let private_final = Message::new(
        Role::Assistant,
        "[FINAL] Private direct item (must not be dashboard group card)".into(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    let private_final_id = private_final.id;
    data.append(native, private_final).unwrap();
    let native_account = data.account(native).unwrap().clone();
    // This is only a claimed local journal entry; no native actor exists.
    data.native_journal
        .claim(
            &native_account,
            "fixture-native-thread",
            NativeMode::ExistingThread,
            "fixture-model",
            "medium",
            "Synthetic claimed native text",
            conclave::now_ms(),
        )
        .unwrap();
    assert_eq!(
        data.native_journal.records()[0].state(),
        NativeState::Claimed
    );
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
    let route_id = |target: Target| SharedString::from(format!("workspace-route-{target:?}"));
    let expected_group = Target::Group(owner);
    let expected_direct = Target::Account(native);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(view.read(cx).selection == Selection::Workspace);
        assert!(
            view.read(cx).inspector,
            "initial details preference is retained"
        );
        assert!(w.try_find("workbench-container").is_none());
        view.update(cx, |v, cx| {
            // One actual worker may own both a room and a member lease;
            // several markers are not several active owner routes.
            let flag = Arc::new(AtomicBool::new(false));
            for id in [owner, a, b] {
                v.busy.insert(id, flag.clone());
            }
            cx.notify();
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert_workspace_overview_composition(w, width);
        let v = view.read(cx);
        let summary = summarize(&v.data, v.busy.keys().copied());
        assert_eq!(summary.routes.len(), 2);
        assert_eq!(
            summary.active_routes, 2,
            "one group route and one local Native claim"
        );
        assert_eq!(
            summary.attention_records, 2,
            "one unresolved delivery + one paused group, archived unknown excluded"
        );
        let group = &summary.routes[&expected_group];
        assert_eq!(group.local_workers, 3);
        assert_eq!(group.queued_turns, 2);
        assert_eq!(group.unresolved_delivery, 1);
        assert_eq!(group.failed_delivery, 0);
        assert!(group.group_paused);
        let native_status = &summary.routes[&expected_direct];
        assert_eq!(native_status.native_active, 1);
        assert_eq!(native_status.local_workers, 0);
        assert!(!native_status.group_paused);
        assert_eq!(native_status.attention(), 0);
        assert_eq!(w.find_all(route_id(expected_group)).len(), 1);
        assert_eq!(w.find_all(route_id(expected_direct)).len(), 1);
        // Member routes and archived-unknown-only account must not appear in
        // dashboard activity, nor as duplicate owner Open buttons.
        for id in [a, b, archived] {
            assert!(w.try_find(route_id(Target::Account(id))).is_none());
        }
        assert_eq!(
            w.find_all(SharedString::from(format!("workspace-final-{final_id}")))
                .len(),
            1
        );
        assert!(
            w.try_find(SharedString::from(format!(
                "workspace-final-{private_final_id}"
            )))
            .is_none()
        );
        assert!(
            w.try_find(SharedString::from(format!("account-{a}")))
                .is_none()
        );
        assert!(
            w.try_find(SharedString::from(format!("account-{b}")))
                .is_none()
        );
        assert!(v.credentials.get(native).is_none());
    })
    .unwrap();
    cx.run_until_parked();
    let output = cx
        .capture_screenshot(handle)
        .expect("real WGPU workspace dashboard frame");
    assert!(output.pixels().any(|p| p.0 != output.get_pixel(0, 0).0));
    if let Some(path) = std::env::var_os(screenshot) {
        output.save(path).unwrap();
    }
    let dimensions = output.dimensions();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        reveal_workspace_button(w, route_id(expected_group), cx);
        w.click(route_id(expected_group), cx);
        w.render_frame(cx);
        assert!(view.read(cx).selection == Selection::Room(owner));
        assert!(!view.read(cx).group_management);
        assert!(view.read(cx).inspector);
        assert!(w.find("workbench-container").visible());
        // Close actual chat details, then enter Workspace with the preference
        // off. The canvas cannot reset it or mount an unrelated aside.
        w.click("toggle-inspector", cx);
        w.render_frame(cx);
        assert!(!view.read(cx).inspector);
        assert!(w.try_find("workbench-container").is_none());
        if w.try_find("workspace").is_none() {
            w.click("advanced-navigation", cx);
        }
        w.click("workspace", cx);
        w.render_frame(cx);
        assert!(view.read(cx).selection == Selection::Workspace);
        assert!(!view.read(cx).inspector);
        assert!(w.try_find("workbench-container").is_none());
        reveal_workspace_button(w, route_id(expected_direct), cx);
        w.click(route_id(expected_direct), cx);
        w.render_frame(cx);
        assert!(view.read(cx).selection == Selection::Account(native));
        assert!(!view.read(cx).group_management);
        assert!(
            !view.read(cx).inspector,
            "closed details preference restored"
        );
        assert!(w.try_find("workbench-container").is_none());
        w.click("toggle-inspector", cx);
        w.render_frame(cx);
        assert!(view.read(cx).inspector);
        assert!(w.find("workbench-container").visible());
        if w.try_find("workspace").is_none() {
            w.click("advanced-navigation", cx);
        }
        w.click("workspace", cx);
        w.render_frame(cx);
        assert!(view.read(cx).selection == Selection::Workspace);
        assert!(view.read(cx).inspector, "open details preference retained");
        assert!(w.try_find("workbench-container").is_none());
        let final_button = SharedString::from(format!("workspace-final-{final_id}"));
        reveal_workspace_button(w, final_button.clone(), cx);
        w.click(final_button, cx);
        w.render_frame(cx);
        assert!(view.read(cx).selection == Selection::Room(owner));
        assert!(w.find("workbench-container").visible());
        let state = view.read(cx);
        assert!(state.inspector);
        assert_eq!(
            state.data.native_journal.records()[0].state(),
            NativeState::Claimed
        );
        assert_eq!(
            state.data.rooms[0].paused,
            Some(PauseReason::DeliveryUnknown)
        );
        assert_eq!(state.data.rooms[0].queue.len(), 2);
        assert_eq!(state.data.rooms[0].turns, 0);
        assert!(
            state
                .data
                .accounts
                .iter()
                .all(|acct| !state.credentials.contains(acct.id))
        );
        assert!(state.dot_live.is_none() && state.dot_watch.is_none());
        assert_eq!(
            std::fs::read(state.store.path()).unwrap(),
            baseline,
            "dashboard navigation must not persist synthetic state changes"
        );
    })
    .unwrap();
    println!(
        "Workspace dashboard: actual local group/direct Open and final-card pointer clicks; one group owner route for three worker markers, active native claim, queued/paused group, only unresolved unknown + pause need review, archived unknown excluded, private final card absent; physical {dimensions:?}; no credentials/network/remote status or persisted mutation"
    );
}

#[test]
fn workspace_artifact_lens_native_viewports() {
    for (width, height) in [(1440., 900.), (1024., 768.)] {
        std::thread::Builder::new()
            .name(format!("artifact-gallery-{width}"))
            .stack_size(64 * 1024 * 1024)
            .spawn(move || exercise_artifact_lens(width, height))
            .unwrap()
            .join()
            .unwrap();
    }
}
fn exercise_artifact_lens(width: f32, height: f32) {
    use conclave::artifact_gallery::{Kind, Source};
    use gpui_kit::Role as AxRole;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let make =
        |name: &str| Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    let a = make("Direct project");
    let direct = a.id;
    data.add_account(a).unwrap();
    let a = make("Grouped member");
    let member = a.id;
    data.add_account(a).unwrap();
    let private = Message::new(
        Role::Assistant,
        "[FINAL] PRIVATE RETAINED".into(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    let private_id = private.id;
    data.append(member, private).unwrap();
    let room = data
        .create_owned_room("Project group", vec![member], RoomMode::Manual)
        .unwrap();
    let count = if width > 1300. { 600 } else { 24 };
    let middle = if count > 256 { 203 } else { 12 };
    let filler = |label: &str, i| {
        Message::new(
            Role::User,
            format!("{label} filler {i}"),
            None,
            Delivery::Accepted,
        )
        .unwrap()
    };
    for i in 0..middle {
        data.rooms[0].messages.push(filler("Group", i));
        data.append(direct, filler("Direct", i)).unwrap();
    }
    let group_message = Message::new(
        Role::Assistant,
        "[FINAL] Shared project deliverable".into(),
        Some(member),
        Delivery::Accepted,
    )
    .unwrap();
    let group_id = group_message.id;
    data.rooms[0].messages.push(group_message);
    let direct_message = Message::new(
        Role::Assistant,
        "Example implementation\n```rust\nfn example() {}\n```".into(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    let direct_id = direct_message.id;
    data.append(direct, direct_message).unwrap();
    for i in middle + 1..count {
        data.rooms[0].messages.push(filler("Group", i));
        data.append(direct, filler("Direct", i)).unwrap();
    }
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
    let artifact_id = |source: Source, id, kind: Kind| {
        SharedString::from(format!("artifact-source-{source:?}-{id}-{kind:?}"))
    };
    let direct_card = artifact_id(Source::Direct(direct), direct_id, Kind::Code);
    let group_card = artifact_id(Source::Group(room), group_id, Kind::Final);
    let private_card = artifact_id(Source::Direct(member), private_id, Kind::Final);
    let assert_workspace_header = |w: &mut gpui_kit::Window| {
        assert_eq!(w.find_all("workspace-header").len(), 1);
        assert_eq!(w.find_all("workspace-header-title").len(), 1);
        let header = w.find("workspace-header").bounds();
        let title = w.find("workspace-header-title");
        assert!(title.visible());
        assert_eq!(title.label(), Some("Workspace"));
        let title = title.bounds();
        let overview = w.within("workspace-lens-tabs").find(0usize);
        let artifacts = w.within("workspace-lens-tabs").find(1usize);
        assert!(overview.visible() && artifacts.visible());
        let first = overview.bounds();
        let second = artifacts.bounds();
        let search = w.find("workspace-header-search");
        assert!(search.visible());
        assert_eq!(search.label(), Some("Search & commands"));
        let search = search.bounds();
        // Actual native order, not a fixed width or approximate screenshot:
        // left heading, both right lens tabs, then the existing search command.
        assert!(
            title.origin.x >= header.origin.x
                && title.origin.x + title.size.width <= first.origin.x
        );
        assert!(first.origin.x + first.size.width <= second.origin.x);
        assert!(
            second.origin.x + second.size.width <= search.origin.x
                && search.origin.x + search.size.width <= header.origin.x + header.size.width
        );
    };
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert_workspace_header(w);
        assert!(w.find("workspace-overview-summary").visible());
        assert!(w.find("dashboard-add").visible());
        // Existing add-provider action still opens only the local dialog.
        w.click("dashboard-add", cx);
        assert!(view.read(cx).adding);
        w.click("cancel-add", cx);
        assert!(!view.read(cx).adding);
        w.render_frame(cx);
        let before_palette = view.read(cx).workspace_header_pin().unwrap();
        w.click("workspace-header-search", cx);
        assert!(view.read(cx).command_palette.is_some());
        view.update(cx, |v, cx| {
            assert!(!v.select_workspace_lens(&before_palette, 1, w, cx));
            v.close_command_palette(w, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    let stale_workspace_pin = cx
        .update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(view.read(cx).command_palette.is_none());
            assert_workspace_header(w);
            assert!(view.read(cx).inspector);
            assert!(w.try_find("workbench-container").is_none());
            assert_eq!(
                w.within("workspace-lens-tabs")
                    .find_all_by_role(AxRole::Tab)
                    .len(),
                2
            );
            assert_eq!(
                w.within("workspace-lens-tabs").find(0usize).label(),
                Some("Overview")
            );
            let painted = view.read(cx).workspace_header_pin().unwrap();
            w.within("workspace-lens-tabs").click(1usize, cx);
            assert_eq!(
                w.within("workspace-lens-tabs").find(1usize).selected(),
                Some(true)
            );
            assert_workspace_header(w);
            assert!(w.try_find("dashboard-add").is_none());
            view.update(cx, |v, cx| {
                assert!(!v.select_workspace_lens(&painted, 0, w, cx))
            });
            // Stock horizontal tabs retain their genuine keyboard behavior:
            // arrow moves focus, Enter activates the Overview tab.
            w.press("left", cx);
            assert_eq!(
                w.within("workspace-lens-tabs").find(0usize).focused(),
                Some(true)
            );
            w.press("enter", cx);
            assert_eq!(
                w.within("workspace-lens-tabs").find(0usize).selected(),
                Some(true)
            );
            assert_workspace_header(w);
            assert!(w.find("dashboard-add").visible());
            w.within("workspace-lens-tabs").click(1usize, cx);
            assert!(w.find("workspace-artifact-gallery").visible());
            assert!(view.read(cx).inspector);
            assert!(w.try_find("workbench-container").is_none());
            assert!(w.find(direct_card.clone()).visible());
            assert!(w.find(group_card.clone()).visible());
            assert!(w.try_find(private_card.clone()).is_none());
            w.within("artifact-kind-tabs").click(1usize, cx); // Final
            assert!(w.find(group_card.clone()).visible());
            assert!(w.try_find(direct_card.clone()).is_none());
            w.within("artifact-kind-tabs").click(3usize, cx); // Code
            assert!(w.find(direct_card.clone()).visible());
            assert!(w.try_find(group_card.clone()).is_none());
            w.within("artifact-kind-tabs").click(0usize, cx);
            w.click("artifact-query", cx);
            w.input("not a matching artifact", cx);
            view.read(cx).workspace_header_pin().unwrap()
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("artifact-empty").visible());
        w.press("ctrl-a", cx);
        w.input("project deliverable", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        assert!(w.find(group_card.clone()).visible());
        assert!(w.try_find(direct_card.clone()).is_none());
        w.click(group_card.clone(), cx);
        assert!(w.find("artifact-exact-source").visible());
        assert_eq!(
            view.read(cx).artifact_open.as_ref().unwrap().message,
            group_id
        );
        assert_eq!(
            view.read(cx).artifact_open.as_ref().unwrap().source,
            Source::Group(room)
        );
        let old = {
            let v = view.read(cx);
            v.artifact_jump_pin(v.artifact_open.as_ref().unwrap(), cx)
                .unwrap()
        };
        w.click("artifact-back", cx);
        assert!(w.find(group_card.clone()).visible());
        w.click(group_card.clone(), cx);
        view.update(cx, |v, cx| {
            assert!(!v.open_artifact_jump(&old, w, cx));
            assert_eq!(v.artifact_open.as_ref().unwrap().message, group_id);
        });
        let current = {
            let v = view.read(cx);
            v.artifact_jump_pin(v.artifact_open.as_ref().unwrap(), cx)
                .unwrap()
        };
        view.update(cx, |v, cx| {
            v.composer
                .update(cx, |i, cx| i.set_value("keep local draft", w, cx));
            assert!(!v.open_artifact_jump(&current, w, cx));
            assert_eq!(v.composer.read(cx).value().as_ref(), "keep local draft");
            v.composer.update(cx, |i, cx| i.set_value("", w, cx));
            cx.notify();
        });
        w.render_frame(cx);
        w.click("artifact-final-export", cx);
        w.render_frame(cx);
        assert_eq!(w.find("artifact-open-conversation").disabled(), Some(true));
        view.update(cx, |v, cx| {
            assert!(!v.open_artifact_jump(&current, w, cx));
            assert!(v.artifact_final_target.is_some());
        });
        w.click("artifact-final-cancel", cx);
        w.render_frame(cx);
        w.click("artifact-open-conversation", cx);
        assert!(view.read(cx).selection == Selection::Room(room));
        assert!(view.read(cx).inspector);
        assert!(w.find("workbench-container").visible());
        assert!(view.read(cx).group_watch.is_none());
        assert!(view.read(cx).group_observation_leases.is_empty());
        assert!(view.read(cx).artifact_open.is_none());
        assert!(w.try_find("artifact-exact-source").is_none());
        assert!(
            w.find(SharedString::from(format!("chat-message-{group_id}")))
                .visible()
        );
        assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
        assert!(w.try_find("workspace-header").is_none());
        view.update(cx, |v, cx| {
            assert!(!v.select_workspace_lens(&stale_workspace_pin, 0, w, cx))
        });
        w.click("workspace", cx);
        w.render_frame(cx);
        assert_workspace_header(w);
        view.update(cx, |v, cx| {
            assert!(!v.select_workspace_lens(&stale_workspace_pin, 1, w, cx))
        });
        assert!(!view.read(cx).workspace_artifacts);
        w.within("workspace-lens-tabs").click(1usize, cx);
        w.click(direct_card.clone(), cx);
        assert!(w.find("artifact-exact-source").visible());
        w.click("artifact-open-conversation", cx);
        w.render_frame(cx);
        assert!(view.read(cx).selection == Selection::Account(direct));
        assert!(
            w.find(SharedString::from(format!("chat-message-{direct_id}")))
                .visible()
        );
        assert!(view.read(cx).dot_watch.is_none() && view.read(cx).dot_live.is_none());
        assert!(view.read(cx).dot_watch_leases.is_empty());
        w.click("workspace", cx);
        w.within("workspace-lens-tabs").click(1usize, cx);
        w.click(direct_card.clone(), cx);
        let stale = {
            let v = view.read(cx);
            v.artifact_jump_pin(v.artifact_open.as_ref().unwrap(), cx)
                .unwrap()
        };
        // Synthetic ownership change invalidates the exact source before
        // it can be used. The private DM never becomes a group artifact.
        view.update(cx, |v, cx| {
            v.data.add_owned_member(room, direct).unwrap();
            assert!(!v.open_artifact_jump(&stale, w, cx));
            assert!(v.selection == Selection::Workspace);
            cx.notify();
        });
        w.render_frame(cx);
        assert!(view.read(cx).artifact_open.is_none());
        assert!(w.try_find("artifact-exact-source").is_none());
        assert!(w.try_find(direct_card.clone()).is_none());
        assert!(w.try_find(private_card.clone()).is_none());
        view.update(cx, |v, cx| {
            v.data.remove_owned_member(room, direct).unwrap();
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.find(direct_card.clone()).visible());
        w.click(group_card.clone(), cx);
        assert!(w.find("artifact-exact-source").visible());
        let row_pin = {
            let v = view.read(cx);
            v.artifact_jump_pin(v.artifact_open.as_ref().unwrap(), cx)
                .unwrap()
        };
        view.update(cx, |v, cx| {
            v.data.rooms[0]
                .messages
                .iter_mut()
                .find(|m| m.id == group_id)
                .unwrap()
                .text
                .push_str(" changed");
            assert!(!v.open_artifact_jump(&row_pin, w, cx));
            assert!(v.selection == Selection::Workspace);
            cx.notify();
        });
        w.render_frame(cx);
        assert!(view.read(cx).artifact_open.is_none());
        assert!(w.try_find("artifact-exact-source").is_none());
        assert!(w.find(group_card.clone()).visible());
        assert!(view.read(cx).credentials.is_empty());
        assert!(view.read(cx).busy.is_empty());
        assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
    })
    .unwrap();
    cx.run_until_parked();
    if let Some(path) = std::env::var_os(if width > 1300. {
        "CONCLAVE_ARTIFACTS_STANDARD_SCREENSHOT"
    } else {
        "CONCLAVE_ARTIFACTS_COMPACT_SCREENSHOT"
    }) {
        cx.capture_screenshot(handle).unwrap().save(path).unwrap();
    }
}

#[test]
fn workspace_final_only_export_native_viewports() {
    for (width, height) in [(1440., 900.), (1024., 768.)] {
        std::thread::Builder::new()
            .name(format!("final-export-{width}"))
            .stack_size(64 * 1024 * 1024)
            .spawn(move || exercise_final_export(width, height))
            .unwrap()
            .join()
            .unwrap();
    }
}
fn exercise_final_export(width: f32, height: f32) {
    use conclave::artifact_gallery::{Kind, Source};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let store = Store::new(root.join("workspace.json")).lock().unwrap();
    let mut data = Snapshot::default();
    let make =
        |name: &str| Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    let a = make("Direct");
    let direct = a.id;
    data.add_account(a).unwrap();
    let a = make("Member");
    let member = a.id;
    data.add_account(a).unwrap();
    data.append(
        member,
        Message::new(
            Role::Assistant,
            "[FINAL] PRIVATE RETAINED".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap(),
    )
    .unwrap();
    let direct_id = data
        .append(
            direct,
            Message::new(
                Role::Assistant,
                "[FINAL] DIRECT ONLY".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
    let group = data
        .create_owned_room("Local group", vec![member], RoomMode::Manual)
        .unwrap();
    let group_message = Message::new(
        Role::Assistant,
        "[FINAL]  Exact selected final\nSecond line".into(),
        Some(member),
        Delivery::Accepted,
    )
    .unwrap();
    let final_id = group_message.id;
    let nonfinal = Message::new(
        Role::Assistant,
        "ADJACENT PRIVATE NOT FINAL\n```rust\nfn sample() {}\n```".into(),
        Some(member),
        Delivery::Accepted,
    )
    .unwrap();
    let nonfinal_id = nonfinal.id;
    data.rooms[0].messages.extend([group_message, nonfinal]);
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
    let card = |source: Source, id, kind: Kind| {
        SharedString::from(format!("artifact-source-{source:?}-{id}-{kind:?}"))
    };
    let direct_card = card(Source::Direct(direct), direct_id, Kind::Final);
    let nonfinal_card = card(Source::Group(group), nonfinal_id, Kind::Code);
    let final_card = card(Source::Group(group), final_id, Kind::Final);
    let first = root.join("first.md");
    let second = root.join("second.md");
    let stale = root.join("stale.md");
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.within("workspace-lens-tabs").click(1usize, cx);
        w.click(direct_card.clone(), cx);
        assert!(w.try_find("artifact-final-export").is_none());
        w.click("artifact-back", cx);
        w.click(nonfinal_card.clone(), cx);
        assert!(w.try_find("artifact-final-export").is_none());
        w.click("artifact-back", cx);
        w.click(final_card.clone(), cx);
        w.click("artifact-final-export", cx);
        assert!(w.find("artifact-final-export-review").visible());
        assert_eq!(w.find("artifact-final-confirm").disabled(), Some(true));
        w.click("artifact-final-export-path", cx);
        w.input(first.to_str().unwrap(), cx);
    })
    .unwrap();
    cx.run_until_parked();
    let stale_action = cx
        .update_window(handle, |_, w, cx| {
            w.click("artifact-final-review", cx);
            assert!(w.find("artifact-final-markdown-preview").visible());
            assert_ne!(w.find("artifact-final-confirm").disabled(), Some(true));
            let review = view.read(cx).artifact_final_review.as_ref().unwrap();
            assert_eq!(review.summary().message, final_id);
            assert_eq!(
                review.markdown(),
                "# Local group\n\nExact selected final\nSecond line\n"
            );
            assert!(!first.exists());
            let retained = {
                let v = view.read(cx);
                v.artifact_final_action_pin(v.artifact_final_target.as_ref().unwrap(), cx)
                    .unwrap()
            };
            assert!(retained.approval.is_some());
            w.click("artifact-final-export-path", cx);
            w.press("ctrl-a", cx);
            w.input(second.to_str().unwrap(), cx);
            retained
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(view.read(cx).artifact_final_review.is_none());
        assert_eq!(w.find("artifact-final-confirm").disabled(), Some(true));
        assert!(!first.exists() && !second.exists());
        w.click("artifact-final-review", cx);
        assert!(w.find("artifact-final-markdown-preview").visible());
        assert!(!second.exists());
        // A held callback from reviewed path A cannot consume, replace,
        // cancel, or confirm the newly reviewed path B of the same final.
        view.update(cx, |v, cx| {
            let current = v.artifact_final_action_pin(&stale_action.key, cx).unwrap();
            assert!(current != stale_action);
            assert_eq!(current.opening, stale_action.opening);
            assert_eq!(current.path, second.to_str().unwrap());
            v.prepare_artifact_final_export(&stale_action, w, cx);
            v.confirm_artifact_final_export(&stale_action, w, cx);
            v.cancel_artifact_final_export(&stale_action, w, cx);
            assert!(v.artifact_final_action_pin(&stale_action.key, cx).as_ref() == Some(&current));
            assert!(v.artifact_final_review.is_some());
            assert!(!first.exists() && !second.exists());
        });
        // The same actual button freshly painted for B writes only B.
        w.render_frame(cx);
        assert_ne!(w.find("artifact-final-confirm").disabled(), Some(true));
        w.click("artifact-final-confirm", cx);
        assert_eq!(
            std::fs::read_to_string(&second).unwrap(),
            "# Local group\n\nExact selected final\nSecond line\n"
        );
        assert!(view.read(cx).artifact_final_review.is_none());
        assert!(w.try_find("artifact-final-export-review").is_none());
        w.click("artifact-final-export", cx);
        w.click("artifact-final-export-path", cx);
        w.input(second.to_str().unwrap(), cx);
        w.click("artifact-final-review", cx);
        assert!(view.read(cx).artifact_final_review.is_none());
        assert_eq!(w.find("artifact-final-confirm").disabled(), Some(true));
        w.click("artifact-final-export-path", cx);
        w.press("ctrl-a", cx);
        w.input(stale.to_str().unwrap(), cx);
        w.click("artifact-final-review", cx);
        assert!(w.find("artifact-final-markdown-preview").visible());
        assert!(!stale.exists());
        view.update(cx, |v, cx| {
            let current = v.artifact_final_action_pin(&stale_action.key, cx).unwrap();
            assert_ne!(current.opening, stale_action.opening);
            v.confirm_artifact_final_export(&stale_action, w, cx);
            v.cancel_artifact_final_export(&stale_action, w, cx);
            assert!(v.artifact_final_action_pin(&stale_action.key, cx).as_ref() == Some(&current));
            assert!(!stale.exists() && !first.exists());
        });
    })
    .unwrap();
    cx.run_until_parked();
    if let Some(path) = std::env::var_os(if width > 1300. {
        "CONCLAVE_FINAL_STANDARD_SCREENSHOT"
    } else {
        "CONCLAVE_FINAL_COMPACT_SCREENSHOT"
    }) {
        cx.capture_screenshot(handle).unwrap().save(path).unwrap();
    }
    cx.update_window(handle, |_, w, cx| {
        // Membership change while reviewing must clear the target even if
        // the same final still exists in group history.
        view.update(cx, |v, cx| {
            v.data.add_owned_member(group, direct).unwrap();
            cx.notify();
        });
        w.render_frame(cx);
        assert!(view.read(cx).artifact_final_review.is_none());
        assert!(view.read(cx).artifact_final_target.is_none());
        assert!(w.try_find("artifact-final-markdown-preview").is_none());
        assert!(!stale.exists());
        assert!(w.try_find(direct_card.clone()).is_none());
        assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
        // A new review can only be opened explicitly against current source.
        w.click(final_card.clone(), cx);
        w.click("artifact-final-export", cx);
        w.click("artifact-final-export-path", cx);
        w.input(stale.to_str().unwrap(), cx);
        w.click("artifact-final-review", cx);
        assert!(view.read(cx).artifact_final_review.is_some());
        view.update(cx, |v, cx| {
            v.data.rooms[0]
                .messages
                .iter_mut()
                .find(|m| m.id == final_id)
                .unwrap()
                .text
                .push_str(" changed");
            cx.notify();
        });
        w.render_frame(cx);
        assert!(view.read(cx).artifact_final_review.is_none());
        assert!(w.try_find("artifact-final-markdown-preview").is_none());
        assert!(!stale.exists());
        assert_eq!(
            std::fs::read_to_string(&second).unwrap(),
            "# Local group\n\nExact selected final\nSecond line\n"
        );
        assert!(view.read(cx).credentials.is_empty());
        assert!(view.read(cx).busy.is_empty());
    })
    .unwrap();
}

#[test]
fn workspace_upcoming_schedules_navigation_offscreen() {
    for (width, height) in [(1440., 900.), (1024., 768.)] {
        std::thread::Builder::new()
            .name(format!("workspace-schedule-preview-{width}"))
            .stack_size(64 * 1024 * 1024)
            .spawn(move || exercise_upcoming_schedules(width, height))
            .unwrap()
            .join()
            .unwrap();
    }
}
fn exercise_upcoming_schedules(width: f32, height: f32) {
    use conclave::{schedule::Schedule, workspace_status::upcoming_schedules};
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let path = store.path().to_path_buf();
    let mut data = Snapshot::default();
    let mut account = Account::new(
        "Fixture Dot",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    account.remote_profile = Some("schedule-preview-fixture".into());
    account.remote_room = Some("schedule-preview-room".into());
    let aid = account.id;
    data.add_account(account.clone()).unwrap();
    let now = conclave::now_ms();
    for (name, delay) in [
        ("Later", 20),
        ("Paused", 1),
        ("Stale", 5),
        ("Tie", 5),
        ("Third", 10),
        ("Extra", 40),
    ] {
        data.add_schedule(
            Schedule::new(
                account.clone(),
                name,
                "Fixture prompt",
                now,
                delay,
                Some(30),
            )
            .unwrap(),
        )
        .unwrap();
    }
    let paused = data.schedules[1].id;
    data.pause_schedule(paused).unwrap();
    data.schedules[2].target.model = "old-local-model".into();
    let expected_ids = upcoming_schedules(&data, now)
        .iter()
        .map(|row| row.id)
        .collect::<Vec<_>>();
    let excluded_ids = [
        data.schedules[0].id,
        data.schedules[1].id,
        data.schedules[5].id,
    ];
    let expected_labels = upcoming_schedules(&data, now)
        .iter()
        .map(|row| format!("Recorded slot: {}", row.slot_label()))
        .collect::<Vec<_>>();
    assert_eq!(expected_ids.len(), 3);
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
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(view.read(cx).selection == Selection::Workspace);
        assert!(w.try_find("workspace-upcoming-schedules").is_some());
        let row_id = |id| SharedString::from(format!("workspace-schedule-{id}"));
        let ys = expected_ids
            .iter()
            .map(|id| w.find(row_id(*id)).bounds().origin.y)
            .collect::<Vec<_>>();
        assert!(ys.windows(2).all(|pair| pair[0] < pair[1]));
        for id in excluded_ids {
            assert!(w.try_find(row_id(id)).is_none());
        }
        let labels = gpui_kit::base::test_support::texts(w);
        assert!(
            expected_labels
                .iter()
                .all(|label| labels.iter().any(|t| t.text() == label))
        );
        assert!(
            labels
                .iter()
                .any(|t| t.text() == "Route or timezone needs review.")
        );
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        // The card is at the end of the existing scroll. Reveal actual
        // Manage button center instead of clicking a potentially clipped
        // element on differing compact font metrics.
        for _ in 0..12 {
            let scroll = w.find("workspace-overview-scroll").bounds();
            let target = w.find("workspace-schedules-manage");
            let center = target.bounds().center();
            if target.visible()
                && center.y >= scroll.origin.y + px(2.)
                && center.y <= scroll.origin.y + scroll.size.height - px(2.)
            {
                break;
            }
            w.scroll(
                "workspace-overview-scroll",
                gpui_kit::ScrollDelta::Pixels(gpui_kit::point(
                    px(0.),
                    scroll.center().y - center.y,
                )),
                cx,
            );
        }
        let target = w.find("workspace-schedules-manage");
        let scroll = w.find("workspace-overview-scroll").bounds();
        assert!(
            target.visible()
                && target.bounds().center().y >= scroll.origin.y
                && target.bounds().center().y <= scroll.origin.y + scroll.size.height
        );
        w.click("workspace-schedules-manage", cx);
        w.render_frame(cx);
        assert!(view.read(cx).selection == Selection::Schedules);
        assert_eq!(view.read(cx).data.schedules.len(), 6);
        assert!(view.read(cx).data.messages(aid).is_empty());
        assert!(view.read(cx).credentials.is_empty());
        assert!(view.read(cx).busy.is_empty());
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
    })
    .unwrap();
}

/// Reveal an actual button center in the dashboard's own scroll, including
/// after the Group rooms section has increased its content height.
pub(super) fn reveal_workspace_button(
    w: &mut gpui_kit::Window,
    id: SharedString,
    cx: &mut gpui_kit::App,
) {
    for _ in 0..12 {
        let scroll = w.find("workspace-overview-scroll").bounds();
        let target = w.find(id.clone());
        let center = target.bounds().center();
        if target.visible()
            && center.y >= scroll.origin.y + px(2.)
            && center.y <= scroll.origin.y + scroll.size.height - px(2.)
        {
            return;
        }
        w.scroll(
            "workspace-overview-scroll",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), scroll.center().y - center.y)),
            cx,
        );
    }
    let target = w.find(id);
    let scroll = w.find("workspace-overview-scroll").bounds();
    assert!(
        target.visible()
            && target.bounds().center().y >= scroll.origin.y
            && target.bounds().center().y <= scroll.origin.y + scroll.size.height
    );
}

#[test]
fn workspace_group_rooms_idle_archived_active_native() {
    for (width, height) in [(1440., 900.), (1024., 768.)] {
        std::thread::Builder::new()
            .name("workspace-group-rooms-fixture".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(move || exercise_workspace_group_rooms(width, height))
            .unwrap()
            .join()
            .unwrap();
    }
}
fn exercise_workspace_group_rooms(width: f32, height: f32) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    use conclave::{
        dot_celsius::{CelsiusEvent, CelsiusObservation},
        room_async_projection::RoomProjection,
    };
    let mut data = Snapshot::default();
    let mut ids = Vec::new();
    for suffix in ["idle", "archived", "active", "deleted"] {
        let mut account =
            Account::new(suffix, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        account.remote_profile = Some(format!("fixture-profile-{suffix}"));
        account.remote_room = Some(format!("fixture-room-{suffix}"));
        ids.push(account.id);
        data.add_account(account).unwrap();
    }
    let (a, b, c, d) = (ids[0], ids[1], ids[2], ids[3]);
    data.append(
        a,
        Message::new(
            Role::Assistant,
            "NEVER SHOW RETAINED DM ON GROUP CARD".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap(),
    )
    .unwrap();
    let idle = data
        .create_owned_room("Idle collaboration", vec![a], RoomMode::Manual)
        .unwrap();
    let archived = data
        .create_owned_room("Archived empty collaboration", vec![b], RoomMode::Manual)
        .unwrap();
    let active = data
        .create_owned_room("Active collaboration", vec![c], RoomMode::Manual)
        .unwrap();
    let deleted = data
        .create_owned_room("Deleted contribution group", vec![d], RoomMode::Manual)
        .unwrap();
    data.remove_owned_member(archived, b).unwrap();
    data.rooms[0].messages.push(
        Message::new(
            Role::Assistant,
            "[FINAL] Public group report".into(),
            Some(a),
            Delivery::Accepted,
        )
        .unwrap(),
    );
    data.rooms[2]
        .submit("Public active prompt".into(), &[c])
        .unwrap();
    assert!(data.rooms[2].next_turn().unwrap().is_some());
    // Valid retained remote deletion, not a forged final: the current
    // membership projection has explicit provenance and never infers FINAL.
    let account = data.account(d).unwrap().clone();
    let joined = data.rooms[3].member_epoch(d).unwrap().joined_at_ms;
    let mut removed = Message::new(
        Role::Assistant,
        "NEVER SHOW DELETED GROUP TEXT".into(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    removed.remote_id = Some("fixture-deleted-group".into());
    removed.created_at_ms = joined + 1;
    let pin = RoomProjection::capture(&data, d, deleted, joined).unwrap();
    let event = CelsiusObservation {
        account: d,
        profile: account.remote_profile.clone().unwrap(),
        room: account.remote_room.clone().unwrap(),
        event: CelsiusEvent::Message {
            message: Box::new(removed),
            update: false,
        },
    };
    assert_eq!(pin.merge_celsius(&mut data, event).unwrap().group.added, 1);
    let deleted_row = data.rooms[3].messages.last().unwrap().id;
    assert!(!data.rooms[3].messages.last().unwrap().final_deliverable);
    let direct = data.account(b).unwrap().clone();
    let mut removed = Message::new(
        Role::Assistant,
        "NEVER SHOW DELETED DIRECT TEXT".into(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    removed.remote_id = Some("fixture-deleted-direct".into());
    data.append(b, removed).unwrap();
    let mut json = serde_json::to_value(&data).unwrap();
    json["dot_tombstones"] = serde_json::json!({"rows":[
        {"scope":{"account":d,"profile":account.remote_profile,"room":account.remote_room,"workspace":null},"remote_id":"fixture-deleted-group","deleted_at_ms":joined+2},
        {"scope":{"account":b,"profile":direct.remote_profile,"room":direct.remote_room,"workspace":null},"remote_id":"fixture-deleted-direct","deleted_at_ms":joined+2}
    ]});
    let data: Snapshot = serde_json::from_value(json).unwrap();
    data.validate().unwrap();
    assert!(
        data.dot_group_message_deleted_at(deleted, deleted_row)
            .is_some()
    );
    assert!(
        data.dot_message_deleted_at(b, "fixture-deleted-direct")
            .is_some()
    );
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
    let card_id = |id| SharedString::from(format!("workspace-room-{id}"));
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(view.read(cx).selection == Selection::Workspace);
        assert!(w.find("workspace-rooms").visible());
        for id in [idle, archived, active, deleted] {
            assert_eq!(w.find_all(card_id(id)).len(), 1);
        }
        let mut labels = Vec::new();
        for group in [idle, archived, active, deleted] {
            reveal_workspace_button(w, card_id(group), cx);
            labels.extend(
                gpui_kit::base::test_support::texts(w)
                    .into_iter()
                    .filter(|t| t.path().contains(&"workspace-rooms".into()))
                    .map(|t| t.text().to_string()),
            );
        }
        for expected in [
            "1 member · Idle · Final deliverable",
            "0 members · Archived",
            "1 member · Active local turn",
            "Public group report",
            "No group messages",
            "You: Public active prompt",
            conclave::export::REMOTE_DELETED_NOTICE,
        ] {
            assert!(
                labels.iter().any(|label| label == expected),
                "missing group card text: {expected}"
            );
        }
        assert!(
            !labels
                .iter()
                .any(|label| label.contains("NEVER SHOW RETAINED DM"))
        );
        assert!(
            w.try_find(SharedString::from(format!("workspace-final-{deleted_row}")))
                .is_none()
        );
        // The sidebar uses the same existing redaction policy for its direct
        // and group preview, not the retained original row's private text.
        let texts = gpui_kit::base::test_support::texts(w);
        assert!(
            !texts
                .iter()
                .any(|t| t.text().contains("NEVER SHOW DELETED"))
        );
        let sidebar_group = SharedString::from(format!("room-{deleted}"));
        let sidebar_direct = SharedString::from(format!("account-{b}"));
        for row in [sidebar_group, sidebar_direct] {
            assert!(
                texts.iter().any(|t| t.path().contains(&row.clone().into())
                    && t.text() == conclave::export::REMOTE_DELETED_NOTICE),
                "missing redacted sidebar preview for {row}"
            );
        }
        let pin = view.update(cx, |v, _| v.workspace_room_pin(&v.data.rooms[0]));
        // A changed title or membership epoch invalidates the painted action.
        // No store writes or scope changes from the rejected actions.
        view.update(cx, |v, cx| {
            v.data.rooms[0].name = "Changed local room".into();
            v.open_workspace_room(&pin, w, cx);
            assert!(v.selection == Selection::Workspace);
            v.data.rooms[0].name = "Idle collaboration".into();
            let before = v.data.rooms[0].member_epochs[&a];
            v.data.rooms[0].member_epochs.get_mut(&a).unwrap().id = conclave::Id::new_v4();
            v.open_workspace_room(&pin, w, cx);
            assert!(v.selection == Selection::Workspace);
            v.data.rooms[0].member_epochs.insert(a, before);
            // The regular route owner's draft fence is still decisive.
            v.composer
                .update(cx, |input, cx| input.set_value("Unsent fixture", w, cx));
            v.open_workspace_room(&pin, w, cx);
            assert!(v.selection == Selection::Workspace);
            assert_eq!(v.composer.read(cx).value().as_ref(), "Unsent fixture");
            v.composer
                .update(cx, |input, cx| input.set_value("", w, cx));
            cx.notify();
        });
        for id in [idle, archived, active, deleted] {
            w.render_frame(cx);
            reveal_workspace_button(w, card_id(id), cx);
            w.click(card_id(id), cx);
            w.render_frame(cx);
            assert!(view.read(cx).selection == Selection::Room(id));
            assert!(!view.read(cx).group_management);
            if w.try_find("workspace").is_none() {
                w.click("advanced-navigation", cx);
            }
            w.click("workspace", cx);
            w.render_frame(cx);
            assert!(view.read(cx).selection == Selection::Workspace);
        }
        // Workspace -> Room -> Workspace invalidates the old frame scope.
        view.update(cx, |v, cx| {
            v.open_workspace_room(&pin, w, cx);
            assert!(v.selection == Selection::Workspace);
            assert!(v.credentials.is_empty() && v.busy.is_empty());
            assert!(v.dot_watch.is_none() && v.dot_live.is_none());
            assert!(v.data.rooms[2].active.is_some());
            assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
        });
    })
    .unwrap();
}

fn assert_workspace_overview_composition(w: &gpui_kit::Window, width: f32) {
    let summary = w.find("workspace-overview-summary").bounds();
    let quick = w.find("workspace-quick-brief").bounds();
    let rooms = w.find("workspace-rooms").bounds();
    let left = w.find("workspace-overview-left").bounds();
    let right = w.find("workspace-overview-right").bounds();
    let scroll = w.find("workspace-overview-scroll").bounds();
    assert!(summary.origin.y >= scroll.origin.y);
    assert!(quick.origin.y >= summary.origin.y + summary.size.height);
    assert!(rooms.origin.y >= quick.origin.y + quick.size.height);
    assert!(left.origin.y >= rooms.origin.y + rooms.size.height);
    if width >= 1200. {
        assert!(right.origin.x >= left.origin.x + left.size.width);
        assert!((right.origin.y - left.origin.y).abs() <= px(1.));
        assert!(right.origin.x + right.size.width <= scroll.origin.x + scroll.size.width);
    } else {
        assert!((left.origin.x - right.origin.x).abs() <= px(1.));
        assert!(right.origin.y >= left.origin.y + left.size.height);
        assert!(right.origin.x + right.size.width <= scroll.origin.x + scroll.size.width);
    }
}

#[test]
fn workspace_cleanup_empty_standard_layout_offscreen() {
    run_empty(1440., 900., "CONCLAVE_WORKSPACE_EMPTY_STANDARD_SCREENSHOT");
}
#[test]
fn workspace_cleanup_empty_compact_layout_offscreen() {
    run_empty(1024., 768., "CONCLAVE_WORKSPACE_EMPTY_COMPACT_SCREENSHOT");
}
fn run_empty(width: f32, height: f32, screenshot: &'static str) {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("workspace.json");
            let store = Store::new(path.clone()).lock().unwrap();
            let data = Snapshot::default();
            store.save(&data).unwrap();
            let before = std::fs::read(&path).unwrap();
            let mut cx = gpui_kit::HeadlessAppContext::with_platform(
                gpui_kit::platform::current_platform(true).text_system(),
                Arc::new(gpui_kit::assets::Assets),
                gpui_kit::platform::current_headless_renderer,
            );
            cx.update(gpui_kit::init);
            cx.update(|cx| {
                gpui_kit::component::Theme::change(gpui_kit::component::ThemeMode::Light, None, cx)
            });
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
                    move |w, cx| cx.new(move |cx| View::new(store, data, w, cx)),
                )
            });
            cx.run_until_parked();
            let window = cx.update(|cx| cx.windows().last().copied()).unwrap();
            drop(opening);
            cx.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                assert_workspace_overview_composition(w, width);
                for id in [
                    "dashboard-add",
                    "quick-brief-target",
                    "workspace-needs-review",
                    "workspace-local-activity",
                    "workspace-schedules-manage",
                    "workspace-dot-accounts-manage",
                ] {
                    assert_eq!(w.find_all(id).len(), 1, "missing/duplicate {id}");
                }
                assert!(w.try_find("workspace-final-deliverables").is_none());
                assert!(w.try_find("workbench-container").is_none());
            })
            .unwrap();
            cx.run_until_parked();
            let shot = cx
                .capture_screenshot(window)
                .expect("actual empty WGPU workspace");
            assert!(shot.pixels().any(|p| p.0 != shot.get_pixel(0, 0).0));
            if let Some(path) = std::env::var_os(screenshot) {
                shot.save(path).unwrap();
            }
            cx.update_window(window, |_, w, cx| {
                // Both controls stay reachable in one scroll, including compact.
                reveal_workspace_button(w, "workspace-schedules-manage".into(), cx);
                reveal_workspace_button(w, "workspace-dot-accounts-manage".into(), cx);
            })
            .unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), before);
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn native_workspace_artifact_final_system_destination() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let mut cx = gpui_kit::TestAppContext::build(
                gpui_kit::TestDispatcher::new(0),
                Some("workspace-artifact-final-destination"),
            );
            exercise_artifact_final_destination(&mut cx);
            cx.run_until_parked();
            cx.quit();
            cx.run_until_parked();
        })
        .unwrap()
        .join()
        .unwrap();
}

fn exercise_artifact_final_destination(cx: &mut gpui_kit::TestAppContext) {
    use conclave::artifact_gallery::{Kind, Source};
    use std::{
        os::unix::fs::PermissionsExt,
        path::{Path, PathBuf},
    };
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let member = Account::new("Member", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    let id = member.id;
    data.add_account(member).unwrap();
    data.append(
        id,
        Message::new(
            Role::Assistant,
            "[FINAL] RETAINED PRIVATE".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap(),
    )
    .unwrap();
    let group = data
        .create_owned_room("Public group", vec![id], RoomMode::Manual)
        .unwrap();
    let final_row = Message::new(
        Role::Assistant,
        "[FINAL] Exact final Ω".into(),
        Some(id),
        Delivery::Accepted,
    )
    .unwrap();
    let row = final_row.id;
    data.rooms[0].messages.push(final_row);
    data.rooms[0].messages.push(
        Message::new(
            Role::Assistant,
            "ADJACENT UNSELECTED".into(),
            Some(id),
            Delivery::Accepted,
        )
        .unwrap(),
    );
    store.save(&data).unwrap();
    let baseline = std::fs::read(store.path()).unwrap();
    let slot = Rc::new(RefCell::new(None::<Entity<View>>));
    let capture = slot.clone();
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
    let view = slot.borrow_mut().take().unwrap();
    let card = SharedString::from(format!(
        "artifact-source-{:?}-{row}-{:?}",
        Source::Group(group),
        Kind::Final
    ));
    let old = dir.path().join("old.md");
    let edited = dir.path().join("edited.md");
    let stale = dir.path().join("stale.md");
    let destination = dir.path().join("reply-東京 Ω.md");
    let existing = dir.path().join("existing.md");
    std::fs::write(&existing, "keep exact old bytes").unwrap();
    let answer = |cx: &mut gpui_kit::TestAppContext, result: Option<PathBuf>| {
        cx.simulate_new_path_selection(|_| result);
        cx.run_until_parked();
    };
    let set_path = |cx: &mut gpui_kit::TestAppContext, path: &Path| {
        cx.update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.artifact_final_path.update(cx, |input, cx| {
                    input.set_value(path.to_str().unwrap(), w, cx)
                });
            });
        })
        .unwrap();
        cx.run_until_parked();
    };
    let choose = |cx: &mut gpui_kit::TestAppContext| {
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.click("artifact-final-choose-destination", cx);
            w.render_frame(cx);
            let v = view.read(cx);
            let chooser = v.artifact_final_chooser.clone().unwrap();
            assert!(v.artifact_final_review.is_none());
            assert_eq!(w.find("artifact-final-review").disabled(), Some(true));
            assert_eq!(w.find("artifact-final-confirm").disabled(), Some(true));
            assert_ne!(w.find("artifact-final-cancel").disabled(), Some(true));
            view.update(cx, |v, cx| {
                v.prepare_artifact_final_export(&chooser.action, w, cx);
                v.confirm_artifact_final_export(&chooser.action, w, cx);
                assert!(v.artifact_final_review.is_none());
            });
        })
        .unwrap();
        cx.run_until_parked();
    };
    let assert_path = |cx: &mut gpui_kit::TestAppContext, path: &Path, status: &str| {
        cx.update(|cx| {
            let v = view.read(cx);
            assert_eq!(
                v.artifact_final_path.read(cx).value().as_ref(),
                path.to_str().unwrap()
            );
            assert!(v.artifact_final_chooser.is_none() && v.artifact_final_review.is_none());
            assert!(v.artifact_final_chooser_status.unwrap().contains(status));
        });
    };
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.within("workspace-lens-tabs").click(1usize, cx);
        w.click(card.clone(), cx);
        w.click("artifact-final-export", cx);
    })
    .unwrap();
    cx.run_until_parked();
    set_path(cx, &old);
    choose(cx);
    answer(cx, None);
    assert_path(cx, &old, "cancelled");
    choose(cx);
    answer(cx, Some("relative.md".into()));
    assert_path(cx, &old, "absolute");
    choose(cx);
    cx.update_window(handle, |_, w, cx| {
        let pin = view.read(cx).artifact_final_chooser.clone().unwrap();
        view.update(cx, |v, cx| {
            v.finish_artifact_final_destination(&pin, Err(()), w, cx)
        });
    })
    .unwrap();
    answer(cx, None);
    assert_path(cx, &old, "XDG desktop portal");
    choose(cx);
    set_path(cx, &edited);
    set_path(cx, &old);
    answer(cx, Some(stale.clone()));
    assert_path(cx, &old, "changed");
    choose(cx);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("artifact-final-cancel", cx);
        w.click("artifact-final-export", cx);
    })
    .unwrap();
    cx.run_until_parked();
    answer(cx, Some(stale.clone()));
    cx.update(|cx| {
        let v = view.read(cx);
        assert!(v.artifact_final_chooser.is_none());
        assert!(v.artifact_final_path.read(cx).value().is_empty());
    });
    choose(cx);
    answer(cx, Some(existing.clone()));
    assert_path(cx, &existing, "selected");
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("artifact-final-review", cx);
        assert!(view.read(cx).artifact_final_review.is_none());
        assert_eq!(
            std::fs::read_to_string(&existing).unwrap(),
            "keep exact old bytes"
        );
    })
    .unwrap();
    choose(cx);
    answer(cx, Some(destination.clone()));
    assert_path(cx, &destination, "selected");
    assert!(!destination.exists());
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("artifact-final-review", cx);
        let v = view.read(cx);
        assert_eq!(
            v.artifact_final_review.as_ref().unwrap().markdown(),
            "# Public group\n\nExact final Ω\n"
        );
        assert!(!destination.exists());
        w.click("artifact-final-confirm", cx);
        assert_eq!(
            std::fs::read_to_string(&destination).unwrap(),
            "# Public group\n\nExact final Ω\n"
        );
        assert_eq!(
            std::fs::metadata(&destination)
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        w.click("artifact-final-export", cx);
    })
    .unwrap();
    cx.run_until_parked();
    choose(cx);
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            v.data.rooms[0]
                .messages
                .iter_mut()
                .find(|m| m.id == row)
                .unwrap()
                .text
                .push_str(" changed");
            cx.notify();
        });
        w.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    answer(cx, Some(stale.clone()));
    cx.update(|cx| {
        let v = view.read(cx);
        assert!(v.artifact_final_target.is_none() && v.artifact_final_chooser.is_none());
        assert!(v.artifact_final_review.is_none() && v.credentials.is_empty());
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
    });
    assert!(!old.exists() && !edited.exists() && !stale.exists());
    println!(
        "Workspace final chooser: Unicode, exact final-only output, no overwrite, cancel/error/relative/ABA/reopen/source change fenced, workspace unchanged."
    );
}
