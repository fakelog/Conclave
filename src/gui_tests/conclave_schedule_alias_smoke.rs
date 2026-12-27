//! Local GUI schedule admission gate. No account credential, transport or
//! scheduled provider call is installed by this fixture.
use super::{Selection, View};
use conclave::{Account, Provider, Snapshot, Store};
use gpui_kit::AppContext as _;
use std::sync::{Arc, atomic::AtomicBool};

#[test]
fn schedule_alias_ui_respects_reply_observer_and_cancelled_worker_leases() {
    std::thread::Builder::new()
        .name("schedule-alias-gui".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let dispatcher = gpui_kit::TestDispatcher::new(0);
            let mut cx = gpui_kit::TestAppContext::build(dispatcher, Some("schedule-alias-gui"));
            let dir = tempfile::tempdir().unwrap();
            let store = Store::new(dir.path().join("workspace.json"))
                .lock()
                .unwrap();
            let mut state = Snapshot::default();
            let mut accounts = Vec::new();
            for (name, profile, room) in [
                ("A", "shared-profile", "room-a"),
                ("B", "shared-profile", "room-b"),
                ("C", "other-profile", "room-c"),
            ] {
                let mut a =
                    Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
                a.remote_profile = Some(profile.into());
                a.remote_room = Some(room.into());
                state.add_account(a.clone()).unwrap();
                accounts.push(a);
            }
            let (a, b, c) = (accounts[0].clone(), accounts[1].id, accounts[2].id);
            store.save(&state).unwrap();
            let before = std::fs::read(store.path()).unwrap();
            cx.update(gpui_kit::init);
            let window = cx.add_window(move |w, cx| View::new(store, state, w, cx));
            window
                .update(&mut cx, |v, _, cx| {
                    assert!(!v.schedule_route_busy(b));
                    assert!(!v.schedule_route_busy(c));
                    v.selection = Selection::Account(a.id);
                    // A failed, still-explicit reply intent must also block
                    // other local UUIDs for the same remote Dot.
                    v.dot_reply_blocked = true;
                    assert!(v.schedule_route_busy(b));
                    assert!(!v.schedule_route_busy(c));
                    v.dot_reply_blocked = false;
                    let stopped = Arc::new(AtomicBool::new(true));
                    v.dot_watch_leases.insert(a.id, stopped.clone());
                    assert!(v.schedule_route_busy(b));
                    assert!(!v.schedule_route_busy(c));
                    v.dot_watch_leases.remove(&a.id);
                    v.dot_live = Some((a.clone(), stopped.clone()));
                    assert!(v.schedule_route_busy(b));
                    assert!(!v.schedule_route_busy(c));
                    v.dot_live = None;
                    v.busy.insert(a.id, stopped);
                    assert!(v.schedule_route_busy(b));
                    assert!(!v.schedule_route_busy(c));
                    v.busy.remove(&a.id);
                    assert!(!v.schedule_route_busy(b));
                    assert!(v.credentials.is_empty());
                    assert!(v.data.schedules.is_empty());
                    assert_eq!(std::fs::read(v.store.path()).unwrap(), before);
                    cx.notify();
                })
                .unwrap();
            cx.run_until_parked();
            cx.quit();
            cx.run_until_parked();
        })
        .unwrap()
        .join()
        .unwrap();
}
