//! Exact reviewed profile creation, including held asynchronous preview and
//! stale actions. No native test path constructs a provider Adapter.
use super::{DotPane, Selection, View};
use conclave::{Account, Provider, Snapshot, Store};
use gpui_kit::{
    AppContext as _, Bounds, Entity, WindowBounds, WindowOptions, px, size, test::TestWindowExt,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[test]
fn native_profile_create_exact_review_and_stale_preview_cannot_substitute() {
    std::thread::Builder::new()
        .name("profile-create-fixture".into())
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
        "Profile creation fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    a.set_dot_account_id("workspace-create-fixture").unwrap();
    a.remote_profile = Some("existing-profile-fixture".into());
    a.remote_room = Some("existing-room-fixture".into());
    let id = a.id;
    data.add_account(a.clone()).unwrap();
    store.save(&data).unwrap();
    let baseline = std::fs::read(store.path()).unwrap();
    let roster = serde_json::json!({"items":[{
        "id":"existing-profile-fixture","display_name":"Existing profile",
        "messaging_room_id":"existing-room-fixture","is_primary":true
    }],"has_more":false});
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
                .set(id, "synthetic-profile-create-fixture".into())
                .unwrap();
            v.profile_create_fixture_roster = Some(roster.clone());
            v.profile_create_fixture_hold = true;
            v.inspector = true;
            assert!(v.open_inspector_pane(id, DotPane::Profiles, w, cx));
            v.dot_create_name
                .update(cx, |i, cx| i.set_value("Pending preview", w, cx));
            v.dot_create_color
                .update(cx, |i, cx| i.set_value("blue", w, cx));
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        click("dot-create-preview", w, cx);
        view.update(cx, |v, cx| {
            assert!(v.profile_create_fixture_held.is_some());
            assert!(v.busy.contains_key(&id));
            assert!(v.dot_create_draft.is_none());
            v.dot_create_name
                .update(cx, |i, cx| i.set_value("Exact profile A", w, cx));
            v.dot_create_color
                .update(cx, |i, cx| i.set_value("red", w, cx));
        });
    })
    .unwrap();
    cx.run_until_parked();
    let stale_form = cx
        .update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                // Actual held read returned after the form changed; retire only
                // its original lease and never adopt its stale parsed roster.
                assert!(v.busy.contains_key(&id));
                v.finish_held_profile_create_preview(w, cx);
                assert!(v.busy.is_empty() && v.dot_create_draft.is_none());
                v.profile_create_fixture_hold = false;
                assert_eq!(v.profile_create_fixture_attempts, 0);
                cx.notify();
            });
            let stale = view.read(cx).profile_create_form_pin(id, cx).unwrap();
            click("dot-create-preview", w, cx);
            stale
        })
        .unwrap();
    cx.run_until_parked();
    let stale_a = cx
        .update_window(handle, |_, w, cx| {
            let review = view.read(cx).profile_create_review_pin(cx).unwrap();
            view.update(cx, |v, cx| {
                v.dot_create_name
                    .update(cx, |i, cx| i.set_value("Exact profile B", w, cx));
                v.dot_create_color
                    .update(cx, |i, cx| i.set_value("green", w, cx));
                v.apply_dot_creation(&review, w, cx);
                assert_eq!(v.profile_create_fixture_attempts, 0);
                assert_eq!(
                    v.dot_create_name.read(cx).value().as_ref(),
                    "Exact profile B"
                );
                assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
            });
            review
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        assert!(view.read(cx).profile_create_review_pin(cx).is_none());
        click("dot-create-preview", w, cx);
    })
    .unwrap();
    cx.run_until_parked();
    let stale_b = cx
        .update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                let current = v.profile_create_review_pin(cx).unwrap();
                assert!(current != stale_a);
                v.apply_dot_creation(&stale_a, w, cx);
                v.discard_profile_create_review(&stale_a, w, cx);
                v.preview_dot_creation(&stale_form, w, cx);
                assert!(v.profile_create_review_pin(cx).as_ref() == Some(&current));
                assert_eq!(v.profile_create_fixture_attempts, 0);
                assert!(v.busy.is_empty());
                assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
                v.credentials
                    .set(id, "synthetic-profile-create-rotated".into())
                    .unwrap();
                v.apply_dot_creation(&current, w, cx);
                assert_eq!(v.profile_create_fixture_attempts, 0);
                assert!(v.profile_create_review_pin(cx).is_none());
                cx.notify();
                current
            })
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            assert!(v.open_inspector_pane(id, DotPane::Goals, w, cx));
            assert!(v.open_inspector_pane(id, DotPane::Profiles, w, cx));
            v.apply_dot_creation(&stale_b, w, cx);
            assert_eq!(v.profile_create_fixture_attempts, 0);
            assert_eq!(
                v.dot_create_name.read(cx).value().as_ref(),
                "Exact profile B"
            );
        });
        click("dot-create-preview", w, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            let current = v.profile_create_review_pin(cx).unwrap();
            v.apply_dot_creation(&stale_b, w, cx);
            v.discard_profile_create_review(&stale_b, w, cx);
            assert!(v.profile_create_review_pin(cx).as_ref() == Some(&current));
            assert_eq!(v.profile_create_fixture_attempts, 0);
        });
        click("dot-create-confirm", w, cx);
        let v = view.read(cx);
        assert_eq!(v.profile_create_fixture_attempts, 1);
        assert_eq!(
            v.profile_create_fixture_last.as_ref(),
            Some(&("Exact profile B".to_owned(), Some("green".to_owned()), 1))
        );
        assert!(v.profile_create_review_pin(cx).is_none());
        assert_eq!(v.data.account(id).unwrap(), &a);
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let v = view.read(cx);
        assert!(v.busy.is_empty() && v.dot_create_draft.is_none());
        assert!(w.try_find("dot-create-confirm").is_none());
        assert_eq!(v.profile_create_fixture_attempts, 1);
        assert_eq!(v.data.account(id).unwrap(), &a);
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
    })
    .unwrap();
}
