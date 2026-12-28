//! Exact name/prompt editor regression through actual GPUI list/action buttons.
//! Credentials remain empty and fixture worker interception is enabled.
use super::{Selection, View};
use conclave::{
    Account, Id, Provider, RoomMode, Snapshot, Store,
    schedule::{Outcome, Run, Schedule},
};
use gpui_kit::{
    App, AppContext as _, Bounds, Entity, ScrollDelta, SharedString, Window, WindowBounds,
    WindowOptions, point, px, size, test::TestWindowExt,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[test]
fn native_schedule_name_edit_rejects_stale_original_and_form_actions() {
    std::thread::Builder::new()
        .name("schedule-name-edit-fixture".into())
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
    let mut state = Snapshot::default();
    let account = |name: &str, suffix: &str| {
        let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some(format!("fixture-profile-{suffix}"));
        a.remote_room = Some(format!("fixture-room-{suffix}"));
        a
    };
    let a = account("Direct fixture", "a");
    let b = account("Grouped fixture", "b");
    state.add_account(a.clone()).unwrap();
    state.add_account(b.clone()).unwrap();
    let now = conclave::now_ms();
    // Far-future schedules are never due, even if the test timer runs.
    let sa = Schedule::new(a, "Schedule A", "Original A", now, 60, Some(60)).unwrap();
    let sb = Schedule::new(b.clone(), "Schedule B", "Original B", now, 120, Some(60)).unwrap();
    let aid = sa.id;
    let bid = sb.id;
    state.add_schedule(sa.clone()).unwrap();
    state.add_schedule(sb).unwrap();
    assert_eq!(
        conclave::room_dispatch_fence::prepare_acquisition(
            &mut state,
            None,
            &[b.id],
            &std::collections::BTreeSet::new()
        )
        .unwrap(),
        1
    );
    state
        .create_owned_room("Fixture group", vec![b.id], RoomMode::Manual)
        .unwrap();
    let original_b = state
        .schedules
        .iter()
        .find(|s| s.id == bid)
        .unwrap()
        .clone();
    assert!(original_b.next_at_ms.is_none());
    store.save(&state).unwrap();
    let baseline = std::fs::read(store.path()).unwrap();
    let capture = Rc::new(RefCell::new(None::<Entity<View>>));
    let cell = capture.clone();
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
                let v = cx.new(move |cx| View::new(store, state, w, cx));
                *cell.borrow_mut() = Some(v.clone());
                v
            },
        )
    });
    cx.run_until_parked();
    drop(opening);
    let handle = cx.update(|app| app.windows().last().copied()).unwrap();
    let view = capture.borrow_mut().take().unwrap();
    let click_edit = |id: Id, w: &mut Window, cx: &mut App| {
        let button = SharedString::from(format!("edit-local-schedule-{id}"));
        w.render_frame(cx);
        for _ in 0..12 {
            let scroll = w.find("schedule-list").bounds();
            let target = w.find(button.clone());
            let center = target.bounds().center();
            if target.visible()
                && target.disabled() != Some(true)
                && center.y >= scroll.origin.y + px(2.)
                && center.y <= scroll.origin.y + scroll.size.height - px(2.)
                && center.y >= px(2.)
                && center.y <= w.viewport_size().height - px(2.)
            {
                w.click(button.clone(), cx);
                w.render_frame(cx);
                return;
            }
            w.scroll(
                "schedule-list",
                ScrollDelta::Pixels(point(px(0.), scroll.center().y - center.y)),
                cx,
            );
            w.render_frame(cx);
        }
        panic!("Edit row not reachable: {id}");
    };
    let stale = cx
        .update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.schedule_test_hold_worker = true;
                v.navigate(Selection::Schedules, w, cx);
            });
            click_edit(aid, w, cx);
            assert!(w.find("save-schedule-edit").visible());
            let stale = view.read(cx).schedule_name_edit_action_pin(cx).unwrap();
            w.click("cancel-schedule-edit", cx);
            assert!(view.read(cx).schedule_edit.is_none());
            assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
            stale
        })
        .unwrap();
    cx.run_until_parked();
    let prior_text = cx
        .update_window(handle, |_, w, cx| {
            click_edit(bid, w, cx);
            view.update(cx, |v, cx| {
                let prior_text = v.schedule_name_edit_action_pin(cx).unwrap();
                v.schedule_name
                    .update(cx, |i, cx| i.set_value("Edited B", w, cx));
                v.schedule_prompt
                    .update(cx, |i, cx| i.set_value("New explicit B", w, cx));
                prior_text
            })
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            let fresh = v.schedule_name_edit_action_pin(cx).unwrap();
            assert!(fresh != stale);
            v.save_schedule_name_edit(&stale, w, cx);
            v.cancel_schedule_name_edit(&stale, w, cx);
            // Even an earlier Save/Cancel from the same B editor cannot
            // replace the newer text with its previous literal fields.
            v.save_schedule_name_edit(&prior_text, w, cx);
            v.cancel_schedule_name_edit(&prior_text, w, cx);
            assert!(v.schedule_name_edit_action_pin(cx).as_ref() == Some(&fresh));
            assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
        });
        w.render_frame(cx);
        assert_ne!(w.find("save-schedule-edit").disabled(), Some(true));
        // Local metadata editing remains supported for a valid grouped account.
        w.click("save-schedule-edit", cx);
        let v = view.read(cx);
        let saved = v.data.schedules.iter().find(|s| s.id == bid).unwrap();
        assert_eq!(saved.name, "Edited B");
        assert_eq!(saved.prompt, "New explicit B");
        assert_eq!(saved.target, original_b.target);
        assert_eq!(saved.history, original_b.history);
        assert!(saved.next_at_ms.is_none());
        assert!(v.schedule_edit.is_none());
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        click_edit(aid, w, cx);
        view.update(cx, |v, cx| {
            v.schedule_name
                .update(cx, |i, cx| i.set_value("Draft A preserve", w, cx));
            v.schedule_prompt
                .update(cx, |i, cx| i.set_value("New A preserve", w, cx));
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        let changed = view.update(cx, |v, cx| {
            let old = v.schedule_name_edit_action_pin(cx).unwrap();
            let row = v.data.schedules.iter_mut().find(|s| s.id == aid).unwrap();
            // Synthetic actual terminal history change during the open edit.
            row.history.push(Run {
                id: Id::new_v4(),
                slot_ms: now,
                decision_at_ms: None,
                finished_ms: Some(now),
                outcome: Outcome::Missed,
                manual: false,
                archived_rule: None,
            });
            row.validate().unwrap();
            let changed = row.clone();
            v.store.save(&v.data).unwrap();
            let bytes = std::fs::read(v.store.path()).unwrap();
            v.save_schedule_name_edit(&old, w, cx);
            assert_eq!(
                v.data.schedules.iter().find(|s| s.id == aid).unwrap(),
                &changed
            );
            assert_eq!(std::fs::read(v.store.path()).unwrap(), bytes);
            assert_eq!(
                v.schedule_name.read(cx).value().as_ref(),
                "Draft A preserve"
            );
            assert_eq!(
                v.schedule_prompt.read(cx).value().as_ref(),
                "New A preserve"
            );
            cx.notify();
            changed
        });
        w.render_frame(cx);
        assert_eq!(w.find("save-schedule-edit").disabled(), Some(true));
        w.click("cancel-schedule-edit", cx);
        click_edit(aid, w, cx);
        view.update(cx, |v, cx| {
            v.schedule_name
                .update(cx, |i, cx| i.set_value("Fresh A", w, cx));
            v.schedule_prompt
                .update(cx, |i, cx| i.set_value("Fresh reviewed prompt A", w, cx));
            assert_eq!(
                v.data.schedules.iter().find(|s| s.id == aid).unwrap(),
                &changed
            );
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert_ne!(w.find("save-schedule-edit").disabled(), Some(true));
        w.click("save-schedule-edit", cx);
        let v = view.read(cx);
        let row = v.data.schedules.iter().find(|s| s.id == aid).unwrap();
        assert_eq!(row.name, "Fresh A");
        assert_eq!(row.prompt, "Fresh reviewed prompt A");
        assert_eq!(row.target, sa.target);
        assert_eq!(row.repeat_minutes, sa.repeat_minutes);
        assert_eq!(row.history.len(), 1);
        assert_eq!(row.history[0].outcome, Outcome::Missed);
        assert!(row.next_at_ms.is_none());
        assert!(v.schedule_edit.is_none());
        assert!(v.schedule_test_worker.is_none());
        assert!(v.credentials.is_empty());
        assert!(v.busy.is_empty());
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            let before = std::fs::read(v.store.path()).unwrap();
            let row = v.data.schedules.iter().find(|s| s.id == aid).unwrap();
            let held_row = v.schedule_name_edit_open_pin(row).unwrap();
            v.begin_schedule_name_edit(&held_row, w, cx);
            let held_action = v.schedule_name_edit_action_pin(cx).unwrap();
            v.open_app_settings(w, cx);
            assert!(v.schedule_edit.is_none());
            v.navigate(Selection::Schedules, w, cx);
            assert!(!v.app_settings_open);
            v.begin_schedule_name_edit(&held_row, w, cx);
            assert!(v.schedule_edit.is_none());
            v.save_schedule_name_edit(&held_action, w, cx);
            v.cancel_schedule_name_edit(&held_action, w, cx);
            assert_eq!(std::fs::read(v.store.path()).unwrap(), before);
            let row = v.data.schedules.iter().find(|s| s.id == aid).unwrap();
            let current = v.schedule_name_edit_open_pin(row).unwrap();
            v.begin_schedule_name_edit(&current, w, cx);
            assert!(v.schedule_edit.is_some());
            v.navigate(Selection::Workspace, w, cx);
            assert!(v.schedule_edit.is_none());
            v.navigate(Selection::Schedules, w, cx);
            v.begin_schedule_name_edit(&current, w, cx);
            assert!(v.schedule_edit.is_none());
            assert_eq!(std::fs::read(v.store.path()).unwrap(), before);
        });
    })
    .unwrap();
}
