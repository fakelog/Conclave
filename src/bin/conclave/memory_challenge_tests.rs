//! Genuine held Fast/Verified read plans; no adapter, provider, or host portal.
use super::*;
use conclave::schedule::Schedule;
use gpui_kit::test::TestWindowExt;
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Case {
    Current,
    Generic403,
    HiddenPath,
    Away,
    Replacement,
    Rekey,
    Cancelled,
    StaleDisk,
}

#[::core::prelude::v1::test]
fn native_memory_exports_reported_challenge_exact_read_without_output() {
    for verified in [false, true] {
        for case in [
            Case::Current,
            Case::Generic403,
            Case::HiddenPath,
            Case::Away,
            Case::Replacement,
            Case::Rekey,
            Case::Cancelled,
            Case::StaleDisk,
        ] {
            std::thread::Builder::new()
                .name(format!("memory-challenge-{verified}-{case:?}"))
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise(verified, case))
                .unwrap()
                .join()
                .unwrap();
        }
    }
}

fn exercise(verified: bool, case: Case) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("private.md");
    let replacement_path = dir.path().join("replacement.md");
    let workspace = dir.path().join("workspace.json");
    let store = Store::new(workspace.clone()).lock().unwrap();
    let mut data = Snapshot::default();
    let proxy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    proxy.set_nonblocking(true).unwrap();
    let mut ids = Vec::new();
    for name in ["selected", "other"] {
        let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.set_dot_account_id(&format!("fixture-{name}-workspace"))
            .unwrap();
        a.remote_profile = Some(format!("fixture-{name}-profile"));
        a.remote_room = Some(format!("fixture-{name}-room"));
        a.proxy = Some(format!("http://{}", proxy.local_addr().unwrap()));
        ids.push(a.id);
        data.add_account(a).unwrap();
    }
    let id = ids[0];
    let other = ids[1];
    let now = conclave::now_ms();
    let mut sids = Vec::new();
    for (aid, label) in [(id, "first"), (id, "second"), (other, "other")] {
        sids.push(
            data.add_schedule(
                Schedule::new(
                    data.account(aid).unwrap().clone(),
                    label,
                    "future synthetic",
                    now,
                    120,
                    Some(120),
                )
                .unwrap(),
            )
            .unwrap(),
        );
    }
    let schedules = data.schedules.clone();
    store.save(&data).unwrap();
    let baseline = std::fs::read(&workspace).unwrap();
    let cell = Rc::new(RefCell::new(None::<Entity<View>>));
    let capture = cell.clone();
    let mut app =
        gpui_kit::TestAppContext::build(gpui_kit::TestDispatcher::new(0), Some("memory-challenge"));
    app.update(gpui_kit::init);
    let opening = app.update(move |cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Default::default(),
                    size: if verified {
                        size(px(1024.), px(768.))
                    } else {
                        size(px(1440.), px(900.))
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
        w.render_frame(cx);
        w.click(SharedString::from(format!("account-{id}")), cx);
        w.click("workbench-category-Memory", cx);
        crate::open_inspector_section(w, "dot-pane-Goals", cx);
        view.update(cx, |v, cx| {
            v.stop_dot_watch();
            v.set_group_watch(None);
            v.fast_memory_fixture_hold = true;
            v.verified_memory_fixture_hold = true;
            v.credentials
                .set(id, "synthetic-memory-token".into())
                .unwrap();
            v.dot_memory_path
                .update(cx, |i, cx| i.set_value(path.to_str().unwrap(), w, cx));
            cx.notify();
        });
    })
    .unwrap();
    app.run_until_parked();
    app.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        let button = if verified {
            "dot-memory-snapshot-verified"
        } else {
            "dot-memory-snapshot"
        };
        crate::reveal_inspector_section(w, button, cx);
        assert_ne!(w.find(button).disabled(), Some(true));
        w.click(button, cx);
        let v = view.read(cx);
        assert!(v.busy.contains_key(&id));
        assert_eq!(v.verified_memory_fixture_plan.is_some(), verified);
        assert_eq!(v.fast_memory_fixture.is_some(), !verified);
    })
    .unwrap();
    let competitor = Arc::new(AtomicBool::new(false));
    app.update_window(window, |_, w, cx| {
        view.update(cx, |v, cx| {
            let actual = v.busy.get(&id).unwrap().clone();
            match case {
                Case::HiddenPath => {
                    v.dot_memory_path.update(cx, |i, cx| {
                        i.set_value(replacement_path.to_str().unwrap(), w, cx);
                        cx.emit(gpui_kit::component::input::InputEvent::Change);
                    });
                    v.reconcile_verified_memory_path(cx);
                    assert_eq!(actual.load(Ordering::Acquire), verified);
                }
                Case::Away => {
                    v.navigate_inner_with_mode(
                        Selection::Account(other),
                        false,
                        NavigationMode::LocalHistory,
                        w,
                        cx,
                    );
                    assert!(v.selection == Selection::Account(other));
                    assert_eq!(actual.load(Ordering::Acquire), verified);
                }
                Case::Replacement => {
                    v.busy.insert(id, competitor.clone());
                }
                Case::Rekey => {
                    v.credentials
                        .set(id, "synthetic-memory-key-replaced".into())
                        .unwrap();
                }
                Case::Cancelled => {
                    if verified {
                        v.cancel_verified_memory_export();
                    } else {
                        actual.store(true, Ordering::Release);
                    }
                }
                Case::StaleDisk => {
                    let mut newer = v.data.clone();
                    newer.account_mut(other).unwrap().name = "newer fixture".into();
                    v.store.save(&newer).unwrap();
                }
                _ => {}
            }
            v.status = "unchanged fixture status".into();
        });
    })
    .unwrap();
    app.run_until_parked();
    let raw = std::fs::read(&workspace).unwrap();
    app.update_window(window, |_, w, cx| {
        view.update(cx, |v, cx| {
            let error = if case == Case::Generic403 {
                Error::Http(403)
            } else {
                Error::DotChallenge
            };
            if verified {
                v.fail_verified_memory_challenge_fixture(error, w, cx);
            } else {
                let held = v
                    .fast_memory_fixture
                    .take()
                    .expect("original held Fast plan");
                v.finish_fast_memory(held, Err(error), w, cx);
            }
            assert!(!path.exists() && !replacement_path.exists());
            assert!(v.verified_memory_fixture_review().is_none());
            assert!(v.data.messages(id).is_empty() && v.data.messages(other).is_empty());
            assert!(!v.dot_challenge_holds.blocks_schedule(other));
            assert_eq!(
                v.data.schedules.iter().find(|s| s.id == sids[2]),
                schedules.iter().find(|s| s.id == sids[2])
            );
            let current = case == Case::Current
                || (!verified && matches!(case, Case::HiddenPath | Case::Away));
            if current {
                assert!(v.dot_challenge_holds.blocks_automatic(id));
                assert!(!v.dot_challenge_holds.schedule_pause_pending(id));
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
                assert_eq!(disk.schedules, v.data.schedules);
                assert_eq!(
                    serde_json::to_value(&disk.conversations).unwrap(),
                    serde_json::to_value(&v.data.conversations).unwrap()
                );
                if case == Case::Current {
                    assert!(v.status.contains("snapshot not saved") && v.status.contains("paused"));
                } else {
                    assert_eq!(v.status, "unchanged fixture status");
                }
            } else if case == Case::StaleDisk {
                assert!(v.dot_challenge_holds.blocks_automatic(id));
                assert!(v.dot_challenge_holds.schedule_pause_pending(id));
                assert!(v.status.contains("before closing or restarting Conclave"));
                assert_eq!(v.data.schedules, schedules);
                assert_eq!(std::fs::read(&workspace).unwrap(), raw);
                // Only the read lease retires; existing explicit Pause can
                // recover the session gate after restoring fixture prior.
                assert!(v.busy.is_empty());
                std::fs::write(&workspace, &baseline).unwrap();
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
                    assert_eq!(v.dot_challenge_holds.schedule_pause_pending(id), index == 0);
                }
                assert!(v.dot_challenge_holds.blocks_automatic(id));
                let disk: Snapshot =
                    serde_json::from_slice(&std::fs::read(&workspace).unwrap()).unwrap();
                assert_eq!(disk.schedules, v.data.schedules);
            } else {
                assert!(!v.dot_challenge_holds.blocks_schedule(id));
                assert_eq!(v.data.schedules, schedules);
                assert_eq!(std::fs::read(&workspace).unwrap(), raw);
                if case != Case::Generic403 {
                    assert_eq!(v.status, "unchanged fixture status");
                }
            }
            if case == Case::Replacement {
                assert!(
                    v.busy
                        .get(&id)
                        .is_some_and(|flag| Arc::ptr_eq(flag, &competitor))
                );
                assert!(!competitor.load(Ordering::Acquire));
            } else {
                assert!(v.busy.is_empty());
                assert!(v.verified_memory_pending.is_none());
            }
            v.credentials.remove(id);
            v.stop_dot_watch();
            v.set_group_watch(None);
            cx.notify();
        });
        w.render_frame(cx);
    })
    .unwrap();
    app.run_until_parked();
    app.quit();
    app.run_until_parked();
    assert!(!path.exists() && !replacement_path.exists());
    assert_eq!(
        proxy.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}
