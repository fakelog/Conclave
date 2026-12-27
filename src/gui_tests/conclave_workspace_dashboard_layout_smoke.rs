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
        assert!(w.find(route_id(expected_group)).visible());
        assert!(w.find(route_id(expected_direct)).visible());
        // Member routes and archived-unknown-only account must not appear in
        // dashboard activity, nor as duplicate owner Open buttons.
        for id in [a, b, archived] {
            assert!(w.try_find(route_id(Target::Account(id))).is_none());
        }
        assert!(
            w.find(SharedString::from(format!("workspace-final-{final_id}")))
                .visible()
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
        w.click(route_id(expected_group), cx);
        w.render_frame(cx);
        assert!(view.read(cx).selection == Selection::Room(owner));
        assert!(!view.read(cx).group_management);
        if w.try_find("workspace").is_none() {
            w.click("advanced-navigation", cx);
        }
        w.click("workspace", cx);
        w.render_frame(cx);
        assert!(view.read(cx).selection == Selection::Workspace);
        w.click(route_id(expected_direct), cx);
        w.render_frame(cx);
        assert!(view.read(cx).selection == Selection::Account(native));
        assert!(!view.read(cx).group_management);
        if w.try_find("workspace").is_none() {
            w.click("advanced-navigation", cx);
        }
        w.click("workspace", cx);
        w.render_frame(cx);
        w.click(
            SharedString::from(format!("workspace-final-{final_id}")),
            cx,
        );
        w.render_frame(cx);
        assert!(view.read(cx).selection == Selection::Room(owner));
        let state = view.read(cx);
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
