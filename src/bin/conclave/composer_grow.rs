use super::*;
use gpui_kit::test::TestWindowExt;
use std::{cell::RefCell, rc::Rc};

#[::core::prelude::v1::test]
fn native_composer_fits_actual_wrap_and_shrinks_without_sending() {
    for (width, height) in [(1440., 900.), (1024., 768.)] {
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(move || exercise(width, height))
            .unwrap()
            .join()
            .unwrap();
    }
}

fn exercise(width: f32, height: f32) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let store = Store::new(path.clone()).lock().unwrap();
    let mut data = Snapshot::default();
    let account = Account::new(
        "Composer fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    let id = account.id;
    data.add_account(account).unwrap();
    store.save(&data).unwrap();
    let baseline = std::fs::read(&path).unwrap();
    let slot = Rc::new(RefCell::new(None::<Entity<View>>));
    let capture = slot.clone();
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
                let view = cx.new(move |cx| View::new(store, data, w, cx));
                *capture.borrow_mut() = Some(view.clone());
                view
            },
        )
    });
    cx.run_until_parked();
    let window = cx.update(|cx| cx.windows().last().copied()).unwrap();
    drop(opening);
    let view = slot.borrow_mut().take().unwrap();
    cx.update_window(window, |_, w, cx| {
        view.update(cx, |v, cx| {
            // No credentials, history request, watcher or provider interaction.
            v.navigate(Selection::Account(id), w, cx);
            v.dot_pane = DotPane::Chat;
            cx.notify();
        });
    })
    .unwrap();
    cx.run_until_parked();

    let drafts = [
        String::new(),
        "A\n".into(),
        "W".repeat(96),
        "line\n".repeat(30),
        String::new(),
    ];
    let mut measurements = Vec::new();
    for draft in &drafts {
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.composer
                    .update(cx, |input, cx| input.set_value(draft.as_str(), w, cx));
            });
        })
        .unwrap();
        cx.run_until_parked();
        measurements.push(
            cx.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                let v = view.read(cx);
                let input = v.composer.read(cx);
                let rows = input.display_map().wrap_row_count();
                let content = input.text_bounds().unwrap().size.height;
                let line = input.line_height().unwrap();
                let frame = w.find("conversation-composer-frame").bounds().size.height;
                assert_eq!(input.value().as_ref(), draft);
                assert!(w.find("send").visible());
                assert!(content >= line * rows.min(8) as f32 - px(1.));
                assert!(content <= line * 8. + px(18.));
                assert!(frame <= px(220.), "capped composer frame: {frame:?}");
                assert!(v.data.messages(id).is_empty());
                (rows, frame)
            })
            .unwrap(),
        );
    }
    let [
        (empty_rows, empty),
        (newline_rows, newline),
        (wrap_rows, wrap),
        (long_rows, capped),
        (clear_rows, cleared),
    ] = measurements.as_slice()
    else {
        panic!("all draft measurements required");
    };
    assert_eq!((*empty_rows, *clear_rows), (1, 1));
    assert_eq!(*newline_rows, 2);
    assert!(*wrap_rows > 1);
    assert!(*long_rows > 8);
    assert!(*newline > *empty);
    assert!(*wrap > *empty);
    assert!(*capped > *newline);
    assert!((*cleared - *empty).abs() <= px(1.));
    assert_eq!(std::fs::read(path).unwrap(), baseline);
}
