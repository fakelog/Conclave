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

#[test]
fn native_verified_profile_switch_roundtrip_restores_only_exact_local_history() {
    std::thread::Builder::new()
        .name("profile-switch-roundtrip-fixture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_roundtrip)
        .unwrap()
        .join()
        .unwrap();
}

fn exercise_roundtrip() {
    use conclave::{Delivery, Message, Role};
    use serde_json::{Value, json};
    fn profile(id: &str) -> Value {
        json!({"id":format!("profile-{id}"),"display_name":format!("Dot {id}"),"messaging_room_id":format!("room-{id}"),"status":"active"})
    }
    fn room(id: &str) -> Value {
        json!({"type":"DM","app_source":"chatgpt:messaging","id":format!("room-{id}"),"aeon_id":format!("profile-{id}"),"members":[
            {"account_user_id":format!("fixture-dot-{id}"),"aeon_id":format!("profile-{id}")},
            {"account_user_id":"fixture-human"}
        ]})
    }
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut state = Snapshot::default();
    let account = Account::new(
        "Synthetic local roundtrip",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    let id = account.id;
    state.add_account(account).unwrap();
    let roster = ["a", "b", "c"]
        .into_iter()
        .map(|name| conclave::dot::parse_profile(&profile(name)).unwrap())
        .collect::<Vec<_>>();
    let mut a_row = Message::new(
        Role::Assistant,
        "Exact cached A only".into(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    a_row.remote_id = Some("cached-a".into());
    let mut b_row = Message::new(
        Role::Assistant,
        "Exact cached B only".into(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    b_row.remote_id = Some("cached-b".into());
    state.choose_dot(id, &roster[1]).unwrap();
    for n in 0..=super::super::virtual_direct::VIRTUAL_THRESHOLD {
        state
            .append(
                id,
                Message::new(
                    Role::Assistant,
                    format!("Cached B earlier row {n}"),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
    }
    state.append(id, b_row.clone()).unwrap();
    let b_history = state.messages(id).to_vec();
    state.choose_dot(id, &roster[0]).unwrap();
    for n in 0..40 {
        state
            .append(
                id,
                Message::new(
                    Role::Assistant,
                    format!("Cached A earlier row {n}"),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
    }
    state.append(id, a_row.clone()).unwrap();
    let a_history = state.messages(id).to_vec();
    store.save(&state).unwrap();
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
    let original = cx
        .update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                // Enable the no-transport fixture before installing any key.
                v.profile_switch_fixture_no_transport = true;
                v.navigate(Selection::Account(id), w, cx);
                assert!(v.open_inspector_pane(id, DotPane::Profiles, w, cx));
                v.inspector = true;
                v.credentials
                    .set(id, "synthetic-profile-switch-roundtrip-only".into())
                    .unwrap();
                v.dots.insert(id, roster.clone());
                let original = v.data.clone();
                cx.notify();
                original
            })
        })
        .unwrap();
    for (step, target, expected, hidden, expected_history, hidden_history) in [
        (1, "b", &b_row, &a_row, &b_history, &a_history),
        (2, "a", &a_row, &b_row, &a_history, &b_history),
    ] {
        let button = SharedString::from(format!("dot-profile-{target}"));
        cx.update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.profile_switch_fixture_response = Some((profile(target), room(target)));
                cx.notify();
            });
            w.render_frame(cx);
            crate::reveal_inspector_section(w, button.clone(), cx);
            assert_ne!(w.find(button.clone()).disabled(), Some(true));
            w.click(button.clone(), cx);
            assert_eq!(view.read(cx).profile_switch_fixture_attempts, step);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let v = view.read(cx);
            assert!(v.busy.is_empty());
            assert_eq!(
                v.data.account(id).unwrap().remote_room.as_deref(),
                Some(format!("room-{target}").as_str())
            );
            assert_eq!(v.data.messages(id), expected_history.as_slice());
            assert!(w.try_find("dot-empty-history").is_none());
            assert!(
                w.find(SharedString::from(format!("chat-message-{}", expected.id)))
                    .visible()
            );
            assert!(
                w.try_find(SharedString::from(format!("chat-message-{}", hidden.id)))
                    .is_none()
            );
            let saved: Snapshot =
                serde_json::from_slice(&std::fs::read(v.store.path()).unwrap()).unwrap();
            assert_eq!(saved.messages(id), expected_history.as_slice());
            assert!(
                saved
                    .saved_sessions
                    .values()
                    .any(|c| c.messages == *hidden_history)
            );
            assert!(v.dot_watch.is_none());
            assert!(v.direct_initial_tail.is_none());
            if step == 1 {
                assert!(
                    v.virtual_direct
                        .as_ref()
                        .unwrap()
                        .state()
                        .read(cx)
                        .is_following_tail()
                );
            } else {
                assert!(v.virtual_direct.is_none());
                assert!(
                    v.direct_search_scroll.max_offset().y + v.direct_search_scroll.offset().y
                        <= px(1.)
                );
            }
        })
        .unwrap();
    }
    cx.update_window(handle, |_, w, cx| {
        let v = view.read(cx);
        assert_eq!(v.data.messages(id), original.messages(id));
        assert_eq!(
            serde_json::to_vec(&v.data.saved_sessions).unwrap(),
            serde_json::to_vec(&original.saved_sessions).unwrap()
        );
        assert_eq!(v.data.account(id).unwrap(), original.account(id).unwrap());
        // Verify the separate fresh profile empty-history state.
        view.update(cx, |v, cx| {
            v.profile_switch_fixture_response = Some((profile("c"), room("c")));
            cx.notify();
        });
        w.render_frame(cx);
        crate::reveal_inspector_section(w, "dot-profile-c", cx);
        assert_ne!(w.find("dot-profile-c").disabled(), Some(true));
        w.click("dot-profile-c", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let v = view.read(cx);
        assert_eq!(v.profile_switch_fixture_attempts, 3);
        assert!(v.data.messages(id).is_empty() && v.busy.is_empty() && v.dot_watch.is_none());
        let selected = v.data.account(id).unwrap().clone();
        assert_eq!(selected.remote_room.as_deref(), Some("room-c"));
        assert_eq!(
            v.dot_empty_history_label(&selected),
            "Profile active; history not loaded."
        );
        assert!(w.find("dot-empty-history").visible());
        assert!(w.find("dot-open-history-controls").visible());
        let before = std::fs::read(v.store.path()).unwrap();
        let stale = v.dot_empty_history_pin(id).unwrap();
        view.update(cx, |v, cx| {
            assert!(v.open_inspector_pane(id, DotPane::Chat, w, cx));
            assert!(v.open_inspector_pane(id, DotPane::Profiles, w, cx));
            assert!(!v.open_empty_dot_history(&stale, w, cx));
            cx.notify();
        });
        w.render_frame(cx);
        // Real pointer opens existing local history controls only, no read.
        w.click("dot-open-history-controls", cx);
        assert!(view.read(cx).dot_pane == DotPane::Chat);
        assert!(w.try_find("dot-verified-history").is_some());
        assert!(view.read(cx).busy.is_empty());
        assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), before);
        // Synthetic accepted-read presentation state only. Actual network
        // read callbacks are independently covered by strict core fixtures.
        view.update(cx, |v, cx| {
            v.record_verified_history_read(&selected);
            assert_eq!(
                v.dot_empty_history_label(&selected),
                "Profile active; recent history read. No local messages retained."
            );
            v.credentials
                .set(id, "synthetic-other-token".into())
                .unwrap();
            assert_eq!(
                v.dot_empty_history_label(&selected),
                "Profile active; history not loaded."
            );
            cx.notify();
        });
    })
    .unwrap();
}
