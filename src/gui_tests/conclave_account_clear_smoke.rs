//! Real GPUI account-specific credential removal and stale review tests.
use super::View;
use conclave::{Account, Credentials, Provider, Snapshot, Store, schedule::Schedule};
use gpui_kit::{
    AppContext as _, Bounds, Entity, SharedString, WindowBounds, WindowOptions, px, size,
    test::TestWindowExt,
};
use std::{cell::RefCell, rc::Rc, sync::Arc, time::Duration};

#[test]
fn native_account_clear_offscreen() {
    for (width, height) in [(1440., 900.), (1024., 768.)] {
        std::thread::Builder::new()
            .name("account-clear-fixture".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(move || exercise(width, height))
            .unwrap()
            .join()
            .unwrap();
    }
}

fn exercise(width: f32, height: f32) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let mut ids = Vec::new();
    let mut credentials = Credentials::default();
    for name in ["Alpha fixture", "Beta fixture"] {
        let mut account =
            Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        account.remote_profile = Some(format!("profile-{}", ids.len()));
        account.remote_room = Some(format!("room-{}", ids.len()));
        credentials
            .set(account.id, format!("synthetic-{}", ids.len()))
            .unwrap();
        ids.push(account.id);
        data.add_account(account.clone()).unwrap();
        data.add_schedule(
            Schedule::new(
                account,
                "future",
                "fixture only",
                conclave::now_ms(),
                60,
                None,
            )
            .unwrap(),
        )
        .unwrap();
    }
    let (a, b) = (ids[0], ids[1]);
    let b_generation = credentials.generation(b);
    let vault_file = dir.path().join("credentials.vault");
    let vault = conclave::vault::Vault::new(vault_file.clone());
    vault
        .save("synthetic fixture password", &credentials)
        .unwrap();
    let vault_before = std::fs::read(&vault_file).unwrap();
    store.save(&data).unwrap();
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
                let view = cx.new(move |cx| {
                    let mut view = View::new(store, data, w, cx);
                    view.credentials = credentials;
                    view.dots.insert(a, Vec::new());
                    view.dots.insert(b, Vec::new());
                    view
                });
                *capture.borrow_mut() = Some(view.clone());
                view
            },
        )
    });
    cx.run_until_parked();
    let handle = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = cell.borrow_mut().take().unwrap();
    let button = SharedString::from(format!("app-account-clear-{a}"));
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("app-settings-open", cx);
        w.render_frame(cx);
        w.click("app-settings-manage", cx);
        w.render_frame(cx);
        assert!(w.find(button.clone()).visible());
        w.click(button.clone(), cx);
        w.render_frame(cx);
        assert!(w.find("account-clear-confirm").visible());
        assert!(view.read(cx).credentials.contains(a));
        w.click("account-clear-cancel", cx);
        w.render_frame(cx);
        assert!(view.read(cx).credentials.contains(a));
    })
    .unwrap();
    cx.advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click(button.clone(), cx);
        w.render_frame(cx);
        // Exact reviewed generation expires even if the eventual token text is restored.
        view.update(cx, |v, cx| {
            v.credentials
                .set(a, "synthetic replacement".into())
                .unwrap();
            v.credentials.set(a, "synthetic-0".into()).unwrap();
            cx.notify();
        });
        w.render_frame(cx);
        assert_eq!(w.find("account-clear-confirm").disabled(), Some(true));
        assert!(view.read(cx).credentials.contains(a));
        w.click("account-clear-cancel", cx);
    })
    .unwrap();
    cx.advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        view.update(cx, |v, cx| {
            v.busy
                .insert(a, Arc::new(std::sync::atomic::AtomicBool::new(false)));
            cx.notify();
        });
        w.render_frame(cx);
        assert_eq!(w.find(button.clone()).disabled(), Some(true));
        view.update(cx, |v, cx| {
            v.busy.remove(&a);
            cx.notify();
        });
        w.render_frame(cx);
        w.click(button.clone(), cx);
    })
    .unwrap();
    cx.advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("account-clear-confirm").visible());
    })
    .unwrap();
    cx.run_until_parked();
    let image = cx.capture_screenshot(handle).unwrap();
    if let Ok(root) = std::env::var("CONCLAVE_CLEAR_SCREENSHOT_DIR") {
        std::fs::create_dir_all(&root).unwrap();
        image
            .save(format!(
                "{root}/clear-{}x{}.png",
                width as u32, height as u32
            ))
            .unwrap();
    }
    cx.update_window(handle, |_, w, cx| {
        w.click("account-clear-confirm", cx);
        w.render_frame(cx);
        let v = view.read(cx);
        assert!(!v.credentials.contains(a));
        assert_eq!(v.credentials.generation(b), b_generation);
        assert!(!v.dots.contains_key(&a));
        assert!(v.dots.contains_key(&b));
        assert!(v.data.account(a).is_ok());
        assert!(
            v.data
                .schedules
                .iter()
                .find(|j| j.target.id == a)
                .unwrap()
                .next_at_ms
                .is_none()
        );
        assert!(
            v.data
                .schedules
                .iter()
                .find(|j| j.target.id == b)
                .unwrap()
                .next_at_ms
                .is_some()
        );
        assert!(v.status.contains("encrypted vault unchanged"));
        assert_eq!(
            serde_json::to_vec(&v.store.load().unwrap().schedules).unwrap(),
            serde_json::to_vec(&v.data.schedules).unwrap()
        );
    })
    .unwrap();
    assert_eq!(std::fs::read(&vault_file).unwrap(), vault_before);
}
