//! Actual stock runtime controls; all fixture reads are inert and every
//! native test mutation is hard-cancelled before transport.
use super::{DotPane, Selection, View};
use conclave::{Account, Provider, Snapshot, Store, dot::RuntimeObservation};
use gpui_kit::{
    AppContext as _, Bounds, Entity, WindowBounds, WindowOptions, px, size, test::TestWindowExt,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[test]
fn native_selected_runtime_stale_review_and_observation_never_substitute() {
    std::thread::Builder::new()
        .name("selected-runtime-fixture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise)
        .unwrap()
        .join()
        .unwrap();
}

fn exercise() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let mut a = Account::new(
        "Runtime fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    a.remote_profile = Some("profile-runtime-fixture".into());
    a.remote_room = Some("room-runtime-fixture".into());
    let id = a.id;
    let before = RuntimeObservation {
        profile: a.remote_profile.clone().unwrap(),
        room: a.remote_room.clone().unwrap(),
        paused: false,
    };
    data.add_account(a.clone()).unwrap();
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
    let view = cell.borrow_mut().take().unwrap();
    let click = |name: &'static str, w: &mut gpui_kit::Window, cx: &mut gpui_kit::App| {
        w.render_frame(cx);
        crate::reveal_inspector_section(w, name, cx);
        w.render_frame(cx);
        assert_ne!(w.find(name).disabled(), Some(true));
        w.click(name, cx);
        w.render_frame(cx);
    };
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            v.navigate(Selection::Account(id), w, cx);
            v.credentials
                .set(id, "synthetic-selected-runtime-fixture".into())
                .unwrap();
            v.selected_runtime_fixture_read = Some(before.clone());
            v.inspector = true;
            assert!(v.open_inspector_pane(id, DotPane::Runtime, w, cx));
            cx.notify();
        });
        click("dot-runtime-read", w, cx);
    })
    .unwrap();
    cx.run_until_parked();
    let (stale_preview, stale_a) = cx
        .update_window(handle, |_, w, cx| {
            let preview = view.read(cx).selected_runtime_preview_pin(id).unwrap();
            click("dot-runtime-preview", w, cx);
            let a = view.read(cx).selected_runtime_review_pin().unwrap();
            view.update(cx, |v, _cx| {
                assert!(
                    v.dot_runtime_change
                        .as_ref()
                        .unwrap()
                        .change()
                        .desired_paused()
                );
                assert_eq!(v.dot_runtime_status.as_ref().unwrap().observed(), &before);
                v.selected_runtime_fixture_read = Some(RuntimeObservation {
                    paused: true,
                    ..before.clone()
                });
            });
            // Fresh explicit observation produces the opposite review B.
            click("dot-runtime-read", w, cx);
            (preview, a)
        })
        .unwrap();
    cx.run_until_parked();
    let stale_b = cx
        .update_window(handle, |_, w, cx| {
            click("dot-runtime-preview", w, cx);
            let b = view.read(cx).selected_runtime_review_pin().unwrap();
            assert!(stale_a != b);
            view.update(cx, |v, cx| {
                assert!(
                    !v.dot_runtime_change
                        .as_ref()
                        .unwrap()
                        .change()
                        .desired_paused()
                );
                v.apply_dot_runtime(&stale_a, w, cx);
                v.discard_runtime_review(&stale_a, w, cx);
                v.preview_dot_runtime(&stale_preview, w, cx);
                assert!(v.selected_runtime_review_pin().as_ref() == Some(&b));
                assert_eq!(v.selected_runtime_fixture_attempts, 0);
                assert!(v.busy.is_empty());
                assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
                // Pane ABA must invalidate even a byte-identical subsequent read.
                assert!(v.open_inspector_pane(id, DotPane::Profiles, w, cx));
                assert!(v.open_inspector_pane(id, DotPane::Runtime, w, cx));
                v.apply_dot_runtime(&b, w, cx);
                assert!(v.selected_runtime_review_pin().is_none());
            });
            click("dot-runtime-read", w, cx);
            b
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        click("dot-runtime-preview", w, cx);
        view.update(cx, |v, cx| {
            let current = v.selected_runtime_review_pin().unwrap();
            assert!(current != stale_b);
            v.apply_dot_runtime(&stale_b, w, cx);
            v.discard_runtime_review(&stale_b, w, cx);
            assert!(v.selected_runtime_review_pin().as_ref() == Some(&current));
            assert_eq!(v.selected_runtime_fixture_attempts, 0);
        });
        click("dot-runtime-confirm", w, cx);
        let v = view.read(cx);
        assert_eq!(v.selected_runtime_fixture_attempts, 1);
        assert_eq!(
            v.selected_runtime_fixture_last.as_ref(),
            Some(&(
                RuntimeObservation {
                    paused: true,
                    ..before.clone()
                },
                false
            ))
        );
        assert!(v.selected_runtime_review_pin().is_none());
        assert!(v.dot_runtime_change.is_none());
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, _, cx| {
        let v = view.read(cx);
        assert!(v.busy.is_empty());
        assert!(v.dot_runtime_status.is_none());
        assert!(v.dot_runtime_change.is_none());
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
    })
    .unwrap();
}
