//! Actual GPUI goal review set/clear controls, with every native test goal
//! transport hard-disabled. The read fixture returns only an inert exact prior.
use super::{DotPane, Selection, View};
use conclave::{Account, Provider, Snapshot, Store, dot_goal::GoalObservation};
use gpui_kit::{
    AppContext as _, Bounds, Entity, WindowBounds, WindowOptions, px, size, test::TestWindowExt,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[test]
fn native_goal_review_exact_set_clear_stale_actions_never_substitute() {
    std::thread::Builder::new()
        .name("goal-editor-fixture".into())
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
        "Goal fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    a.remote_profile = Some("profile-goal-fixture".into());
    a.remote_room = Some("room-goal-fixture".into());
    let id = a.id;
    let before = GoalObservation {
        profile: a.remote_profile.clone().unwrap(),
        room: a.remote_room.clone().unwrap(),
        thread: "thread-goal-fixture".into(),
        goal: Some("Existing exact goal".into()),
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
                .set(id, "synthetic-goal-editor-fixture".into())
                .unwrap();
            v.goal_editor_fixture_read = Some(before.clone());
            v.inspector = true;
            assert!(v.open_inspector_pane(id, DotPane::Goals, w, cx));
            cx.notify();
        });
        click("dot-goal-read", w, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            assert_eq!(v.dot_goal_observed.as_ref().unwrap().1, before);
            assert!(v.busy.is_empty());
            v.dot_goal_draft
                .update(cx, |i, cx| i.set_value("Explicit replacement A", w, cx));
        });
    })
    .unwrap();
    cx.run_until_parked();
    let (stale_a, stale_b) = cx
        .update_window(handle, |_, w, cx| {
            let stale_preview = view.read(cx).goal_preview_pin(id, false, cx).unwrap();
            click("preview-dot-goal-set", w, cx);
            let stale_a = view.read(cx).goal_review_pin(cx).unwrap();
            assert_eq!(
                view.read(cx).dot_goal_change.as_ref().unwrap().1.desired(),
                Some("Explicit replacement A")
            );
            click("preview-dot-goal-clear", w, cx);
            let fresh_b = view.read(cx).goal_review_pin(cx).unwrap();
            assert!(stale_a != fresh_b);
            view.update(cx, |v, cx| {
                assert_eq!(v.dot_goal_change.as_ref().unwrap().1.desired(), None);
                v.apply_dot_goal(&stale_a, w, cx);
                v.discard_dot_goal_review(&stale_a, w, cx);
                v.preview_dot_goal(&stale_preview, w, cx);
                assert!(v.goal_review_pin(cx).as_ref() == Some(&fresh_b));
                assert_eq!(v.goal_editor_fixture_attempts, 0);
                assert!(v.busy.is_empty());
                assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
                // Draft edit invalidates even a previously reviewed clear.
                v.dot_goal_draft
                    .update(cx, |i, cx| i.set_value("Changed draft", w, cx));
                v.apply_dot_goal(&fresh_b, w, cx);
                assert_eq!(v.goal_editor_fixture_attempts, 0);
                assert_eq!(v.dot_goal_draft.read(cx).value().as_ref(), "Changed draft");
            });
            (stale_a, fresh_b)
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        assert!(view.read(cx).goal_review_pin(cx).is_none());
        view.update(cx, |v, cx| {
            assert!(v.open_inspector_pane(id, DotPane::Profiles, w, cx));
            assert!(v.open_inspector_pane(id, DotPane::Goals, w, cx));
            v.apply_dot_goal(&stale_a, w, cx);
            v.apply_dot_goal(&stale_b, w, cx);
            assert_eq!(v.goal_editor_fixture_attempts, 0);
            assert!(v.goal_review_pin(cx).is_none());
        });
        click("dot-goal-read", w, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        // Identical prior value but a fresh explicit observation/review.
        click("preview-dot-goal-clear", w, cx);
        view.update(cx, |v, cx| {
            let current = v.goal_review_pin(cx).unwrap();
            assert!(current != stale_b);
            v.apply_dot_goal(&stale_b, w, cx);
            v.discard_dot_goal_review(&stale_b, w, cx);
            assert!(v.goal_review_pin(cx).as_ref() == Some(&current));
            assert_eq!(v.goal_editor_fixture_attempts, 0);
        });
        click("confirm-dot-goal", w, cx);
        let v = view.read(cx);
        // The fresh actual Clear B action can only enter the deterministic
        // cancelled-before-Adapter test branch, never a real provider.
        assert_eq!(v.goal_editor_fixture_attempts, 1);
        assert_eq!(
            v.goal_editor_fixture_last.as_ref(),
            Some(&(before.clone(), None))
        );
        assert!(v.goal_review_pin(cx).is_none());
        assert!(v.dot_goal_change.is_none());
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let v = view.read(cx);
        assert!(v.busy.is_empty());
        assert!(v.dot_goal_observed.is_none());
        assert!(v.dot_goal_change.is_none());
        assert_eq!(v.data.account(id).unwrap(), &a);
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
        assert_eq!(v.goal_editor_fixture_attempts, 1);
        assert!(w.try_find("confirm-dot-goal").is_none());
    })
    .unwrap();
}
