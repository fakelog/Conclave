//! Exact local Native turn claims and actual GUI completion callback only.
use super::*;
use conclave::{
    dot_native::NativeMessageObservation, dot_native_commit::NativeClaimSpec, schedule::Schedule,
};
use gpui_kit::test::TestWindowExt;
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Case {
    Current,
    Resume,
    CurrentAway,
    PaneAway,
    StaleAway,
    Generic403,
    StaleDisk,
    Replacement,
    Credential,
    Cancelled,
    FailedEvent,
    Accepted,
    Terminal,
    AcceptedCancelledSuccess,
}

#[::core::prelude::v1::test]
fn native_durable_turn_challenge_atomic_exact_worker_and_legacy_receipts() {
    for case in [
        Case::Current,
        Case::Resume,
        Case::CurrentAway,
        Case::PaneAway,
        Case::StaleAway,
        Case::Generic403,
        Case::StaleDisk,
        Case::Replacement,
        Case::Credential,
        Case::Cancelled,
        Case::FailedEvent,
        Case::Accepted,
        Case::Terminal,
        Case::AcceptedCancelledSuccess,
    ] {
        std::thread::Builder::new()
            .name(format!("native-turn-challenge-{case:?}"))
            .stack_size(64 * 1024 * 1024)
            .spawn(move || exercise(case))
            .unwrap()
            .join()
            .unwrap();
    }
}

fn exercise(case: Case) {
    let mut data = Snapshot::default();
    let proxy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    proxy.set_nonblocking(true).unwrap();
    let mut ids = Vec::new();
    for name in ["native-fixture", "other-fixture"] {
        let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some(format!("profile-{name}"));
        a.remote_room = Some(format!("room-{name}"));
        // Native's exact route intentionally rejects a proxy. The Native
        // account receives only the direct synthetic callback, never an
        // Adapter; the unrelated account keeps the unused loopback sentinel.
        if name == "other-fixture" {
            a.proxy = Some(format!("http://{}", proxy.local_addr().unwrap()));
        }
        ids.push(a.id);
        data.add_account(a).unwrap();
    }
    let aid = ids[0];
    let other = ids[1];
    let now = conclave::now_ms();
    let mut sids = Vec::new();
    for (id, name) in [(aid, "first"), (aid, "second"), (other, "other")] {
        sids.push(
            data.add_schedule(
                Schedule::new(
                    data.account(id).unwrap().clone(),
                    name,
                    "synthetic schedule",
                    now,
                    120,
                    Some(120),
                )
                .unwrap(),
            )
            .unwrap(),
        );
    }
    let schedules_before = data.schedules.clone();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let store = Store::new(path.clone()).lock().unwrap();
    store.save(&data).unwrap();
    let cell = Rc::new(RefCell::new(None::<Entity<View>>));
    let capture = cell.clone();
    let mut app = gpui_kit::HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(gpui_kit::assets::Assets),
        gpui_kit::platform::current_headless_renderer,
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
    let handle = app.update(|cx| cx.windows().last().copied()).unwrap();
    drop(opening);
    let view = cell.borrow_mut().take().unwrap();
    app.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            v.navigate_inner_with_mode(
                Selection::Account(aid),
                false,
                NavigationMode::LocalHistory,
                w,
                cx,
            );
            v.dot_pane = DotPane::Native;
            v.stop_dot_watch();
            v.set_group_watch(None);
            v.credentials
                .set(aid, "synthetic-native-turn-token".into())
                .unwrap();
            let pin =
                WorkerRoutePin::capture(&v.data, &v.credentials, aid, RouteUse::Direct).unwrap();
            let account = pin.account().clone();
            let mode = if case == Case::Resume {
                NativeMode::ExplicitResume
            } else {
                NativeMode::ExistingThread
            };
            let claim = v
                .store
                .claim_native_turn(
                    &mut v.data,
                    NativeClaimSpec {
                        account: &account,
                        thread: "th-fixture",
                        mode,
                        model: "gpt-6-astra",
                        effort: "medium",
                        prompt: "literal native prompt",
                    },
                    now,
                )
                .unwrap();
            let target = claim.draft().target().clone();
            let rid = claim.id();
            let flag = v.native_begin_turn_lease(&account, rid, target.clone(), pin.cancellation());
            let message = NativeMessageObservation {
                item_id: "fixture-item".into(),
                text: "durable item".into(),
            };
            let observation = || NativeTurnObservation {
                target: target.clone(),
                turn_id: "fixture-turn".into(),
                messages: vec![message.clone()],
                tools: vec![],
            };
            if matches!(
                case,
                Case::Accepted | Case::Terminal | Case::AcceptedCancelledSuccess
            ) {
                v.store
                    .commit_native_event(
                        &mut v.data,
                        &account,
                        rid,
                        &target,
                        NativeTurnEvent::Accepted {
                            turn_id: "fixture-turn".into(),
                        },
                        now + 1,
                    )
                    .unwrap();
                v.store
                    .commit_native_event(
                        &mut v.data,
                        &account,
                        rid,
                        &target,
                        NativeTurnEvent::Message(message.clone()),
                        now + 2,
                    )
                    .unwrap();
                if case == Case::Terminal {
                    v.store
                        .commit_native_finish(
                            &mut v.data,
                            &account,
                            rid,
                            &target,
                            Ok(observation()),
                            now + 3,
                        )
                        .unwrap();
                }
            }
            let original = std::fs::read(&path).unwrap();
            let journal_before = v.data.native_journal.clone();
            let replacement = Arc::new(AtomicBool::new(false));
            if matches!(case, Case::CurrentAway | Case::StaleAway) {
                v.navigate_inner_with_mode(
                    Selection::Account(other),
                    false,
                    NavigationMode::LocalHistory,
                    w,
                    cx,
                );
                assert!(v.selection == Selection::Account(other));
                assert!(v.native_lease_matches(aid, &flag));
            } else if case == Case::PaneAway {
                v.dot_pane = DotPane::Chat;
            }
            v.status = "unchanged fixture status".into();
            match case {
                Case::StaleDisk => {
                    let mut newer = v.data.clone();
                    newer.account_mut(other).unwrap().name = "newer fixture".into();
                    v.store.save(&newer).unwrap();
                }
                Case::Replacement => {
                    v.native_begin_turn_lease(&account, rid, target.clone(), replacement.clone());
                }
                Case::Credential | Case::StaleAway => {
                    v.credentials
                        .set(aid, "synthetic-new-credential".into())
                        .unwrap();
                    // Simulate a newer durable prior too. Stale typed evidence
                    // cannot overwrite it through ordinary local draining.
                    let mut newer = v.data.clone();
                    newer.account_mut(other).unwrap().name = "newer stale fixture".into();
                    v.store.save(&newer).unwrap();
                }
                Case::Cancelled | Case::AcceptedCancelledSuccess => {
                    flag.store(true, Ordering::Release);
                }
                _ => {}
            }
            let raw = std::fs::read(&path).unwrap();
            let result = match case {
                Case::Generic403 => Err(Error::Http(403)),
                Case::AcceptedCancelledSuccess => Ok(observation()),
                _ => Err(Error::DotChallenge),
            };
            v.finish_native_turn_worker(&pin, &claim, result, case == Case::FailedEvent, cx);
            assert!(!v.dot_challenge_holds.blocks_schedule(other));
            assert_eq!(
                v.data.schedules.iter().find(|s| s.id == sids[2]),
                schedules_before.iter().find(|s| s.id == sids[2])
            );
            assert!(v.data.messages(aid).is_empty() && v.data.messages(other).is_empty());
            match case {
                Case::Current | Case::Resume | Case::CurrentAway | Case::PaneAway => {
                    assert!(v.dot_challenge_holds.blocks_automatic(aid));
                    assert!(!v.dot_challenge_holds.schedule_pause_pending(aid));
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
                    let row = v.data.native_journal.get(rid).unwrap();
                    assert_eq!(row.state(), NativeState::Unknown);
                    assert_eq!(row.prompt(), "literal native prompt");
                    assert_eq!(row.mode(), mode);
                    assert!(row.remote_turn_id().is_none());
                    if matches!(case, Case::CurrentAway | Case::PaneAway) {
                        assert_eq!(v.status, "unchanged fixture status");
                    } else {
                        assert!(v.status.contains("No retry"));
                    }
                    let disk: Snapshot =
                        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
                    assert_eq!(disk.native_journal, v.data.native_journal);
                    assert_eq!(disk.schedules, v.data.schedules);
                    assert!(
                        v.busy.is_empty()
                            && v.native.jobs.is_empty()
                            && v.native.turn_leases.is_empty()
                    );
                }
                Case::StaleDisk => {
                    assert!(v.dot_challenge_holds.blocks_automatic(aid));
                    assert!(v.dot_challenge_holds.schedule_pause_pending(aid));
                    assert!(v.native_lease_matches(aid, &flag));
                    assert!(
                        v.native
                            .turn_leases
                            .get(&aid)
                            .is_some_and(|lease| Arc::ptr_eq(&lease.flag, &flag))
                    );
                    assert_eq!(v.data.native_journal, journal_before);
                    assert_eq!(v.data.schedules, schedules_before);
                    assert_eq!(std::fs::read(&path).unwrap(), raw);
                    assert!(v.status.contains("before closing or restarting Conclave"));
                    // Recover synthetic prior bytes, then exercise existing
                    // explicit Pause row actions even under the retained lease.
                    std::fs::write(&path, original).unwrap();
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
                            v.dot_challenge_holds.schedule_pause_pending(aid),
                            index == 0
                        );
                    }
                    assert!(v.dot_challenge_holds.blocks_automatic(aid));
                    assert!(v.native_lease_matches(aid, &flag));
                    let disk: Snapshot =
                        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
                    assert_eq!(disk.native_journal, journal_before);
                    assert_eq!(disk.schedules, v.data.schedules);
                }
                Case::Generic403 | Case::AcceptedCancelledSuccess => {
                    assert!(!v.dot_challenge_holds.blocks_schedule(aid));
                    assert_eq!(v.data.schedules, schedules_before);
                    let row = v.data.native_journal.get(rid).unwrap();
                    assert_eq!(
                        row.state(),
                        if case == Case::Generic403 {
                            NativeState::Unknown
                        } else {
                            NativeState::Completed
                        }
                    );
                    let disk: Snapshot =
                        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
                    assert_eq!(disk.native_journal, v.data.native_journal);
                    assert_eq!(disk.schedules, schedules_before);
                    assert!(
                        v.busy.is_empty()
                            && v.native.jobs.is_empty()
                            && v.native.turn_leases.is_empty()
                    );
                }
                _ => {
                    assert!(!v.dot_challenge_holds.blocks_schedule(aid));
                    assert_eq!(v.data.schedules, schedules_before);
                    assert_eq!(v.data.native_journal, journal_before);
                    assert_eq!(std::fs::read(&path).unwrap(), raw);
                    if case == Case::Replacement {
                        assert!(v.native_lease_matches(aid, &replacement));
                        assert!(!replacement.load(Ordering::Acquire));
                        assert_eq!(v.status, "unchanged fixture status");
                    } else {
                        if matches!(case, Case::Credential | Case::StaleAway | Case::Cancelled) {
                            assert_eq!(v.status, "unchanged fixture status");
                        }
                        assert!(
                            v.busy.is_empty()
                                && v.native.jobs.is_empty()
                                && v.native.turn_leases.is_empty()
                        );
                    }
                }
            }
            v.credentials.remove(aid);
            v.stop_dot_watch();
            v.set_group_watch(None);
            cx.notify();
        });
        w.render_frame(cx);
    })
    .unwrap();
    app.run_until_parked();
    app.update(|cx| cx.quit());
    app.run_until_parked();
    assert_eq!(
        proxy.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}
