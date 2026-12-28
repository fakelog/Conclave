//! Native profile selection draft/alias admission regression. Every possible
//! fixture transport is hard-disabled before the first action.
use super::{DotPane, Selection, View};
use conclave::{Account, Id, Provider, Snapshot, Store};
use gpui_kit::{
    AppContext as _, Bounds, Entity, SharedString, WindowBounds, WindowOptions, px, size,
    test::TestWindowExt,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[test]
fn native_profile_switch_preserves_zero_caption_attachments_and_stale_actions() {
    std::thread::Builder::new()
        .name("profile-switch-fixture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise)
        .unwrap()
        .join()
        .unwrap();
}
fn exercise() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = Snapshot::default();
    let mut a = Account::new(
        "Current Dot fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    a.remote_profile = Some("old-profile-fixture".into());
    a.remote_room = Some("old-room-fixture".into());
    let id = a.id;
    state.add_account(a.clone()).unwrap();
    let target=conclave::dot::parse_profile(&serde_json::json!({
        "id":"new-profile-fixture","messaging_room_id":"new-room-fixture","display_name":"New fixture","status":"active"
    })).unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    store.save(&state).unwrap();
    let baseline = std::fs::read(store.path()).unwrap();
    let text = dir.path().join("zero-caption.txt");
    let photo = dir.path().join("zero-caption.png");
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
                let view = cx.new(move |cx| View::new(store, state, w, cx));
                *capture.borrow_mut() = Some(view.clone());
                view
            },
        )
    });
    cx.run_until_parked();
    let handle = cx.update(|cx| cx.windows().last().copied()).unwrap();
    drop(opening);
    let view = cell.borrow_mut().take().unwrap();
    let button = SharedString::from(format!("dot-{}", target.id));
    let painted = cx
        .update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.navigate(Selection::Account(id), w, cx);
                assert!(v.open_inspector_pane(id, DotPane::Profiles, w, cx));
                v.inspector = true;
                // Even if a guarded stale action regresses, fixture worker can
                // only return cancellation before creating an Adapter.
                v.profile_switch_fixture_no_transport = true;
                v.credentials
                    .set(id, "synthetic-profile-switch-only".into())
                    .unwrap();
                v.dots.insert(id, vec![target.clone()]);
                cx.notify();
            });
            w.render_frame(cx);
            crate::reveal_inspector_section(w, button.clone(), cx);
            assert_ne!(w.find(button.clone()).disabled(), Some(true));
            view.read(cx)
                .profile_switch_ui_pin(id, &target, cx)
                .unwrap()
        })
        .unwrap();
    // Route and pane ABA: exact same account, credential and roster do
    // not authorize an action painted before a real navigation transition.
    let painted = cx
        .update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                let mut previous = painted;
                assert!(v.open_inspector_pane(id, DotPane::Chat, w, cx));
                assert!(v.open_inspector_pane(id, DotPane::Profiles, w, cx));
                let fresh = v.profile_switch_ui_pin(id, &target, cx).unwrap();
                assert!(fresh != previous);
                assert_eq!(fresh.roster, previous.roster);
                assert_eq!(fresh.generation, previous.generation);
                v.set_dot(&previous, w, cx);
                assert_eq!(v.profile_switch_fixture_attempts, 0);
                previous = fresh;
                v.navigate(Selection::Workspace, w, cx);
                v.navigate(Selection::Account(id), w, cx);
                assert!(v.open_inspector_pane(id, DotPane::Profiles, w, cx));
                let fresh = v.profile_switch_ui_pin(id, &target, cx).unwrap();
                assert!(fresh != previous);
                v.set_dot(&previous, w, cx);
                assert_eq!(v.profile_switch_fixture_attempts, 0);
                previous = fresh;
                v.toggle_conversation_details(w, cx);
                assert!(v.profile_switch_ui_pin(id, &target, cx).is_none());
                v.toggle_conversation_details(w, cx);
                let fresh = v.profile_switch_ui_pin(id, &target, cx).unwrap();
                assert!(fresh != previous);
                v.set_dot(&previous, w, cx);
                assert_eq!(v.profile_switch_fixture_attempts, 0);
                previous = fresh;
                v.open_app_settings(w, cx);
                assert!(v.app_settings_open);
                assert!(v.profile_switch_ui_pin(id, &target, cx).is_none());
                v.navigate(Selection::Account(id), w, cx);
                assert!(!v.app_settings_open);
                let fresh = v.profile_switch_ui_pin(id, &target, cx).unwrap();
                assert!(fresh != previous);
                v.set_dot(&previous, w, cx);
                assert_eq!(v.profile_switch_fixture_attempts, 0);
                assert_eq!(v.data.account(id).unwrap(), &a);
                assert!(v.composer.read(cx).value().is_empty());
                fresh
            })
        })
        .unwrap();
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            assert!(v.composer.read(cx).value().is_empty());
            // Existing generic and image grants have no caption. Neither
            // may be discarded silently by an earlier painted profile row.
            for (path, image) in [(&text, false), (&photo, true)] {
                v.picked_dot_files = Some(crate::PickedDotFiles {
                    target: a.clone(),
                    paths: vec![path.clone()],
                    image,
                });
                assert!(v.profile_switch_ui_pin(id, &target, cx).is_none());
                v.set_dot(&painted, w, cx);
                assert_eq!(
                    v.picked_dot_files.as_ref().unwrap().paths,
                    vec![path.clone()]
                );
                assert_eq!(v.profile_switch_fixture_attempts, 0);
                v.picked_dot_files = None;
            }
            v.dot_picker_request = Some(Id::new_v4());
            v.set_dot(&painted, w, cx);
            assert_eq!(v.profile_switch_fixture_attempts, 0);
            assert!(v.dot_picker_request.is_some());
            v.dot_picker_request = None;
            v.native
                .prompt
                .update(cx, |i, cx| i.set_value("Unsaved native draft", w, cx));
            v.set_dot(&painted, w, cx);
            assert_eq!(
                v.native.prompt.read(cx).value().as_ref(),
                "Unsaved native draft"
            );
            assert_eq!(v.profile_switch_fixture_attempts, 0);
            v.native.prompt.update(cx, |i, cx| i.set_value("", w, cx));
            v.composer.update(cx, |i, cx| i.set_value(" ", w, cx));
            v.set_dot(&painted, w, cx);
            assert_eq!(v.profile_switch_fixture_attempts, 0);
            assert_eq!(v.composer.read(cx).value().as_ref(), " ");
            v.composer.update(cx, |i, cx| i.set_value("", w, cx));
            // Exact local mixed chooser also invalidates the old profile action.
            v.dot_pane = DotPane::Media;
            let pin = v.mixed_picker_pin(id, cx).unwrap();
            let crate::PickedDotSelection::Mixed(choice) =
                crate::PickedDotFiles::classify(a.clone(), vec![photo.clone(), text.clone()])
                    .unwrap()
            else {
                panic!("mixed selection");
            };
            v.status = v.open_mixed_attachment(choice, Some(&pin), w, cx);
            v.set_dot(&painted, w, cx);
            assert!(v.mixed_attachment_dialog.is_some());
            assert_eq!(v.profile_switch_fixture_attempts, 0);
        });
        w.render_frame(cx);
        w.click("mixed-close", cx);
        assert!(view.read(cx).mixed_attachment_dialog.is_none());
        assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
    })
    .unwrap();
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            assert!(v.open_inspector_pane(id, DotPane::Profiles, w, cx));
            let mut replacement = target.clone();
            replacement.name = "Changed displayed roster".into();
            v.dots.insert(id, vec![replacement]);
            v.set_dot(&painted, w, cx);
            assert_eq!(v.profile_switch_fixture_attempts, 0);
            v.dots.insert(id, vec![target.clone()]);
            v.credentials
                .set(id, "synthetic-rotated-profile-switch".into())
                .unwrap();
            v.set_dot(&painted, w, cx);
            assert_eq!(v.profile_switch_fixture_attempts, 0);
            cx.notify();
        });
        w.render_frame(cx);
        crate::reveal_inspector_section(w, button.clone(), cx);
        assert_ne!(w.find(button.clone()).disabled(), Some(true));
        // Actual fresh pointer reaches the fail-closed fixture transport,
        // unlike every stale draft/account/generation callback above.
        w.click(button.clone(), cx);
        assert_eq!(view.read(cx).profile_switch_fixture_attempts, 1);
        view.update(cx, |v, cx| {
            v.composer
                .update(cx, |i, cx| i.set_value("New draft while verifying", w, cx))
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let v = view.read(cx);
        assert!(v.busy.is_empty());
        assert_eq!(v.data.account(id).unwrap(), &a);
        assert_eq!(
            v.composer.read(cx).value().as_ref(),
            "New draft while verifying"
        );
        assert!(v.data.messages(id).is_empty());
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
        assert_eq!(v.profile_switch_fixture_attempts, 1);
    })
    .unwrap();
}
