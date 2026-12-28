//! Exact reviewed Page creation, using actual GPUI buttons and a hard
//! cancelled-before-Adapter fixture in every native test build.
use super::{DotPane, Selection, View};
use conclave::{Account, Provider, Snapshot, Store, dot::PageLayout};
use gpui_kit::{
    AppContext as _, Bounds, Entity, WindowBounds, WindowOptions, px, size, test::TestWindowExt,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[test]
fn native_page_create_stale_title_layout_review_never_substitutes() {
    std::thread::Builder::new()
        .name("page-create-fixture".into())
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
        "Page fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    a.set_dot_account_id("workspace-page-fixture").unwrap();
    a.remote_profile = Some("profile-page-fixture".into());
    a.remote_room = Some("room-page-fixture".into());
    let id = a.id;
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
                .set(id, "synthetic-page-create-fixture".into())
                .unwrap();
            v.inspector = true;
            assert!(v.open_inspector_pane(id, DotPane::Library, w, cx));
            v.dot_page_title
                .update(cx, |i, cx| i.set_value("Exact page A", w, cx));
            cx.notify();
        });
    })
    .unwrap();
    cx.run_until_parked();
    let (stale_form, stale_a) = cx
        .update_window(handle, |_, w, cx| {
            let stale_form = view.read(cx).page_form_pin(id, cx).unwrap();
            click("dot-page-preview", w, cx);
            let stale_a = view.read(cx).page_review_pin(cx).unwrap();
            view.update(cx, |v, cx| {
                // A literal title change alone must revoke the old approval,
                // even before the next observation/render.
                v.dot_page_title
                    .update(cx, |i, cx| i.set_value("Exact page B", w, cx));
                v.create_dot_page(&stale_a, w, cx);
                assert_eq!(v.page_editor_fixture_attempts, 0);
                assert_eq!(v.dot_page_title.read(cx).value().as_ref(), "Exact page B");
                assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
            });
            (stale_form, stale_a)
        })
        .unwrap();
    cx.run_until_parked();
    let stale_b = cx
        .update_window(handle, |_, w, cx| {
            assert!(view.read(cx).page_review_pin(cx).is_none());
            click("dot-page-spatial", w, cx);
            click("dot-page-preview", w, cx);
            let fresh = view.read(cx).page_review_pin(cx).unwrap();
            assert!(fresh != stale_a);
            view.update(cx, |v, cx| {
                v.create_dot_page(&stale_a, w, cx);
                v.discard_page_review(&stale_a, w, cx);
                v.preview_dot_page(&stale_form, w, cx);
                v.select_page_layout(&stale_form, PageLayout::Document, w, cx);
                assert!(v.page_review_pin(cx).as_ref() == Some(&fresh));
                assert_eq!(v.dot_page_layout, PageLayout::Spatial);
                assert_eq!(v.page_editor_fixture_attempts, 0);
                assert!(v.busy.is_empty());
                assert_eq!(v.dot_page_title.read(cx).value().as_ref(), "Exact page B");
                assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
                // Same displayed account and fields but a real credential change.
                v.credentials
                    .set(id, "synthetic-page-create-rotated".into())
                    .unwrap();
                v.create_dot_page(&fresh, w, cx);
                assert_eq!(v.page_editor_fixture_attempts, 0);
                assert!(v.page_review_pin(cx).is_none());
                cx.notify();
            });
            fresh
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            assert!(v.open_inspector_pane(id, DotPane::Goals, w, cx));
            assert!(v.open_inspector_pane(id, DotPane::Library, w, cx));
            v.create_dot_page(&stale_b, w, cx);
            assert_eq!(v.page_editor_fixture_attempts, 0);
            assert_eq!(v.dot_page_title.read(cx).value().as_ref(), "Exact page B");
        });
        click("dot-page-preview", w, cx);
        let current = view.read(cx).page_review_pin(cx).unwrap();
        view.update(cx, |v, cx| {
            v.create_dot_page(&stale_b, w, cx);
            v.discard_page_review(&stale_b, w, cx);
            assert!(v.page_review_pin(cx).as_ref() == Some(&current));
            assert_eq!(v.page_editor_fixture_attempts, 0);
        });
        click("dot-page-confirm", w, cx);
        let v = view.read(cx);
        assert_eq!(v.page_editor_fixture_attempts, 1);
        assert_eq!(
            v.page_editor_fixture_last.as_ref(),
            Some(&("Exact page B".to_owned(), PageLayout::Spatial))
        );
        assert!(v.page_review_pin(cx).is_none());
        assert!(v.dot_page_draft.is_none());
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let v = view.read(cx);
        assert!(v.busy.is_empty());
        assert!(v.dot_page_draft.is_none());
        assert!(v.dot_library_observed.is_none());
        assert_eq!(v.data.account(id).unwrap(), &a);
        assert_eq!(v.page_editor_fixture_attempts, 1);
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
        assert!(w.try_find("dot-page-confirm").is_none());
    })
    .unwrap();
}
