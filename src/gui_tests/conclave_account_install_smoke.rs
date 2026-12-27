//! Synthetic credentials only, no room selected remotely or provider I/O.
use super::View;
use conclave::{Account, Provider, Snapshot, Store};
use gpui_kit::{
    AppContext as _, Bounds, Entity, SharedString, WindowBounds, WindowOptions, px, size,
    test::TestWindowExt,
};
use std::{cell::RefCell, rc::Rc, sync::Arc, time::Duration};

#[test]
fn native_account_install_offscreen() {
    std::thread::Builder::new()
        .name("credential-review".into())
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
    let mut ids = Vec::new();
    for name in ["Alpha fixture", "Beta fixture"] {
        let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.set_dot_account_id("fixture-workspace").unwrap();
        ids.push(a.id);
        data.add_account(a).unwrap();
    }
    let (a, b) = (ids[0], ids[1]);
    store.save(&data).unwrap();
    let path = store.path().to_owned();
    let baseline = std::fs::read(&path).unwrap();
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
                let view = cx.new(move |cx| {
                    let mut v = View::new(store, data, w, cx);
                    v.credentials.set(a, "synthetic-old-A".into()).unwrap();
                    v.credentials.set(b, "synthetic-B".into()).unwrap();
                    v.dots.insert(a, Vec::new());
                    v.dots.insert(b, Vec::new());
                    v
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
    let b_generation = cx.update(|app| view.read(app).credentials.generation(b));
    let set_input = |w: &mut gpui_kit::Window, cx: &mut gpui_kit::App, value: &str| {
        view.update(cx, |v, cx| {
            v.secret
                .update(cx, |input, cx| input.set_value(value, w, cx));
            cx.notify();
        });
        w.render_frame(cx);
    };
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click(SharedString::from(format!("account-{a}")), cx);
        if w.try_find("dot-pane-Settings").is_none() {
            w.click("workbench-category-Overview", cx);
        }
        super::open_inspector_section(w, "dot-pane-Settings", cx);
        super::reveal_inspector_section(w, "unlock", cx);
        assert_eq!(w.find("unlock").disabled(), Some(true));
        set_input(w, cx, "rt_synthetic-fixture");
        w.click("unlock", cx);
        w.render_frame(cx);
        assert!(view.read(cx).install_account_dialog.is_none());
        assert_eq!(
            view.read(cx).credentials.get(a).unwrap().as_str(),
            "synthetic-old-A"
        );
        set_input(w, cx, "synthetic-new-A");
        w.click("unlock", cx);
        w.render_frame(cx);
        assert!(w.find("account-install-confirm").visible());
        assert!(view.read(cx).secret.read(cx).value().is_empty());
        assert_eq!(
            view.read(cx).credentials.get(a).unwrap().as_str(),
            "synthetic-old-A"
        );
        w.click("account-install-cancel", cx);
    })
    .unwrap();
    cx.advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        set_input(w, cx, "synthetic-new-A");
        w.click("unlock", cx);
        w.render_frame(cx);
        view.update(cx, |v, cx| {
            v.credentials.set(a, "synthetic-newer-A".into()).unwrap();
            cx.notify();
        });
        w.render_frame(cx);
        assert_eq!(w.find("account-install-confirm").disabled(), Some(true));
        w.click("account-install-cancel", cx);
    })
    .unwrap();
    cx.advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        set_input(
            w,
            cx,
            r#"{"accessToken":"synthetic-json-A","chatgptAccountId":"fixture-workspace"}"#,
        );
        super::reveal_inspector_section(w, "dot-json-import", cx);
        w.click("dot-json-import", cx);
    })
    .unwrap();
    cx.advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("account-install-confirm").visible());
        assert!(view.read(cx).secret.read(cx).value().is_empty());
        assert!(
            view.read(cx)
                .status
                .starts_with("Review the credential destination")
        );
        assert_ne!(w.find("account-install-confirm").disabled(), Some(true));
        assert_eq!(
            view.read(cx).credentials.get(a).unwrap().as_str(),
            "synthetic-newer-A"
        );
    })
    .unwrap();
    cx.run_until_parked();
    let image = cx.capture_screenshot(handle).unwrap();
    if let Ok(path) = std::env::var("CONCLAVE_INSTALL_SCREENSHOT") {
        image.save(path).unwrap();
    }
    cx.update_window(handle, |_, w, cx| {
        w.click("account-install-confirm", cx);
        w.render_frame(cx);
        let v = view.read(cx);
        assert_eq!(v.credentials.get(a).unwrap().as_str(), "synthetic-json-A");
        assert_eq!(v.credentials.generation(b), b_generation);
        assert!(v.dots.contains_key(&b));
        assert!(!v.dots.contains_key(&a));
        assert!(v.busy.is_empty() && v.dot_watch.is_none() && v.dot_live.is_none());
        assert!(v.install_account_dialog.is_none());
        assert!(v.status.contains("Remote authentication not checked"));
    })
    .unwrap();
    cx.advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle,|_,w,cx|{
        w.render_frame(cx);
        set_input(w,cx,r#"{"accessToken":"synthetic-session-A","account":{"id":"fixture-workspace","planType":"private-plan"},"user":{"name":"PRIVATE_METADATA"}}"#);
        super::reveal_inspector_section(w,"dot-session-json-import",cx);
        w.click("dot-session-json-import",cx);
        w.render_frame(cx);
        assert!(w.find("account-install-confirm").visible());
        assert!(view.read(cx).secret.read(cx).value().is_empty());
        assert_eq!(view.read(cx).credentials.get(a).unwrap().as_str(),"synthetic-json-A");
    }).unwrap();
    cx.advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert_ne!(w.find("account-install-confirm").disabled(), Some(true));
        w.click("account-install-confirm", cx);
        w.render_frame(cx);
        let v = view.read(cx);
        assert_eq!(
            v.credentials.get(a).unwrap().as_str(),
            "synthetic-session-A"
        );
        assert_eq!(v.credentials.generation(b), b_generation);
        assert!(v.busy.is_empty() && v.dot_watch.is_none() && v.dot_live.is_none());
        assert!(!v.status.contains("PRIVATE_METADATA"));
    })
    .unwrap();
    assert_eq!(std::fs::read(path).unwrap(), baseline);
}
