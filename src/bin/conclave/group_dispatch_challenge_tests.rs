//! Genuine local reviewed group claims, consumed fixed synthetic completion.
//! No real provider, no generic result injection or retry.
use super::*;
use conclave::{active_route::RouteUse, schedule::Schedule};
use gpui_kit::test::TestWindowExt;
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Case {
    Current,
    Compact,
    Away,
    AwayBack,
    StaleDisk,
    RoomReplacement,
    MemberReplacement,
    Rekey,
    Cancelled,
    Stopped,
    WrongTarget,
    MissingCredential,
}

#[::core::prelude::v1::test]
fn native_group_dispatch_challenge_atomic_exact_two_leases() {
    for case in [
        Case::Current,
        Case::Compact,
        Case::Away,
        Case::AwayBack,
        Case::StaleDisk,
        Case::RoomReplacement,
        Case::MemberReplacement,
        Case::Rekey,
        Case::Cancelled,
        Case::Stopped,
        Case::WrongTarget,
        Case::MissingCredential,
    ] {
        std::thread::Builder::new()
            .name(format!("group-dispatch-challenge-{case:?}"))
            .stack_size(64 * 1024 * 1024)
            .spawn(move || exercise(case))
            .unwrap()
            .join()
            .unwrap();
    }
}

const TOKEN: &str = "synthetic-group-challenge-token";

fn exercise(case: Case) {
    let dir = tempfile::tempdir().unwrap();
    let workspace = dir.path().join("workspace.json");
    let store = Store::new(workspace.clone()).lock().unwrap();
    let mut data = Snapshot::default();
    let proxy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    proxy.set_nonblocking(true).unwrap();
    let mut ids = Vec::new();
    for name in [
        "fixture-group-challenge",
        "other-member",
        "unrelated-account",
    ] {
        let mut account =
            Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        account
            .set_dot_account_id(&format!("{name}-workspace"))
            .unwrap();
        account.remote_profile = Some(format!("{name}-profile"));
        account.remote_room = Some(format!("{name}-room"));
        // Designated synthetic dispatch fixture requires no proxy. The
        // preclaim wrong-target regression uses loopback for *both* possible
        // routes, so even a regression cannot contact a real provider.
        if name != "fixture-group-challenge" || case == Case::WrongTarget {
            account.proxy = Some(format!("http://{}", proxy.local_addr().unwrap()));
        }
        ids.push(account.id);
        data.add_account(account).unwrap();
    }
    let member = ids[0];
    let other = ids[1];
    let unrelated = ids[2];
    let group =
        conclave::Room::new("fixture group", vec![member, other], RoomMode::Autonomous).unwrap();
    let room = group.id;
    data.rooms.push(group);
    let mut previous = Message::new(
        Role::User,
        "prior accepted private journal row".into(),
        Some(member),
        Delivery::Accepted,
    )
    .unwrap();
    previous.remote_id = Some("prior-fixture-ack".into());
    let prior_id = previous.id;
    data.append(member, previous.clone()).unwrap();
    let epoch = data.rooms[0].member_epoch(member).unwrap();
    data.rooms[0].member_deliveries.insert(
        member,
        conclave::MemberDelivery {
            epoch: epoch.id,
            turn: prior_id,
            remote_id: "prior-fixture-ack".into(),
        },
    );
    let now = conclave::now_ms();
    let mut sids = Vec::new();
    // Existing schedule pins can survive ownership changes; simulate enabled
    // historical slots explicitly, with future times and no dispatch.
    for (id, name) in [
        (member, "first"),
        (member, "second"),
        (other, "other"),
        (unrelated, "unrelated"),
    ] {
        let schedule = Schedule::new(
            data.account(id).unwrap().clone(),
            name,
            "synthetic future",
            now,
            120,
            Some(120),
        )
        .unwrap();
        sids.push(schedule.id);
        data.schedules.push(schedule);
    }
    let schedules = data.schedules.clone();
    store.save(&data).unwrap();
    let cell = Rc::new(RefCell::new(None::<Entity<View>>));
    let capture = cell.clone();
    let mut app = gpui_kit::TestAppContext::build(
        gpui_kit::TestDispatcher::new(0),
        Some("group-dispatch-challenge"),
    );
    app.update(gpui_kit::init);
    let opening = app.update(move |cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Default::default(),
                    size: if case == Case::Current {
                        size(px(1440.), px(900.))
                    } else {
                        size(px(1024.), px(768.))
                    },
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
    app.run_until_parked();
    let window = app.update(|cx| cx.windows().last().copied()).unwrap();
    drop(opening);
    let view = cell.borrow_mut().take().unwrap();
    app.update_window(window, |_, w, cx| {
        view.update(cx, |v, cx| {
            v.navigate_inner_with_mode(
                Selection::Room(room),
                false,
                NavigationMode::LocalHistory,
                w,
                cx,
            );
            assert!(v.selection == Selection::Room(room));
            v.stop_dot_watch();
            v.set_group_watch(None);
            v.data.rooms[0]
                .submit("exact public prompt".into(), &[member, other])
                .unwrap();
            v.store.save(&v.data).unwrap();
            // Test actual preclaim call with independent front/mismatched
            // selected member; no hidden adapter fixture or wrong secret.
            if case == Case::WrongTarget || case == Case::MissingCredential {
                if case == Case::WrongTarget {
                    v.credentials.set(member, TOKEN.into()).unwrap();
                    v.credentials
                        .set(other, "synthetic-other-token".into())
                        .unwrap();
                }
                let raw = std::fs::read(&workspace).unwrap();
                let pending = serde_json::to_value(&v.data.rooms).unwrap();
                let target = if case == Case::WrongTarget {
                    other
                } else {
                    member
                };
                v.drive_dot_room(room, target, cx);
                assert!(v.busy.is_empty());
                assert_eq!(std::fs::read(&workspace).unwrap(), raw);
                assert_eq!(serde_json::to_value(&v.data.rooms).unwrap(), pending);
                assert_eq!(v.data.messages(member), std::slice::from_ref(&previous));
                assert!(v.data.messages(other).is_empty());
                assert!(v.status.contains("nothing sent") || v.status.contains("not sent"));
                v.credentials.remove(member);
                v.credentials.remove(other);
                cx.notify();
                return;
            }
            v.credentials.set(member, TOKEN.into()).unwrap();
            let pin =
                WorkerRoutePin::capture(&v.data, &v.credentials, member, RouteUse::Group(room))
                    .unwrap();
            let secret = pin.credential(&v.data, &v.credentials).unwrap().unwrap();
            let scope = (
                v.profile_switch_route_generation,
                v.app_settings_scope_generation,
            );
            let dispatch = v
                .store
                .claim_dot_room_turn(&mut v.data, room, true)
                .unwrap()
                .unwrap();
            assert_eq!(dispatch.account(), pin.account());
            let mid = dispatch.turn();
            let expected = dispatch.message().clone();
            let completion = dispatch
                .challenge_before_transport_fixture(secret.as_str())
                .unwrap();
            let flag = pin.cancellation();
            v.busy.insert(room, flag.clone());
            v.busy.insert(member, flag.clone());
            let claim_raw = std::fs::read(&workspace).unwrap();
            let competitor = Arc::new(AtomicBool::new(false));
            let other_flag = Arc::new(AtomicBool::new(false));
            let watch = (room, now.saturating_add(120_000), 1, Id::new_v4());
            if case == Case::Current {
                v.set_group_watch(Some(watch));
                v.group_observation_leases.insert(
                    other,
                    GroupObservationLease {
                        room,
                        generation: watch.3,
                        flag: other_flag.clone(),
                    },
                );
                v.busy.insert(other, other_flag.clone());
            }
            match case {
                Case::Away | Case::AwayBack => {
                    v.navigate_inner_with_mode(
                        Selection::Account(unrelated),
                        false,
                        NavigationMode::LocalHistory,
                        w,
                        cx,
                    );
                    assert!(v.selection == Selection::Account(unrelated));
                    if case == Case::AwayBack {
                        v.navigate_inner_with_mode(
                            Selection::Room(room),
                            false,
                            NavigationMode::LocalHistory,
                            w,
                            cx,
                        );
                        assert!(v.selection == Selection::Room(room));
                        assert_ne!(v.profile_switch_route_generation, scope.0);
                    }
                    assert!(
                        pin.owns_lease(v.busy.get(&room)) && pin.owns_lease(v.busy.get(&member))
                    );
                }
                Case::StaleDisk => {
                    let mut newer = v.data.clone();
                    newer.account_mut(unrelated).unwrap().name = "newer fixture".into();
                    v.store.save(&newer).unwrap();
                }
                Case::RoomReplacement => {
                    v.busy.insert(room, competitor.clone());
                }
                Case::MemberReplacement => {
                    v.busy.insert(member, competitor.clone());
                }
                Case::Rekey => {
                    v.credentials
                        .set(member, "synthetic-new-token".into())
                        .unwrap();
                    let mut newer = v.data.clone();
                    newer.account_mut(unrelated).unwrap().name = "newer stale fixture".into();
                    v.store.save(&newer).unwrap();
                }
                Case::Cancelled => flag.store(true, Ordering::Release),
                Case::Stopped => v.stop(room, cx),
                _ => {}
            }
            let raw = std::fs::read(&workspace).unwrap();
            let group_before = v.data.rooms[0].clone();
            v.status = "unchanged fixture status".into();
            v.finish_dot_room_worker(room, member, &pin, scope, completion, cx);
            assert_eq!(v.data.messages(member)[0], previous);
            assert_eq!(v.data.messages(member).len(), 2);
            assert_eq!(v.data.messages(member)[1].id, mid);
            assert!(v.data.messages(member)[1].remote_id.is_none());
            assert!(v.data.messages(other).is_empty() && v.data.messages(unrelated).is_empty());
            assert!(!v.dot_challenge_holds.blocks_schedule(other));
            assert!(!v.dot_challenge_holds.blocks_schedule(unrelated));
            for sid in &sids[2..] {
                assert_eq!(
                    v.data.schedules.iter().find(|s| s.id == *sid),
                    schedules.iter().find(|s| s.id == *sid)
                );
            }
            if matches!(
                case,
                Case::Current | Case::Compact | Case::Away | Case::AwayBack
            ) {
                assert!(v.dot_challenge_holds.blocks_automatic(member));
                assert!(!v.dot_challenge_holds.schedule_pause_pending(member));
                assert!(!v.busy.contains_key(&room) && !v.busy.contains_key(&member));
                let mut unknown = expected.clone();
                unknown.delivery = Delivery::Unknown;
                assert_eq!(v.data.messages(member)[1], unknown);
                let after = &v.data.rooms[0];
                assert_eq!(
                    after.paused,
                    Some(conclave::room::PauseReason::DeliveryUnknown)
                );
                assert!(after.active.is_none());
                assert_eq!(after.queue, group_before.queue);
                assert_eq!(after.messages, group_before.messages);
                assert_eq!(after.member_deliveries, group_before.member_deliveries);
                assert_eq!(after.turns, group_before.turns);
                assert_eq!(after.visits, group_before.visits);
                for sid in &sids[..2] {
                    assert!(
                        v.data
                            .schedules
                            .iter()
                            .find(|s| s.id == *sid)
                            .unwrap()
                            .next_at_ms
                            .is_none()
                    );
                }
                let disk: Snapshot =
                    serde_json::from_slice(&std::fs::read(&workspace).unwrap()).unwrap();
                assert_eq!(disk.messages(member), v.data.messages(member));
                assert_eq!(
                    serde_json::to_value(&disk.rooms).unwrap(),
                    serde_json::to_value(&v.data.rooms).unwrap()
                );
                assert_eq!(disk.schedules, v.data.schedules);
                if matches!(case, Case::Away | Case::AwayBack) {
                    assert_eq!(v.status, "unchanged fixture status");
                } else {
                    assert!(v.status.contains("No retry"));
                }
                if case == Case::Current {
                    assert_eq!(v.group_watch, Some(watch));
                    assert!(
                        v.group_observation_leases
                            .get(&other)
                            .is_some_and(|lease| Arc::ptr_eq(&lease.flag, &other_flag))
                    );
                    assert!(
                        v.busy
                            .get(&other)
                            .is_some_and(|lease| Arc::ptr_eq(lease, &other_flag))
                    );
                    assert!(!other_flag.load(Ordering::Acquire));
                }
            } else if case == Case::StaleDisk {
                assert!(v.dot_challenge_holds.blocks_automatic(member));
                assert!(v.dot_challenge_holds.schedule_pause_pending(member));
                assert!(pin.owns_lease(v.busy.get(&room)) && pin.owns_lease(v.busy.get(&member)));
                assert_eq!(v.data.messages(member)[1], expected);
                assert_eq!(
                    serde_json::to_value(&v.data.rooms[0]).unwrap(),
                    serde_json::to_value(&group_before).unwrap()
                );
                assert_eq!(v.data.schedules, schedules);
                assert_eq!(std::fs::read(&workspace).unwrap(), raw);
                assert!(v.status.contains("before closing or restarting Conclave"));
                std::fs::write(&workspace, claim_raw).unwrap();
                v.navigate(Selection::Schedules, w, cx);
                for (index, sid) in sids[..2].iter().enumerate() {
                    let row = v
                        .data
                        .schedules
                        .iter()
                        .find(|s| s.id == *sid)
                        .unwrap()
                        .clone();
                    let action = v.schedule_toggle_pin(&row).unwrap();
                    v.execute_schedule_row_action(&action, w, cx);
                    assert_eq!(
                        v.dot_challenge_holds.schedule_pause_pending(member),
                        index == 0
                    );
                }
                assert!(v.dot_challenge_holds.blocks_automatic(member));
                assert!(pin.owns_lease(v.busy.get(&room)) && pin.owns_lease(v.busy.get(&member)));
                let disk: Snapshot =
                    serde_json::from_slice(&std::fs::read(&workspace).unwrap()).unwrap();
                assert_eq!(disk.messages(member), v.data.messages(member));
                assert_eq!(
                    serde_json::to_value(&disk.rooms[0]).unwrap(),
                    serde_json::to_value(&group_before).unwrap()
                );
                assert_eq!(disk.schedules, v.data.schedules);
            } else {
                assert!(!v.dot_challenge_holds.blocks_schedule(member));
                assert_eq!(v.data.schedules, schedules);
                assert_eq!(v.data.messages(member)[1], expected);
                assert_eq!(
                    serde_json::to_value(&v.data.rooms[0]).unwrap(),
                    serde_json::to_value(&group_before).unwrap()
                );
                assert_eq!(std::fs::read(&workspace).unwrap(), raw);
                match case {
                    Case::RoomReplacement => {
                        assert!(
                            v.busy
                                .get(&room)
                                .is_some_and(|lease| Arc::ptr_eq(lease, &competitor))
                        );
                        assert!(!v.busy.contains_key(&member));
                    }
                    Case::MemberReplacement => {
                        assert!(
                            v.busy
                                .get(&member)
                                .is_some_and(|lease| Arc::ptr_eq(lease, &competitor))
                        );
                        assert!(!v.busy.contains_key(&room));
                    }
                    _ => assert!(v.busy.is_empty()),
                }
                assert!(!competitor.load(Ordering::Acquire));
                assert_eq!(v.status, "unchanged fixture status");
            }
            v.credentials.remove(member);
            v.stop_dot_watch();
            v.set_group_watch(None);
            v.group_observation_leases.remove(&other);
            v.busy.remove(&other);
            cx.notify();
        });
        w.render_frame(cx);
    })
    .unwrap();
    app.run_until_parked();
    app.quit();
    app.run_until_parked();
    assert_eq!(
        proxy.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}
