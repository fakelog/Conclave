//! Exact saved PNG/JPEG/BMP24 normalized snapshot in the native local-only image
//! viewer. No provider call, arbitrary path open, external resource, or reread.
use super::{DotPane, DotSavedPreview, Selection, View};
use conclave::{
    Account, Id, Provider, Snapshot, Store, attachment::PreparedImage,
    dot::downloaded_image_for_desktop_fixture, download_preview::SavedPreview,
    export::PinnedOutput,
};
use gpui_kit::{
    AppContext as _, Bounds, Entity, ScrollDelta, SharedString, WindowBounds, WindowOptions,
    component::{Theme, ThemeMode, WindowExt as _},
    point, px, size,
    test::TestWindowExt,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

const WIDTH: u32 = 1200;
const HEIGHT: u32 = 800;
const COLORS: [[u8; 3]; 4] = [[230, 40, 40], [35, 200, 70], [40, 80, 230], [230, 200, 30]];
fn image_fixture(format: image::ImageFormat) -> Vec<u8> {
    let image = image::RgbImage::from_fn(WIDTH, HEIGHT, |x, y| {
        let i = usize::from(x >= WIDTH / 2) + 2 * usize::from(y >= HEIGHT / 2);
        image::Rgb(COLORS[i])
    });
    let mut output = std::io::Cursor::new(Vec::new());
    image.write_to(&mut output, format).unwrap();
    output.into_inner()
}
// Independent minimal BMP24 bottom-up fixture with four known quadrants.
// No image crate BMP decoder or provider involved.
fn bmp_fixture() -> Vec<u8> {
    let stride = (WIDTH as usize * 3 + 3) & !3;
    let length = 54 + stride * HEIGHT as usize;
    let mut bytes = vec![0; length];
    bytes[..2].copy_from_slice(b"BM");
    bytes[2..6].copy_from_slice(&(length as u32).to_le_bytes());
    bytes[10..14].copy_from_slice(&54u32.to_le_bytes());
    bytes[14..18].copy_from_slice(&40u32.to_le_bytes());
    bytes[18..22].copy_from_slice(&(WIDTH as i32).to_le_bytes());
    bytes[22..26].copy_from_slice(&(HEIGHT as i32).to_le_bytes());
    bytes[26..28].copy_from_slice(&1u16.to_le_bytes());
    bytes[28..30].copy_from_slice(&24u16.to_le_bytes());
    bytes[34..38].copy_from_slice(&((length - 54) as u32).to_le_bytes());
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let index = usize::from(x >= WIDTH / 2) + 2 * usize::from(y >= HEIGHT / 2);
            let [r, g, b] = COLORS[index];
            let offset = 54 + (HEIGHT - 1 - y) as usize * stride + x as usize * 3;
            bytes[offset..offset + 3].copy_from_slice(&[b, g, r]);
        }
    }
    bytes
}
fn assert_picture(cx: &gpui_kit::App, expected: &[u8]) {
    let item = cx.read_from_clipboard().expect("mock clipboard PNG");
    let [gpui_kit::ClipboardEntry::Image(image)] = item.entries.as_slice() else {
        panic!("exactly one image clipboard entry");
    };
    assert_eq!(image.format(), gpui_kit::ImageFormat::Png);
    assert_eq!(image.bytes(), expected);
    assert_eq!(
        image::guess_format(image.bytes()).unwrap(),
        image::ImageFormat::Png
    );
    assert!(item.text().is_none());
}
fn saved(path: &std::path::Path, mime: &str, bytes: &[u8]) -> SavedPreview {
    let output = PinnedOutput::prepare(path).unwrap();
    downloaded_image_for_desktop_fixture(mime, bytes.to_vec())
        .unwrap()
        .save_pinned_with_preview(&output)
        .unwrap()
        .unwrap()
}
fn button(prefix: &str, id: Id) -> SharedString {
    SharedString::from(format!("{prefix}-{id}"))
}
fn reveal(w: &mut gpui_kit::Window, id: &'static str, cx: &mut gpui_kit::App) {
    for _ in 0..12 {
        if w.try_find(id).is_some_and(|e| e.visible()) {
            return;
        }
        w.scroll(
            "workbench-scroll",
            ScrollDelta::Pixels(point(px(0.), px(-140.))),
            cx,
        );
    }
    assert!(w.find(id).visible());
}
fn finish_motion(cx: &mut gpui_kit::HeadlessAppContext, handle: gpui_kit::AnyWindowHandle) {
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| w.render_frame(cx))
        .unwrap();
    cx.run_until_parked();
}
fn screenshot(
    cx: &mut gpui_kit::HeadlessAppContext,
    handle: gpui_kit::AnyWindowHandle,
    kind: &str,
    w: u32,
    h: u32,
    assert_fit_pixels: bool,
) {
    finish_motion(cx, handle);
    let (bounds, scale) = cx
        .update_window(handle, |_, window, _| {
            let id = if assert_fit_pixels {
                "dot-saved-image-fit-frame"
            } else {
                "dot-saved-image-scroll"
            };
            (window.find(id).bounds(), window.scale_factor())
        })
        .unwrap();
    let image = cx
        .capture_screenshot(handle)
        .expect("actual native image frame");
    if assert_fit_pixels {
        // Verify the captured image really contains all four large fixture
        // color regions in the fitted viewport, rather than a blank placeholder.
        // Exact source pixel identity is separately compared against PNG bytes.
        let x0 = (f32::from(bounds.origin.x) * scale).max(0.) as u32;
        let y0 = (f32::from(bounds.origin.y) * scale).max(0.) as u32;
        let x1 = (f32::from(bounds.origin.x + bounds.size.width) * scale).min(image.width() as f32)
            as u32;
        let y1 = (f32::from(bounds.origin.y + bounds.size.height) * scale)
            .min(image.height() as f32) as u32;
        let mut counts = [0usize; 4];
        for y in (y0..y1).step_by(4) {
            for x in (x0..x1).step_by(4) {
                let p = image.get_pixel(x, y).0;
                for (i, color) in COLORS.iter().enumerate() {
                    if p[..3].iter().zip(color).all(|(a, b)| a.abs_diff(*b) < 18) {
                        counts[i] += 1;
                    }
                }
            }
        }
        assert!(
            counts.iter().all(|count| *count > 100),
            "actual fitted image missing quadrant: {counts:?}"
        );
        println!("Actual fit viewport {w}x{h}, quadrant samples={counts:?}");
    }
    if let Some(dir) = std::env::var_os("CONCLAVE_SAVED_IMAGE_SCREENSHOTS") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        image::imageops::resize(&image, w, h, image::imageops::FilterType::Lanczos3)
            .save(dir.join(format!("{kind}-{w}x{h}.png")))
            .unwrap();
    }
}
#[test]
fn native_saved_image_zoom_offscreen_window() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            for (w, h) in [(1440, 900), (1024, 768)] {
                exercise(w, h);
            }
        })
        .unwrap()
        .join()
        .unwrap();
}
fn exercise(width: u32, height: u32) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let store = Store::new(path.clone()).lock().unwrap();
    let mut data = Snapshot::default();
    let a = Account::new(
        "Synthetic image Dot",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    let b = Account::new(
        "Other image Dot",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    let (aid, bid) = (a.id, b.id);
    data.add_account(a).unwrap();
    data.add_account(b).unwrap();
    store.save(&data).unwrap();
    let baseline = std::fs::read(&path).unwrap();
    let png = image_fixture(image::ImageFormat::Png);
    let jpeg = image_fixture(image::ImageFormat::Jpeg);
    let expected_png = PreparedImage::decode(&png).unwrap();
    let expected_jpeg = PreparedImage::decode(&jpeg).unwrap();
    let png_path = dir.path().join("actual.png");
    let jpeg_path = dir.path().join("actual.jpg");
    let png_saved = saved(&png_path, "image/png", &png);
    let jpeg_saved = saved(&jpeg_path, "image/jpeg", &jpeg);
    let bmp_path = dir.path().join("actual.bmp");
    let bmp = bmp_fixture();
    assert!(PreparedImage::decode(&bmp).is_err());
    let bmp_saved = saved(&bmp_path, "image/bmp", &bmp);
    let expected_bmp = match &bmp_saved {
        SavedPreview::Image(image) => {
            assert_eq!(image.mime_type(), "image/bmp");
            assert_eq!(image.dimensions(), (WIDTH, HEIGHT));
            image.png().to_vec()
        }
        _ => panic!("BMP24 saved image missing"),
    };
    std::fs::write(&bmp_path, b"DISK_REPLACED_BMP").unwrap();

    // These are the exact normalized source bytes already captured by the
    // real pinned-save operation. Replace both files afterwards.
    std::fs::write(&png_path, b"DISK_REPLACED_PNG").unwrap();
    std::fs::write(&jpeg_path, b"DISK_REPLACED_JPEG").unwrap();
    let decoded = image::load_from_memory(expected_png.png())
        .unwrap()
        .to_rgb8();
    assert_eq!(decoded.dimensions(), (WIDTH, HEIGHT));
    for (i, (x, y)) in [(100, 100), (1100, 100), (100, 700), (1100, 700)]
        .into_iter()
        .enumerate()
    {
        assert_eq!(decoded.get_pixel(x, y).0, COLORS[i]);
    }
    let target = data.account(aid).unwrap().clone();
    let slot = Rc::new(RefCell::new(None::<Entity<View>>));
    let capture = slot.clone();
    let mut cx = gpui_kit::HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(gpui_kit::assets::Assets),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(gpui_kit::init);
    cx.update(|cx| {
        Theme::change(ThemeMode::Light, None, cx);
        crate::bind_navigation_keys(cx);
    });
    let opening = cx.update(move |cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Default::default(),
                    size: size(px(width as f32), px(height as f32)),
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
    let view = slot.borrow_mut().take().unwrap();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click(button("account", aid), cx);
        if w.try_find("dot-pane-Media").is_none() {
            w.click("workbench-category-Pages", cx);
        }
        crate::reveal_inspector_section(w, "dot-pane-Media", cx);
        crate::open_inspector_section(w, "dot-pane-Media", cx);
        assert!(view.read(cx).dot_pane == DotPane::Media);
        view.update(cx, |v, cx| {
            v.dot_saved_preview = Some(DotSavedPreview::new(target.clone(), png_saved));
            cx.notify();
        });
        w.render_frame(cx);
        reveal(w, "dot-saved-image-open", cx);
        w.click("dot-saved-image-open", cx);
        assert!(w.find("dot-saved-image-fit-frame").visible());
        assert_eq!(w.find("dot-saved-image-fit").selected(), Some(true));
        assert!(w.try_find("dot-saved-document-source-body").is_none());
        let bytes = view
            .read(cx)
            .saved_document
            .as_ref()
            .unwrap()
            .normalized_image_bytes()
            .unwrap();
        assert_eq!(bytes, expected_png.png());
        assert_eq!(image::guess_format(bytes).unwrap(), image::ImageFormat::Png);
    })
    .unwrap();
    screenshot(&mut cx, handle, "fit", width, height, true);
    cx.update_window(handle, |_, w, cx| {
        assert!(!w.is_window_active());
        let stale = view.read(cx).saved_picture_test_action().unwrap();
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
            "inactive sentinel".into(),
        ));
        view.update(cx, |v, cx| {
            assert!(!v.copy_saved_picture_for_test(&stale, w, cx))
        });
        assert_eq!(
            cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
            Some("inactive sentinel")
        );
        w.activate_window();
    })
    .unwrap();
    cx.run_until_parked();
    let old_picture = cx
        .update_window(handle, |_, w, cx| {
            assert!(w.is_window_active());
            w.render_frame(cx);
            let old = view.read(cx).saved_picture_test_action().unwrap();
            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                "picture sentinel".into(),
            ));
            w.click("dot-saved-image-copy-picture", cx);
            w.render_frame(cx);
            assert_picture(cx, expected_png.png());
            assert_eq!(
                w.find("dot-saved-image-copy-picture").label(),
                Some("Copy requested")
            );
            let cover = w.open_dialog(cx, |d, _, _| d.title("Synthetic picture cover"));
            w.render_frame(cx);
            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                "covered sentinel".into(),
            ));
            view.update(cx, |v, cx| {
                assert!(!v.copy_saved_picture_for_test(&old, w, cx))
            });
            assert_eq!(
                cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                Some("covered sentinel")
            );
            w.close_dialog_by_id(cover, cx);
            old
        })
        .unwrap();
    finish_motion(&mut cx, handle);
    cx.update_window(handle, |_, w, cx| {
        // Even equal bytes in a replaced Arc cannot authorize an old painted action.
        let original = view.update(cx, |v, cx| {
            let a = v.replace_saved_picture_arc_for_test().unwrap();
            cx.notify();
            a
        });
        assert_eq!(original.bytes(), expected_png.png());
        view.update(cx, |v, cx| {
            assert!(!v.copy_saved_picture_for_test(&old_picture, w, cx))
        });
        assert_eq!(
            cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
            Some("covered sentinel")
        );
        w.render_frame(cx);
        w.click("dot-saved-image-copy-picture", cx);
        assert_picture(cx, expected_png.png());
        drop(original);
    })
    .unwrap();

    cx.update_window(handle, |_, w, cx| {
        // Actual keyboard events only while the image modal owns focus.
        w.click("dot-saved-image-fit", cx);
        w.press("=", cx);
        w.render_frame(cx);
        assert_eq!(
            w.find("dot-saved-image-pixels").bounds().size,
            size(px(1500.), px(1000.))
        );
        w.press("-", cx);
        w.render_frame(cx);
        assert_eq!(
            w.find("dot-saved-image-pixels").bounds().size,
            size(px(1200.), px(800.))
        );
        w.press("shift-=", cx);
        w.render_frame(cx);
        assert_eq!(
            w.find("dot-saved-image-pixels").bounds().size,
            size(px(1500.), px(1000.))
        );
        w.press("ctrl-=", cx);
        w.render_frame(cx);
        assert_eq!(
            w.find("dot-saved-image-pixels").bounds().size,
            size(px(1500.), px(1000.))
        );
        w.press("0", cx);
        w.render_frame(cx);
        assert_eq!(w.find("dot-saved-image-actual").selected(), Some(true));
        assert_eq!(
            w.find("dot-saved-image-pixels").bounds().size,
            size(px(1200.), px(800.))
        );
        w.click("dot-saved-image-actual", cx);
        let actual = w.find("dot-saved-image-pixels").bounds();
        assert_eq!(actual.size, size(px(1200.), px(800.)));
        w.click("dot-saved-image-in", cx);
        let zoomed = w.find("dot-saved-image-pixels").bounds();
        assert_eq!(zoomed.size, size(px(1500.), px(1000.)));
        let viewport = w.find("dot-saved-image-scroll").bounds();
        assert!(
            zoomed.size.width > viewport.size.width && zoomed.size.height > viewport.size.height
        );
        w.scroll(
            "dot-saved-image-scroll",
            ScrollDelta::Pixels(point(px(-200.), px(0.))),
            cx,
        );
        w.scroll(
            "dot-saved-image-scroll",
            ScrollDelta::Pixels(point(px(0.), px(-200.))),
            cx,
        );
        let p = w.find("dot-saved-image-pixels").bounds().origin;
        assert!(
            p.x < zoomed.origin.x && p.y < zoomed.origin.y,
            "actual both-axis scroll"
        );
        for _ in 0..7 {
            if w.find("dot-saved-image-in").disabled() == Some(true) {
                break;
            }
            w.click("dot-saved-image-in", cx);
        }
        assert_eq!(w.find("dot-saved-image-in").disabled(), Some(true));
        assert_eq!(
            w.find("dot-saved-image-pixels").bounds().size,
            size(px(3600.), px(2400.))
        );
        w.click("dot-saved-image-actual", cx);
        w.click("dot-saved-image-in", cx);
        assert_eq!(
            w.find("dot-saved-image-pixels").bounds().size,
            size(px(1500.), px(1000.))
        );
    })
    .unwrap();
    screenshot(&mut cx, handle, "zoom", width, height, false);
    cx.update_window(handle, |_, w, cx| {
        w.click("dot-saved-image-actual", cx);
        w.click("dot-saved-image-out", cx);
        assert_eq!(
            w.find("dot-saved-image-pixels").bounds().size,
            size(px(900.), px(600.))
        );
        w.click("dot-saved-image-out", cx);
        assert_eq!(
            w.find("dot-saved-image-pixels").bounds().size,
            size(px(600.), px(400.))
        );
        assert_eq!(w.find("dot-saved-image-out").disabled(), Some(true));
        w.click("dot-saved-image-fit", cx);
        assert!(w.find("dot-saved-image-fit-frame").visible());
        w.click("dot-saved-document-close", cx);
        assert!(view.read(cx).saved_document.is_none());
    })
    .unwrap();
    finish_motion(&mut cx, handle);
    cx.update_window(handle, |_, w, cx| {
        reveal(w, "dot-saved-image-open", cx);
        w.click("dot-saved-image-open", cx);
        assert_eq!(w.find("dot-saved-image-fit").selected(), Some(true));
        // Same route, new exact saved generation, old modal closes.
        view.update(cx, |v, cx| {
            v.dot_saved_preview = Some(DotSavedPreview::new(target.clone(), bmp_saved));
            cx.notify();
        });
        w.render_frame(cx);
        assert!(view.read(cx).saved_document.is_none());
        assert!(w.try_find("dot-saved-image-fit-frame").is_none());
    })
    .unwrap();
    finish_motion(&mut cx, handle);
    cx.update_window(handle, |_, w, cx| {
        reveal(w, "dot-saved-image-open", cx);
        w.click("dot-saved-image-open", cx);
        assert!(w.find("dot-saved-image-fit-frame").visible());
        assert_eq!(
            view.read(cx)
                .saved_document
                .as_ref()
                .unwrap()
                .normalized_image_bytes()
                .unwrap(),
            expected_bmp
        );
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
            "new source sentinel".into(),
        ));
        view.update(cx, |v, cx| {
            assert!(!v.copy_saved_picture_for_test(&old_picture, w, cx))
        });
        assert_eq!(
            cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
            Some("new source sentinel")
        );
        w.click("dot-saved-image-copy-picture", cx);
        assert_picture(cx, &expected_bmp);
        w.click("dot-saved-image-actual", cx);
        assert_eq!(
            w.find("dot-saved-image-pixels").bounds().size,
            size(px(WIDTH as f32), px(HEIGHT as f32))
        );
        w.click("dot-saved-image-fit", cx);
    })
    .unwrap();
    // Actual native pixels must show the four independently defined
    // quadrants even after replacing the original saved BMP path.
    screenshot(&mut cx, handle, "bmp-fit", width, height, true);
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            v.dot_saved_preview = Some(DotSavedPreview::new(target.clone(), jpeg_saved));
            cx.notify();
        });
        w.render_frame(cx);
        assert!(view.read(cx).saved_document.is_none());
    })
    .unwrap();
    finish_motion(&mut cx, handle);
    cx.update_window(handle, |_, w, cx| {
        reveal(w, "dot-saved-image-open", cx);
        w.click("dot-saved-image-open", cx);
        assert_eq!(
            view.read(cx)
                .saved_document
                .as_ref()
                .unwrap()
                .normalized_image_bytes()
                .unwrap(),
            expected_jpeg.png()
        );
        assert_eq!(w.find("dot-saved-image-fit").selected(), Some(true));
        let current = view.read(cx).saved_picture_test_action().unwrap();
        w.click("dot-saved-image-copy-picture", cx);
        assert_picture(cx, expected_jpeg.png());
        // Account switch invalidates the view independently of file content.
        view.update(cx, |v, cx| v.navigate(Selection::Account(bid), w, cx));
        w.render_frame(cx);
        assert!(view.read(cx).saved_document.is_none());
        assert!(view.read(cx).dot_saved_preview.is_none());
        assert!(w.try_find("dot-saved-image-fit-frame").is_none());
        assert!(view.read(cx).selection == Selection::Account(bid));
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("route sentinel".into()));
        view.update(cx, |v, cx| {
            assert!(!v.copy_saved_picture_for_test(&current, w, cx))
        });
        assert_eq!(
            cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
            Some("route sentinel")
        );
        assert!(view.read(cx).credentials.is_empty() && view.read(cx).busy.is_empty());
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
    })
    .unwrap();
}
