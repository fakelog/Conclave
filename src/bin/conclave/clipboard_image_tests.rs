use super::*;
use gpui_kit::{EntityInputHandler as _, test::TestWindowExt};
use std::{cell::RefCell, io::Cursor, rc::Rc};

fn fixture_image(format: ImageFormat) -> Image {
    let color = ::image::Rgb([18, 166, 93]);
    let pixels = ::image::RgbImage::from_pixel(24, 18, color);
    let encoding = match format {
        ImageFormat::Png => ::image::ImageFormat::Png,
        ImageFormat::Jpeg => ::image::ImageFormat::Jpeg,
        _ => unreachable!(),
    };
    let mut bytes = Cursor::new(Vec::new());
    pixels.write_to(&mut bytes, encoding).unwrap();
    Image::from_bytes(format, bytes.into_inner())
}

#[::core::prelude::v1::test]
fn native_clipboard_image_local_preview_exact_and_stock_text() {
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
    let mut account = Account::new(
        "Synthetic direct",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    account.remote_profile = Some("clipboard-fixture-profile".into());
    account.remote_room = Some("clipboard-fixture-room".into());
    let id = account.id;
    data.add_account(account.clone()).unwrap();
    let mut member = Account::new(
        "Synthetic group member",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    member.remote_profile = Some("clipboard-group-profile".into());
    member.remote_room = Some("clipboard-group-room".into());
    let member_id = member.id;
    data.add_account(member).unwrap();
    let group = data
        .create_owned_room("Synthetic group", vec![member_id], RoomMode::Manual)
        .unwrap();
    store.save(&data).unwrap();
    let baseline = std::fs::read(&path).unwrap();
    let cell = Rc::new(RefCell::new(None::<Entity<View>>));
    let capture = cell.clone();
    let mut app = gpui_kit::HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(gpui_kit::assets::Assets),
        gpui_kit::platform::current_headless_renderer,
    );
    app.update(gpui_kit::init);
    app.update(|cx| Theme::change(ThemeMode::Light, None, cx));
    let opening = app.update(move |cx| {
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
    app.run_until_parked();
    let window = app.update(|cx| cx.windows().last().copied()).unwrap();
    drop(opening);
    let view = cell.borrow_mut().take().unwrap();
    let caption = "Exact local caption ";
    let set = |v: &mut View, w: &mut Window, cx: &mut Context<View>, text: &str| {
        v.composer.update(cx, |input, cx| {
            input.set_value(text, w, cx);
            input.set_selections(vec![(text.len()..text.len(), false)], cx);
            input.focus(w, cx);
        });
    };
    let clean = |v: &View| {
        assert!(v.data.messages(id).is_empty());
        assert!(
            v.data
                .rooms
                .iter()
                .all(|r| r.messages.is_empty() && r.queue.is_empty() && r.active.is_none())
        );
        assert!(v.busy.is_empty());
        assert!(v.dot_watch.is_none() && v.dot_live.is_none());
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
    };
    app.update_window(window, |_, w, cx| {
        view.update(cx, |v, cx| {
            // Navigate with no credential. This fixture never connects.
            v.navigate(Selection::Account(id), w, cx);
            v.inspector = false;
            v.reply_test_forbid_dispatch = true;
            set(v, w, cx, caption);
            cx.notify();
        });
        w.render_frame(cx);
    })
    .unwrap();
    app.run_until_parked();
    // Stock Ctrl+V text/mixed entries, including undo, remain the original
    // Input engine's edits. TestPlatform clipboard is only in-memory.
    app.update_window(window, |_, w, cx| {
        assert!(view.read(cx).clipboard_image_pin(id, cx).is_some());
        cx.write_to_clipboard(ClipboardItem::new_string("Text".into()));
        w.press("ctrl-v", cx);
        w.render_frame(cx);
        assert_eq!(
            view.read(cx).composer.read(cx).value().as_ref(),
            format!("{caption}Text")
        );
        w.press("ctrl-z", cx);
        w.render_frame(cx);
        assert_eq!(view.read(cx).composer.read(cx).value().as_ref(), caption);
        cx.write_to_clipboard(ClipboardItem {
            entries: vec![
                ClipboardEntry::String(ClipboardString::new("Mixed".into())),
                ClipboardEntry::Image(fixture_image(ImageFormat::Png)),
            ],
        });
        w.press("ctrl-v", cx);
        w.render_frame(cx);
        assert_eq!(
            view.read(cx).composer.read(cx).value().as_ref(),
            format!("{caption}Mixed")
        );
        w.press("ctrl-z", cx);
        w.render_frame(cx);
        assert_eq!(view.read(cx).composer.read(cx).value().as_ref(), caption);
        assert!(view.read(cx).dot_image.is_none());
        clean(view.read(cx));
    })
    .unwrap();
    app.run_until_parked();

    for format in [ImageFormat::Png, ImageFormat::Jpeg] {
        let image = fixture_image(format);
        let receipt = conclave::attachment::PreparedImage::decode(&image.bytes).unwrap();
        let clipboard = ClipboardItem::new_image(&image);
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.composer.read(cx).focus_handle(cx).focus(w, cx);
                cx.notify();
            });
            w.render_frame(cx);
            assert!(view.read(cx).clipboard_image_pin(id, cx).is_some());
            cx.write_to_clipboard(clipboard.clone());
            w.press("ctrl-v", cx);
            w.render_frame(cx);
        })
        .unwrap();
        // The real background decode completes before this next event.
        app.run_until_parked();
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            let v = view.read(cx);
            let draft = v.dot_image.as_ref().expect("actual Paste prepared image");
            assert!(draft.source.is_clipboard());
            assert_eq!(draft.image.receipt(), receipt.receipt());
            assert_eq!(draft.image.png(), receipt.png());
            assert!(v.picked_dot_files.is_none() && v.dot_files.is_none());
            assert!(v.dot_files_input.read(cx).value().is_empty());
            assert!(!v.credentials.contains(id)); // offline preview only
            assert_eq!(v.composer.read(cx).value().as_ref(), caption);
            assert_eq!(
                v.composer.read(cx).selections(),
                vec![(caption.len()..caption.len(), false)]
            );
            assert_eq!(cx.read_from_clipboard().as_ref(), Some(&clipboard));
            assert!(w.find("composer-image-chip").visible());
            assert_eq!(
                w.find("composer-remove-image").label(),
                Some("Remove Clipboard image")
            );
            clean(v);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            let bounds = w.find("composer-image-chip").bounds();
            let frame = w.render_to_image().unwrap();
            let scale = w.scale_factor();
            let left = (f32::from(bounds.left()) * scale).round() as u32;
            let right = (f32::from(bounds.right()) * scale).round() as u32;
            let top = (f32::from(bounds.top()) * scale).round() as u32;
            let bottom = (f32::from(bounds.bottom()) * scale).round() as u32;
            let colored = (top..bottom)
                .flat_map(|y| (left..right).map(move |x| (x, y)))
                .filter(|(x, y)| {
                    let p = frame.get_pixel(*x, *y);
                    p[0].abs_diff(18) < 15 && p[1].abs_diff(166) < 15 && p[2].abs_diff(93) < 15
                })
                .count();
            assert!(
                colored > 30,
                "actual normalized image not visible: {colored} pixels"
            );
            w.click("composer-attachment-review", cx);
            w.render_frame(cx);
            let v = view.read(cx);
            assert!(v.image_send_pin(id, cx).is_some()); // fresh painted approval, no credential
            let same_bytes =
                Arc::new(conclave::attachment::PreparedImage::decode(&image.bytes).unwrap());
            assert!(!v.image_discard_current(v.dot_image_source_revision, Some(&same_bytes)));
            assert_eq!(w.find("dot-send-image").disabled(), Some(true));
            assert!(w.try_find("dot-prepare-image").is_none());
            let revision = v.dot_image_source_revision;
            let img = v.dot_image.as_ref().unwrap().image.clone();
            view.update(cx, |v, cx| {
                // A completed clipboard source is not a filesystem grant.
                v.workspace_root.update(cx, |input, cx| {
                    input.set_value("/synthetic/not-read", w, cx)
                });
                assert!(v.image_discard_current(revision, Some(&img)));
            });
            w.render_frame(cx);
            assert!(view.read(cx).image_send_pin(id, cx).is_some());
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            assert!(view.read(cx).image_send_pin(id, cx).is_some());
            w.click("composer-remove-image", cx);
            w.render_frame(cx);
            assert!(view.read(cx).dot_image.is_none());
            assert_eq!(view.read(cx).composer.read(cx).value().as_ref(), caption);
            clean(view.read(cx));
        })
        .unwrap();
        app.run_until_parked();
    }
    // Invalid typed clipboard data never creates a path or reviewed bytes.
    app.update_window(window, |_, w, cx| {
        view.update(cx, |v, cx| set(v, w, cx, caption));
        w.render_frame(cx);
        let unsupported = Image::from_bytes(ImageFormat::Gif, vec![1, 2, 3]);
        let oversized = Image::from_bytes(
            ImageFormat::Png,
            vec![0; conclave::attachment::MAX_INPUT as usize + 1],
        );
        for bad in [unsupported, oversized] {
            cx.write_to_clipboard(ClipboardItem::new_image(&bad));
            w.press("ctrl-v", cx);
            w.render_frame(cx);
            assert!(view.read(cx).dot_image.is_none());
            clean(view.read(cx));
        }
        let repeated = fixture_image(ImageFormat::Png);
        cx.write_to_clipboard(ClipboardItem {
            entries: vec![
                ClipboardEntry::Image(repeated.clone()),
                ClipboardEntry::Image(repeated),
            ],
        });
        w.press("ctrl-v", cx);
        w.render_frame(cx);
        assert!(view.read(cx).dot_image.is_none());
        clean(view.read(cx));
        let wrong = Image::from_bytes(ImageFormat::Jpeg, fixture_image(ImageFormat::Png).bytes);
        cx.write_to_clipboard(ClipboardItem::new_image(&wrong));
        w.press("ctrl-v", cx);
    })
    .unwrap();
    app.run_until_parked();
    app.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        assert!(view.read(cx).dot_image.is_none());
        clean(view.read(cx));
        let image = fixture_image(ImageFormat::Png);
        let clipboard = ClipboardItem::new_image(&image);
        // Existing exact chooser grant blocks Paste without reading paths.
        let grant = PickedDotFiles {
            target: account.clone(),
            paths: vec!["/synthetic/never-read.png".into()],
            image: true,
        };
        view.update(cx, |v, cx| {
            v.picked_dot_files = Some(grant.clone());
            set(v, w, cx, caption);
        });
        w.render_frame(cx);
        cx.write_to_clipboard(clipboard.clone());
        w.press("ctrl-v", cx);
        w.render_frame(cx);
        assert!(view.read(cx).picked_dot_files.as_ref() == Some(&grant));
        assert!(view.read(cx).dot_image.is_none());
        w.click("composer-remove-image", cx);
        w.render_frame(cx);
        assert!(view.read(cx).picked_dot_files.is_none());
        view.update(cx, |v, cx| {
            set(v, w, cx, "@Be");
            v.composer.update(cx, |input, cx| {
                input.replace_and_mark_text_in_range(None, "あ", Some(1..1), w, cx)
            });
            assert!(v.composer.read(cx).is_composing());
        });
        w.render_frame(cx);
        assert!(view.read(cx).clipboard_image_pin(id, cx).is_none());
        w.press("ctrl-v", cx);
        w.render_frame(cx);
        assert!(view.read(cx).dot_image.is_none());
        view.update(cx, |v, cx| {
            v.composer.update(cx, |input, cx| input.unmark_text(w, cx));
            set(v, w, cx, caption);
            v.composer.update(cx, |input, cx| {
                input.set_selections(
                    vec![(0..0, false), (caption.len()..caption.len(), false)],
                    cx,
                )
            });
        });
        w.render_frame(cx);
        assert!(view.read(cx).clipboard_image_pin(id, cx).is_none());
        w.press("ctrl-v", cx);
        w.render_frame(cx);
        assert!(view.read(cx).dot_image.is_none());
        view.update(cx, |v, cx| set(v, w, cx, caption));
        w.render_frame(cx);
    })
    .unwrap();
    app.run_until_parked();
    // Capture an owned local image preparation then perform an ordinary
    // text edit and Undo in a separate actual event turn. Same final bytes,
    // new caption revision: a stale local decode must not be adopted.
    let (held_caption, held_worker) = app
        .update_window(window, |_, _, cx| {
            view.update(cx, |v, cx| {
                let expected = v.clipboard_image_pin(id, cx).unwrap();
                let worker = conclave::active_route::WorkerRoutePin::capture(
                    &v.data,
                    &v.credentials,
                    id,
                    conclave::active_route::RouteUse::Direct,
                )
                .unwrap();
                v.busy.insert(id, worker.cancellation());
                (expected, worker)
            })
        })
        .unwrap();
    app.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        w.input("changed", cx);
        w.press("ctrl-z", cx);
        w.render_frame(cx);
        assert_eq!(view.read(cx).composer.read(cx).value().as_ref(), caption);
    })
    .unwrap();
    app.run_until_parked();
    app.update_window(window, |_, w, cx| {
        view.update(cx, |v, cx| {
            assert_ne!(v.dot_starter_draft_revision, held_caption.caption_revision);
            v.finish_clipboard_image(
                held_caption,
                held_worker,
                conclave::attachment::PreparedImage::decode(&fixture_image(ImageFormat::Png).bytes),
                w,
                cx,
            );
            assert!(v.dot_image.is_none());
            clean(v);
            set(v, w, cx, "");
        });
        w.render_frame(cx);
    })
    .unwrap();
    app.run_until_parked();
    let (held_route, held_worker) = app
        .update_window(window, |_, _, cx| {
            view.update(cx, |v, cx| {
                let expected = v.clipboard_image_pin(id, cx).unwrap();
                let worker = conclave::active_route::WorkerRoutePin::capture(
                    &v.data,
                    &v.credentials,
                    id,
                    conclave::active_route::RouteUse::Direct,
                )
                .unwrap();
                v.busy.insert(id, worker.cancellation());
                (expected, worker)
            })
        })
        .unwrap();
    app.update_window(window, |_, w, cx| {
        view.update(cx, |v, cx| {
            v.navigate(Selection::Workspace, w, cx);
            assert!(v.selection == Selection::Workspace);
            v.navigate(Selection::Account(id), w, cx);
            assert!(v.selection == Selection::Account(id));
            set(v, w, cx, "");
        });
        w.render_frame(cx);
    })
    .unwrap();
    app.run_until_parked();
    app.update_window(window, |_, w, cx| {
        view.update(cx, |v, cx| {
            assert!(v.clipboard_image_pin(id, cx).is_none()); // own pending lease blocks eligibility
            v.finish_clipboard_image(
                held_route,
                held_worker,
                conclave::attachment::PreparedImage::decode(&fixture_image(ImageFormat::Png).bytes),
                w,
                cx,
            );
            assert!(v.dot_image.is_none());
            clean(v);
            set(v, w, cx, caption);
        });
        w.render_frame(cx);
    })
    .unwrap();
    app.run_until_parked();

    app.update_window(window, |_, w, cx| {
        let (expected, worker) = view.update(cx, |v, cx| {
            let expected = v.clipboard_image_pin(id, cx).unwrap();
            let worker = conclave::active_route::WorkerRoutePin::capture(
                &v.data,
                &v.credentials,
                id,
                conclave::active_route::RouteUse::Direct,
            )
            .unwrap();
            v.busy.insert(id, worker.cancellation());
            (expected, worker)
        });
        let cover = w.open_dialog(cx, |dialog, _, _| {
            dialog
                .title("Synthetic cover")
                .child(div().child("No image adoption"))
        });
        w.render_frame(cx);
        view.update(cx, |v, cx| {
            v.finish_clipboard_image(
                expected,
                worker,
                conclave::attachment::PreparedImage::decode(&fixture_image(ImageFormat::Png).bytes),
                w,
                cx,
            );
            assert!(v.dot_image.is_none());
            clean(v);
        });
        w.close_dialog_by_id(cover, cx);
        w.render_frame(cx);
    })
    .unwrap();
    app.run_until_parked();
    app.update_window(window, |_, w, cx| {
        view.update(cx, |v, cx| {
            v.composer.read(cx).focus_handle(cx).focus(w, cx);
            cx.notify();
        });
        w.render_frame(cx);
    })
    .unwrap();
    // Held local decode completion uses the same production finish path,
    // with an exact lease, and cannot be adopted under changed credentials.
    app.update_window(window, |_, w, cx| {
        view.update(cx, |v, cx| {
            let expected = v.clipboard_image_pin(id, cx).unwrap();
            let worker = conclave::active_route::WorkerRoutePin::capture(
                &v.data,
                &v.credentials,
                id,
                conclave::active_route::RouteUse::Direct,
            )
            .unwrap();
            v.busy.insert(id, worker.cancellation());
            v.credentials
                .set(id, "synthetic-not-a-real-token".into())
                .unwrap();
            v.finish_clipboard_image(
                expected,
                worker,
                conclave::attachment::PreparedImage::decode(&fixture_image(ImageFormat::Png).bytes),
                w,
                cx,
            );
            assert!(v.dot_image.is_none() && v.busy.is_empty());
            v.credentials.remove(id);
            let expected = v.clipboard_image_pin(id, cx).unwrap();
            let worker = conclave::active_route::WorkerRoutePin::capture(
                &v.data,
                &v.credentials,
                id,
                conclave::active_route::RouteUse::Direct,
            )
            .unwrap();
            let replacement = Arc::new(AtomicBool::new(false));
            v.busy.insert(id, replacement.clone());
            v.finish_clipboard_image(
                expected,
                worker,
                conclave::attachment::PreparedImage::decode(&fixture_image(ImageFormat::Png).bytes),
                w,
                cx,
            );
            assert!(
                v.busy
                    .get(&id)
                    .is_some_and(|lease| Arc::ptr_eq(lease, &replacement))
            );
            assert!(v.dot_image.is_none());
            v.busy.remove(&id);
            clean(v);
            set(v, w, cx, "");
            v.navigate(Selection::Room(group), w, cx);
            v.set_group_watch(None);
            set(v, w, cx, "Group draft");
        });
        w.render_frame(cx);
        cx.write_to_clipboard(ClipboardItem::new_image(&fixture_image(ImageFormat::Png)));
        w.press("ctrl-v", cx);
        w.render_frame(cx);
        assert!(view.read(cx).dot_image.is_none());
        assert_eq!(
            view.read(cx).composer.read(cx).value().as_ref(),
            "Group draft"
        );
        clean(view.read(cx));
    })
    .unwrap();
    app.run_until_parked();
}
