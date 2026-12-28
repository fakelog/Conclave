//! Actual native GPUI pointer/render regression, using only injected synthetic
//! account-scoped typed observations. No token, connection, send or approval.
use super::{DotPane, Selection, View};
use conclave::{
    Account, Provider, Snapshot, Store,
    dot_goal::{DotCatalogModel, DotModelRoster, DotReasoningEffort},
};
use gpui_kit::{
    AppContext as _, Bounds, Entity, SharedString, WindowBounds, WindowOptions,
    component::{Theme, ThemeMode},
    px, size,
    test::TestWindowExt,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

fn fixture_row(id: &str, slug: &str, efforts: Option<Vec<DotReasoningEffort>>) -> DotCatalogModel {
    DotCatalogModel {
        id: id.into(),
        model: slug.into(),
        display_name: "Synthetic model name".into(),
        hidden: false,
        is_default: true,
        description: Some("Synthetic catalog observation".into()),
        supported_reasoning_efforts: efforts,
        default_reasoning_effort: Some("medium".into()),
        input_modalities: None,
        model_specialty: None,
        multi_agent_version: None,
        service_tiers: None,
        default_service_tier: None,
        additional_speed_tiers: None,
    }
}
fn effort(value: &str) -> DotReasoningEffort {
    DotReasoningEffort {
        reasoning_effort: value.into(),
        description: format!("Synthetic {value} effort"),
    }
}
fn roster(row: DotCatalogModel) -> DotModelRoster {
    DotModelRoster {
        models: vec![row],
        more_available: false,
    }
}
fn install_synthetic_roster(v: &mut View, account: Account, roster: DotModelRoster) {
    // Local test evidence only; production records a real observed credential
    // generation via the exact usage worker callback.
    v.native.model_roster_observation = Some(super::ModelRosterObservation {
        account: account.clone(),
        credential_generation: v.credentials.generation(account.id),
        revision: conclave::Id::new_v4(),
    });
    v.native.selected_model_observation = None;
    v.dot_usage_models = Some((account, roster));
}
#[test]
fn native_model_roster_selection_offscreen_window() {
    std::thread::Builder::new()
        .name("model-roster-selection-fixture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_model_roster)
        .expect("model smoke thread")
        .join()
        .expect("model smoke completed");
}
fn exercise_model_roster() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let mut ids = Vec::new();
    for name in ["first", "second"] {
        let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some(format!("profile-{name}"));
        a.remote_room = Some(format!("room-{name}"));
        ids.push(a.id);
        data.add_account(a).unwrap();
    }
    let (first, second) = (ids[0], ids[1]);
    let first_account = data.account(first).unwrap().clone();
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
    cx.update(|cx| Theme::change(ThemeMode::Light, None, cx));
    let opening = cx.update(move |cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Default::default(),
                    size: size(px(1400.), px(1200.)),
                })),
                focus: false,
                show: false,
                ..Default::default()
            },
            cx,
            move |window, cx| {
                let view = cx.new(move |cx| View::new(store, data, window, cx));
                *capture.borrow_mut() = Some(view.clone());
                view
            },
        )
    });
    cx.run_until_parked();
    let handle = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = cell.borrow_mut().take().unwrap();
    let valid = roster(fixture_row(
        "fixture-row-id",
        "fixture-wire-slug",
        Some(vec![effort("ultra"), effort("medium")]),
    ));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(SharedString::from(format!("account-{first}")), cx);
        window.render_frame(cx);
        if window.try_find("dot-pane-Usage").is_none() {
            window.click("workbench-category-Overview", cx);
        }
        crate::reveal_inspector_section(window, "dot-pane-Usage", cx);
        crate::open_inspector_section(window, "dot-pane-Usage", cx);
        assert!(view.read(cx).selection == Selection::Account(first));
        assert!(view.read(cx).dot_pane == DotPane::Usage);
        // A reported default without an advertised list is not an actionable
        // choice, and merely opening Usage never prefills Native.
        view.update(cx, |v, cx| {
            install_synthetic_roster(
                v,
                first_account.clone(),
                roster(fixture_row("legacy", "legacy-slug", None)),
            );
            cx.notify();
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("native-model-legacy-medium").is_none());
        assert!(
            view.read(cx)
                .dot_usage_models
                .as_ref()
                .is_some_and(|(target, _)| target == view.read(cx).data.account(first).unwrap())
        );
        assert_eq!(
            view.read(cx).dot_usage_models.as_ref().unwrap().1.models[0]
                .default_reasoning_effort
                .as_deref(),
            Some("medium")
        );
        assert!(view.read(cx).native.model.read(cx).value().is_empty());
        assert!(view.read(cx).native.effort.read(cx).value().is_empty());
        assert_eq!(window.find("dot-usage-models-read").disabled(), Some(true));
        // A legitimately observed but invalid native wire slug remains
        // visible as a catalog row, never an enabled native action.
        view.update(cx, |v, cx| {
            install_synthetic_roster(
                v,
                first_account.clone(),
                roster(fixture_row(
                    "invalid-row",
                    "invalid/native",
                    Some(vec![effort("medium")]),
                )),
            );
            cx.notify();
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("native-model-invalid-row-medium").disabled(),
            Some(true)
        );
        assert!(window.try_find("native-model-invalid-row-ultra").is_none());
        assert!(view.read(cx).native.model.read(cx).value().is_empty());
        // Valid row ID differs from actual wire slug. Choose nondefault effort
        // using the actual rendered row button, not a helper method call.
        view.update(cx, |v, cx| {
            install_synthetic_roster(v, first_account.clone(), valid.clone());
            cx.notify();
        });
        window.render_frame(cx);
        assert!(
            window
                .try_find("native-model-fixture-row-id-high")
                .is_none()
        );
        let b = window.find("native-model-fixture-row-id-ultra");
        assert!(b.visible(), "catalog action must be visibly rendered");
        assert_ne!(b.disabled(), Some(true));
        assert!(view.read(cx).native.model.read(cx).value().is_empty());
        assert!(view.read(cx).native.effort.read(cx).value().is_empty());
    })
    .unwrap();
    let capture_frame = |cx: &mut gpui_kit::HeadlessAppContext, key: &str| {
        cx.run_until_parked();
        let image = cx
            .capture_screenshot(handle)
            .expect("actual WGPU offscreen frame");
        assert!(image.pixels().any(|p| p.0 != image.get_pixel(0, 0).0));
        if let Some(path) = std::env::var_os(key) {
            image.save(path).unwrap();
        }
        image.dimensions()
    };
    capture_frame(&mut cx, "CONCLAVE_MODEL_ROSTER_SMOKE_SCREENSHOT");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("native-model-fixture-row-id-ultra", cx);
        window.render_frame(cx);
        let v = view.read(cx);
        assert!(
            v.dot_pane == DotPane::Native,
            "actual rendered selection must move to Native"
        );
        assert_eq!(
            v.native.model.read(cx).value().as_ref(),
            "fixture-wire-slug"
        );
        assert_eq!(v.native.effort.read(cx).value().as_ref(), "ultra");
        assert!(v.native.thread.read(cx).value().is_empty());
        assert!(v.native.prompt.read(cx).value().is_empty());
        assert!(
            v.native.selected.is_none() && v.native.observed.is_none() && v.native.review.is_none()
        );
        assert!(v.status.contains("Not sent; entitlement unknown"));
        assert!(v.native.jobs.is_empty() && v.busy.is_empty());
        assert!(v.data.native_journal.records().is_empty());
        assert!(window.try_find("native-confirm-reviewed").is_none());
        assert!(window.try_find("send").is_none());
        assert!(!v.credentials.contains(first) && !v.credentials.contains(second));
        assert!(v.data.messages(first).is_empty());
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
    })
    .unwrap();
    let dimensions = capture_frame(&mut cx, "CONCLAVE_MODEL_NATIVE_SMOKE_SCREENSHOT");
    cx.update_window(handle, |_, window, cx| {
        window.click(SharedString::from(format!("account-{second}")), cx);
        window.render_frame(cx);
        assert!(view.read(cx).selection == Selection::Account(second));
        if window.try_find("dot-pane-Usage").is_none() {
            window.click("workbench-category-Overview", cx);
        }
        crate::reveal_inspector_section(window, "dot-pane-Usage", cx);
        crate::open_inspector_section(window, "dot-pane-Usage", cx);
        // Even a synthetic stale account-bound observation is hidden and
        // cannot create action buttons for the second selected account.
        view.update(cx, |v, cx| {
            install_synthetic_roster(v, first_account.clone(), valid.clone());
            cx.notify();
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window
                .try_find("native-model-fixture-row-id-ultra")
                .is_none()
        );
        let v = view.read(cx);
        assert!(v.native.model.read(cx).value().is_empty());
        assert!(v.native.effort.read(cx).value().is_empty());
        assert!(v.data.messages(first).is_empty() && v.data.messages(second).is_empty());
        assert!(v.data.native_journal.records().is_empty());
        assert!(!v.credentials.contains(first) && !v.credentials.contains(second));
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
    })
    .unwrap();
    println!(
        "Native model roster: actual Usage/catalog pointer selection, missing metadata no choice, invalid slug disabled, unknown effort absent; exact nondefault effort and wire slug copied into Native without journal/send; stale account hidden; physical {dimensions:?}; no credential/network/storage mutation"
    );
}

#[test]
fn native_remember_and_explicitly_use_observed_pair_offline() {
    for (width, height) in [(1440., 900.), (1024., 768.)] {
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(move || exercise_remembered_pair(width, height))
            .unwrap()
            .join()
            .unwrap();
    }
}
fn exercise_remembered_pair(width: f32, height: f32) {
    use conclave::native_model_preference::NativeModelPreferenceScope;
    use gpui_kit::{ScrollDelta, point};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let store = Store::new(path.clone()).lock().unwrap();
    let mut data = Snapshot::default();
    let mut ids = vec![];
    for name in ["first", "second"] {
        let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some(format!("profile-{name}"));
        a.remote_room = Some(format!("room-{name}"));
        ids.push(a.id);
        data.add_account(a).unwrap();
    }
    let (first, second) = (ids[0], ids[1]);
    let account = data.account(first).unwrap().clone();
    store.save(&data).unwrap();
    let baseline = serde_json::to_value(&data).unwrap();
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
                    size: size(px(width), px(height)),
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
    let handle = cx.update(|cx| cx.windows().last().copied()).unwrap();
    drop(opening);
    let view = cell.borrow_mut().take().unwrap();
    let observed = roster(fixture_row(
        "exact-row",
        "observed-model",
        Some(vec![effort("ultra")]),
    ));
    let changed = roster(fixture_row(
        "exact-row",
        "changed-model",
        Some(vec![effort("ultra")]),
    ));
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            v.navigate(Selection::Account(first), w, cx);
            assert!(v.open_inspector_pane(first, DotPane::Usage, w, cx));
            // Synthetic local credential generation/typed roster only. Never
            // click Read model roster or any provider operation.
            v.credentials
                .set(first, "synthetic-model-preference-fixture".into())
                .unwrap();
            install_synthetic_roster(v, account.clone(), observed.clone());
            let old = v
                .native_catalog_choice(first, "exact-row", "ultra")
                .unwrap();
            install_synthetic_roster(v, account.clone(), changed.clone());
            v.native_apply_catalog_selection(&old, w, cx);
            assert!(v.dot_pane == DotPane::Usage && v.native.model.read(cx).value().is_empty());
            install_synthetic_roster(v, account.clone(), observed.clone());
            cx.notify();
        });
        w.render_frame(cx);
        crate::reveal_inspector_section(w, "dot-pane-Usage", cx);
        for _ in 0..12 {
            if w.try_find("native-model-exact-row-ultra")
                .is_some_and(|r| r.visible())
            {
                break;
            }
            w.scroll(
                "workbench-scroll",
                ScrollDelta::Pixels(point(px(0.), px(-120.))),
                cx,
            );
        }
        assert!(w.find("native-model-exact-row-ultra").visible());
        w.click("native-model-exact-row-ultra", cx);
        w.render_frame(cx);
        assert!(view.read(cx).dot_pane == DotPane::Native);
        assert!(w.find("native-remember-model-pair").visible());
        let old = view.update(cx, |v, cx| v.native_preference_pin(first, cx).unwrap());
        view.update(cx, |v, cx| {
            v.native
                .model
                .update(cx, |i, cx| i.set_value("edited-model", w, cx));
            assert!(!v.native_apply_preference(&old, super::PreferenceAction::Remember, w, cx));
            v.native
                .model
                .update(cx, |i, cx| i.set_value("observed-model", w, cx));
        });
        w.render_frame(cx);
        assert!(w.find("native-remember-model-pair").visible());
        w.click("native-remember-model-pair", cx);
        w.render_frame(cx);
        assert!(w.try_find("native-remember-model-pair").is_none());
        let v = view.read(cx);
        let pair = NativeModelPreferenceScope::capture(&v.data, first).unwrap();
        assert_eq!(pair.pair().unwrap().model(), "observed-model");
        assert!(
            v.native.prompt.read(cx).value().is_empty()
                && v.native.thread.read(cx).value().is_empty()
        );
        assert!(v.native.review.is_none() && v.native.jobs.is_empty());
    })
    .unwrap();
    cx.run_until_parked();
    let saved_bytes = std::fs::read(&path).unwrap();
    let mut stored: serde_json::Value = serde_json::from_slice(&saved_bytes).unwrap();
    stored
        .as_object_mut()
        .unwrap()
        .remove("native_model_preferences");
    assert_eq!(stored, baseline);
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            v.navigate(Selection::Account(second), w, cx);
            v.navigate(Selection::Account(first), w, cx);
            v.credentials.remove(first);
            assert!(v.open_inspector_pane(first, DotPane::Native, w, cx));
            assert!(v.dot_usage_models.is_none());
            assert!(
                v.native.model.read(cx).value().is_empty()
                    && v.native.effort.read(cx).value().is_empty()
            );
        });
        w.render_frame(cx);
        assert!(w.find("native-use-remembered-model-pair").visible());
        w.click("native-use-remembered-model-pair", cx);
        assert_eq!(
            view.read(cx).native.model.read(cx).value().as_ref(),
            "observed-model"
        );
        assert_eq!(
            view.read(cx).native.effort.read(cx).value().as_ref(),
            "ultra"
        );
        let old = view.update(cx, |v, cx| v.native_preference_pin(first, cx).unwrap());
        view.update(cx, |v, cx| {
            // A current exact-route roster now disagrees; refuse recalled
            // text and stale offline click. No external read in this fixture.
            install_synthetic_roster(v, account.clone(), changed.clone());
            assert!(!v.native_apply_preference(&old, super::PreferenceAction::Use, w, cx));
            cx.notify();
        });
        w.render_frame(cx);
        assert_eq!(
            w.find("native-use-remembered-model-pair").disabled(),
            Some(true)
        );
        assert_eq!(std::fs::read(&path).unwrap(), saved_bytes);
        w.click("native-forget-model-pair", cx);
        w.render_frame(cx);
        assert!(w.try_find("native-use-remembered-model-pair").is_none());
        let v = view.read(cx);
        assert!(
            NativeModelPreferenceScope::capture(&v.data, first)
                .unwrap()
                .pair()
                .is_none()
        );
        assert!(
            v.native.selected.is_none()
                && v.native.review.is_none()
                && v.native.jobs.is_empty()
                && v.busy.is_empty()
        );
        assert!(
            v.credentials.is_empty()
                && v.data.native_journal.records().is_empty()
                && v.data.messages(first).is_empty()
        );
    })
    .unwrap();
    let mut stored: serde_json::Value =
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    stored
        .as_object_mut()
        .unwrap()
        .remove("native_model_preferences");
    assert_eq!(stored, baseline);
}
