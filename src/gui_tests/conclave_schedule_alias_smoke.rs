//! Local GUI schedule admission gate. No account credential, transport or
//! scheduled provider call is installed by this fixture.
use super::{Selection, View};
use conclave::{Account, Provider, Snapshot, Store};
use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, WindowOptions};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{Arc, atomic::AtomicBool},
};

// Use the real Kit application window, including its Base Root/component
// WindowState. A bare TestAppContext::add_window(View) does not install
// the overlay state required by ordinary View::render.
fn open_fixture(
    cx: &mut gpui_kit::TestAppContext,
    store: Store,
    state: Snapshot,
) -> (AnyWindowHandle, Entity<View>) {
    let cell = Rc::new(RefCell::new(None::<Entity<View>>));
    let capture = cell.clone();
    cx.update(gpui_kit::init);
    let opening = cx.update(move |app| {
        gpui_kit::open_window(
            WindowOptions {
                focus: false,
                show: false,
                ..Default::default()
            },
            app,
            move |w, cx| {
                let v = cx.new(move |cx| View::new(store, state, w, cx));
                *capture.borrow_mut() = Some(v.clone());
                v
            },
        )
    });
    cx.run_until_parked();
    let handle = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = cell.borrow_mut().take().unwrap();
    (handle, view)
}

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
            let (window, view) = open_fixture(&mut cx, store, state);
            cx.update_window(window, |_, _, cx| {
                view.update(cx, |v, cx| {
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

#[test]
fn reverse_direct_alias_gate_preserves_text_and_reviewed_media() {
    use super::{DotFilesDraft, DotImageDraft};
    std::thread::Builder::new()
        .name("direct-alias-gui".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let mut cx = gpui_kit::TestAppContext::build(
                gpui_kit::TestDispatcher::new(0),
                Some("direct-alias-gui"),
            );
            let dir = tempfile::tempdir().unwrap();
            let store = Store::new(dir.path().join("workspace.json"))
                .lock()
                .unwrap();
            let mut state = Snapshot::default();
            let mut a = Account::new("A", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            let mut b = Account::new("B", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some("shared-profile".into());
            b.remote_profile = a.remote_profile.clone();
            a.remote_room = Some("room-a".into());
            b.remote_room = Some("room-b".into());
            state.add_account(a.clone()).unwrap();
            state.add_account(b.clone()).unwrap();
            store.save(&state).unwrap();
            let before = std::fs::read(store.path()).unwrap();
            std::fs::write(dir.path().join("fixture.txt"), "local fixture").unwrap();
            let (window, view) = open_fixture(&mut cx, store, state);
            cx.update_window(window, |_, w, cx| {
                view.update(cx, |v, cx| {
                    v.selection = Selection::Account(b.id);
                    // An exact same-account observer may coexist with ordinary text,
                    // but never with media or a duplicate local route.
                    let stopped = Arc::new(AtomicBool::new(true));
                    v.dot_live = Some((b.clone(), stopped.clone()));
                    assert!(!v.direct_dot_text_send_blocked(b.id));
                    assert!(v.direct_dot_send_blocked(b.id));
                    assert!(v.direct_dot_text_send_blocked(a.id));
                    v.dot_live = Some((a.clone(), stopped.clone()));
                    assert!(v.direct_dot_text_send_blocked(b.id));
                    v.dot_live = None;
                    v.busy.insert(a.id, stopped);
                    v.composer
                        .update(cx, |i, cx| i.set_value("ordinary local draft", w, cx));
                    v.send_account(b.id, w, cx);
                    assert!(v.status.contains("alias operation"), "{}", v.status);
                    assert_eq!(v.composer.read(cx).value().as_ref(), "ordinary local draft");
                    let mut raw = std::io::Cursor::new(Vec::new());
                    image::RgbImage::from_pixel(16, 16, image::Rgb([10, 20, 30]))
                        .write_to(&mut raw, image::ImageFormat::Png)
                        .unwrap();
                    let image =
                        conclave::attachment::PreparedImage::decode(&raw.into_inner()).unwrap();
                    let preview = Arc::new(gpui_kit::Image::from_bytes(
                        gpui_kit::ImageFormat::Png,
                        image.png().to_vec(),
                    ));
                    v.dot_pane = super::DotPane::Media;
                    v.inspector = true;
                    let source = v.image_source_pin(&b, cx).unwrap();
                    v.dot_image = Some(DotImageDraft {
                        target: b.clone(),
                        source,
                        image: Arc::new(image),
                        preview,
                    });
                    let pin = v.image_send_pin(b.id, cx).unwrap();
                    v.status = "Synthetic before image send".into();
                    v.send_dot_image(&pin, w, cx);
                    assert!(v.status.contains("alias operation"), "{}", v.status);
                    assert!(v.dot_image.is_some());
                    assert_eq!(v.composer.read(cx).value().as_ref(), "ordinary local draft");
                    v.dot_image = None;
                    let root = dir.path().to_string_lossy().into_owned();
                    let rows = format!(
                        "{} | fixture.txt | text/plain",
                        dir.path().join("fixture.txt").display()
                    );
                    v.workspace_root
                        .update(cx, |i, cx| i.set_value(root.clone(), w, cx));
                    v.dot_files_input
                        .update(cx, |i, cx| i.set_value(rows.clone(), w, cx));
                    let draft =
                        DotFilesDraft::open(&b, root, rows, "ordinary local draft".into()).unwrap();
                    let approval = draft.journal.approval_sha256.clone();
                    v.dot_files = Some(draft);
                    v.send_dot_files(b.id, w, cx);
                    assert!(v.status.contains("alias operation"), "{}", v.status);
                    assert_eq!(
                        v.dot_files.as_ref().unwrap().journal.approval_sha256,
                        approval
                    );
                    assert_eq!(v.composer.read(cx).value().as_ref(), "ordinary local draft");
                    assert!(v.credentials.is_empty());
                    assert!(v.data.messages(a.id).is_empty());
                    assert!(v.data.messages(b.id).is_empty());
                    assert_eq!(std::fs::read(v.store.path()).unwrap(), before);
                    assert!(v.busy.contains_key(&a.id));
                })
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
