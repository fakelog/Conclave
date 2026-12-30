//! Synthetic 1k direct transcript with variable-height rows and two exact
//! search hits, compared against the same native full-tree renderer.
use super::{Selection, View};
use conclave::{Account, Delivery, Id, Message, Provider, Role, Snapshot, Store};
use gpui_kit::{
    AppContext as _, Bounds, Entity, Focusable as _, SharedString, WindowBounds, WindowOptions,
    component::{Theme, ThemeMode},
    px, size,
    test::TestWindowExt,
};
use std::{cell::RefCell, rc::Rc, sync::Arc, time::Instant};

#[test]
fn native_virtual_direct_long_transcript() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise)
        .unwrap()
        .join()
        .unwrap();
}
fn button(prefix: &str, id: Id) -> SharedString {
    SharedString::from(format!("{prefix}-{id}"))
}
/// Deliberately reveal an old local row through the existing Find route;
/// fresh normal navigation now opens the latest ordinary Dot history.
fn reveal_old_row(
    view: &Entity<View>,
    account: Id,
    query: &str,
    w: &mut gpui_kit::Window,
    cx: &mut gpui_kit::App,
) {
    view.update(cx, |v, cx| {
        v.toggle_direct_search(account, w, cx);
        v.direct_search_query
            .update(cx, |input, cx| input.set_value(query.to_owned(), w, cx));
        v.direct_search_changed(cx);
    });
    w.render_frame(cx);
    view.update(cx, |v, cx| v.toggle_direct_search(account, w, cx));
    w.render_frame(cx);
}
fn exercise() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let store = Store::new(path.clone()).lock().unwrap();
    let mut data = Snapshot::default();
    let a = Account::new(
        "Long fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    let b = Account::new(
        "Other fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    let (aid, bid) = (a.id, b.id);
    data.add_account(a).unwrap();
    data.add_account(b).unwrap();
    let mut ids = Vec::new();
    for i in 0..1000 {
        let mut body = format!("Fixture row {i} ");
        if i == 17 || i == 941 {
            body.push_str(" exact-needle ");
        }
        if i % 211 == 0 {
            body.push_str(&"long variable-height line across viewport ".repeat(400));
        }
        if i % 3 == 0 {
            body.push_str(&"variable-width text across multiple lines\n".repeat(8 + i % 31));
        } else {
            body.push_str(&"short text ".repeat(i % 11));
        }
        let mut m = Message::new(
            if i % 2 == 0 {
                Role::Assistant
            } else {
                Role::User
            },
            body,
            None,
            Delivery::Accepted,
        )
        .unwrap();
        m.created_at_ms = i as u64 + 1;
        ids.push(m.id);
        data.append(aid, m).unwrap();
    }
    let other = Message::new(
        Role::Assistant,
        "other private account fixture".into(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    let other_id = other.id;
    data.append(bid, other).unwrap();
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
    cx.update(|cx| Theme::change(ThemeMode::Light, None, cx));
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
    let view = slot.borrow_mut().take().unwrap();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click(button("account", aid), cx);
        assert!(view.read(cx).virtual_direct.is_some());
        assert!(w.find(button("chat-message", ids[999])).visible());
        assert!(
            view.read(cx)
                .virtual_direct
                .as_ref()
                .unwrap()
                .state()
                .read(cx)
                .is_following_tail()
        );
        assert!(w.try_find(button("chat-message", ids[500])).is_none());
        // Compare the same top-positioned content in the two benchmark
        // renderers; the original timing scenario is not a startup assertion.
        reveal_old_row(&view, aid, "Fixture row 0 ", w, cx);
        assert!(w.find(button("chat-message", ids[0])).visible());
    })
    .unwrap();
    // Same history, same width, same forced owner render. Measure wall time,
    // not a claimed GPU throughput; this fixture deliberately no I/O.
    let mut timings = [Vec::new(), Vec::new()];
    let prepended = Message::new(
        Role::System,
        "Late inserted start fixture".into(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    let prepended_id = prepended.id;
    cx.update_window(handle, |_, w, cx| {
        for (mode, disable) in [false, true].into_iter().enumerate() {
            view.update(cx, |v, cx| {
                v.virtual_direct_disabled = disable;
                cx.notify();
            });
            w.render_frame(cx);
            for _ in 0..3 {
                let start = Instant::now();
                view.update(cx, |_, cx| cx.notify());
                w.render_frame(cx);
                timings[mode].push(start.elapsed());
            }
        }
        view.update(cx, |v, cx| {
            v.virtual_direct_disabled = false;
            cx.notify();
        });
        w.render_frame(cx);
        assert!(view.read(cx).virtual_direct.is_some());
        w.click("direct-search-toggle", cx);
        // Projection changes before the input observer's pending UUID scroll
        // is applied. The search must use the revised model coordinates.
        view.update(cx, |v, cx| {
            v.data
                .conversations
                .get_mut(&aid)
                .unwrap()
                .messages
                .insert(0, prepended);
            v.direct_search_query
                .update(cx, |input, cx| input.set_value("exact-needle", w, cx));
            cx.notify();
        });
    })
    .unwrap();
    timings.iter_mut().for_each(|samples| samples.sort());
    println!(
        "1000 rows fixture bytes={} median virtual={:?}, full={:?}, samples={timings:?}",
        baseline.len(),
        timings[0][1],
        timings[1][1]
    );
    assert!(
        timings[0][1] < timings[1][1],
        "virtual native render must improve the same fixture"
    );
    cx.run_until_parked();
    let mut removed_cache = None;
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(
            view.read(cx).direct_search.as_ref().unwrap().selected,
            Some(ids[17])
        );
        assert_eq!(
            view.read(cx).virtual_direct.as_ref().unwrap().ids()[0],
            prepended_id
        );
        assert!(w.find(button("chat-message", ids[17])).visible());
        assert_eq!(
            view.read(cx)
                .virtual_direct
                .as_ref()
                .unwrap()
                .search_hits("exact-needle"),
            Some(&[ids[17], ids[941]][..])
        );
        assert!(
            view.read(cx)
                .virtual_direct
                .as_ref()
                .unwrap()
                .search_hits("different-query")
                .is_none()
        );
        w.click("direct-search-next", cx);
        assert_eq!(
            view.read(cx).direct_search.as_ref().unwrap().selected,
            Some(ids[941])
        );
        assert!(w.find(button("chat-message", ids[941])).visible());
        assert!(
            view.read(cx)
                .direct_search_query
                .read(cx)
                .focus_handle(cx)
                .is_focused(w)
        );
        w.click("direct-search-filter", cx);
        assert_eq!(
            view.read(cx).virtual_direct.as_ref().unwrap().ids(),
            vec![ids[17], ids[941]]
        );
        assert!(w.find(button("chat-message", ids[941])).visible());
        w.click("direct-search-prev", cx);
        assert!(w.find(button("chat-message", ids[17])).visible());
        let before_height = w.find(button("chat-message", ids[17])).bounds().size.height;
        // Same ID with replaced variable-height content; exact snapshot must
        // invalidate geometry and retain only the active UUID projection.
        view.update(cx, |v, cx| {
            let target = v
                .data
                .conversations
                .get_mut(&aid)
                .unwrap()
                .messages
                .iter_mut()
                .find(|m| m.id == ids[17])
                .unwrap();
            target.text.push_str(&" extra geometry\n".repeat(35));
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.find(button("chat-message", ids[17])).visible());
        assert!(w.find(button("chat-message", ids[17])).bounds().size.height > before_height);
        // Cached search IDs are invalidated even when the message ID stays
        // the same and only its text ceases matching the active query.
        view.update(cx, |v, cx| {
            let row = v
                .data
                .conversations
                .get_mut(&aid)
                .unwrap()
                .messages
                .iter_mut()
                .find(|m| m.id == ids[17])
                .unwrap();
            row.text = row.text.replace("exact-needle", "changed-content");
            cx.notify();
        });
        w.render_frame(cx);
        assert_eq!(
            view.read(cx)
                .virtual_direct
                .as_ref()
                .unwrap()
                .search_hits("exact-needle"),
            Some(&[ids[941]][..])
        );
        assert_eq!(
            view.read(cx).virtual_direct.as_ref().unwrap().ids(),
            vec![ids[941]]
        );
        assert!(w.find(button("chat-message", ids[941])).visible());
        w.click("direct-search-toggle", cx);
        assert_eq!(
            view.read(cx).virtual_direct.as_ref().unwrap().ids().len(),
            1001
        );
        view.update(cx, |v, cx| {
            v.virtual_direct
                .as_ref()
                .unwrap()
                .state()
                .update(cx, |state, cx| state.scroll_to_end(cx));
        });
        w.render_frame(cx);
        assert!(w.find(button("chat-message", ids[999])).visible());
        let appended = Message::new(
            Role::Assistant,
            "Tail append fixture".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        let appended_id = appended.id;
        view.update(cx, |v, cx| {
            v.data.append(aid, appended).unwrap();
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.find(button("chat-message", appended_id)).visible());
        assert!(
            view.read(cx)
                .virtual_direct
                .as_ref()
                .unwrap()
                .state()
                .read(cx)
                .is_following_tail()
        );
        view.update(cx, |v, cx| {
            v.composer
                .update(cx, |input, cx| input.set_value("existing draft", w, cx))
        });
        w.click(button("account", bid), cx);
        assert!(view.read(cx).selection == Selection::Account(aid));
        assert!(view.read(cx).virtual_direct.is_some());
        view.update(cx, |v, cx| {
            v.composer
                .update(cx, |input, cx| input.set_value("", w, cx))
        });
        removed_cache = Some(
            view.read(cx)
                .virtual_direct
                .as_ref()
                .unwrap()
                .weak_messages(),
        );
        w.click(button("account", bid), cx);
        assert!(view.read(cx).selection == Selection::Account(bid));
        assert!(view.read(cx).virtual_direct.is_none());
        assert!(w.find(button("chat-message", other_id)).visible());
        assert!(w.try_find(button("chat-message", ids[999])).is_none());
        assert!(w.try_find(button("chat-message", appended_id)).is_none());
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(
            removed_cache.as_ref().unwrap().upgrade().is_none(),
            "old private immutable render snapshot must be released after route transition"
        );
        w.click(button("account", aid), cx);
        assert!(view.read(cx).virtual_direct.is_some());
        let latest = view.read(cx).data.messages(aid).last().unwrap().id;
        assert!(w.find(button("chat-message", latest)).visible());
        assert!(
            view.read(cx)
                .virtual_direct
                .as_ref()
                .unwrap()
                .state()
                .read(cx)
                .is_following_tail()
        );
        assert!(w.try_find(button("chat-message", other_id)).is_none());
        let old_state = view
            .read(cx)
            .virtual_direct
            .as_ref()
            .unwrap()
            .state()
            .clone();
        view.update(cx, |v, cx| {
            v.data
                .account_mut(aid)
                .unwrap()
                .set_proxy("http://127.0.0.1:1")
                .unwrap();
            cx.notify();
        });
        w.render_frame(cx);
        let new_state = view
            .read(cx)
            .virtual_direct
            .as_ref()
            .unwrap()
            .state()
            .clone();
        assert_ne!(
            old_state.entity_id(),
            new_state.entity_id(),
            "exact account route change rekeys viewport"
        );
        assert!(w.find(button("chat-message", prepended_id)).visible());
        assert!(view.read(cx).composer.read(cx).value().is_empty());
        assert!(view.read(cx).credentials.is_empty() && view.read(cx).busy.is_empty());
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
    })
    .unwrap();
    if let Some(path) = std::env::var_os("CONCLAVE_VIRTUAL_DIRECT_SCREENSHOT") {
        cx.run_until_parked();
        cx.capture_screenshot(handle).unwrap().save(path).unwrap();
    }
}

/// This test checks actual GPU output, not a hand-picked replacement palette.
/// Switching the framework theme must repaint the existing retained rows.
#[test]
fn native_direct_semantic_colors_repaint_retained_timeline() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_semantic_colors)
        .unwrap()
        .join()
        .unwrap();
}
fn exercise_semantic_colors() {
    use conclave::local_settings::{AppearancePreference, LocalSettings};
    use gpui_kit::{Hsla, Pixels, Rgba};
    const WIDTH: f32 = 1440.;
    const HEIGHT: f32 = 900.;
    fn assert_color(frame: &image::RgbaImage, bounds: Bounds<Pixels>, color: Hsla, role: &str) {
        let rgba = Rgba::from(color);
        let expected = [rgba.r, rgba.g, rgba.b].map(|v| (v * 255.).round() as u8);
        let sx = frame.width() as f32 / WIDTH;
        let sy = frame.height() as f32 / HEIGHT;
        let x0 = (bounds.origin.x.as_f32() * sx).ceil() as u32 + 4;
        let y0 = (bounds.origin.y.as_f32() * sy).ceil() as u32 + 4;
        let x1 = ((bounds.origin.x + bounds.size.width).as_f32() * sx).floor() as u32 - 4;
        let y1 = ((bounds.origin.y + bounds.size.height).as_f32() * sy).floor() as u32 - 4;
        assert!(
            x1 > x0 && y1 > y0 && x1 <= frame.width() && y1 <= frame.height(),
            "{role} bounds must be visible"
        );
        let mut count = 0;
        for y in y0..y1 {
            for x in x0..x1 {
                let actual = frame.get_pixel(x, y).0;
                if actual[..3]
                    .iter()
                    .zip(expected)
                    .all(|(a, b)| a.abs_diff(b) <= 2)
                {
                    count += 1;
                }
            }
        }
        assert!(
            count > 30,
            "{role} has no stock semantic fill {expected:?} in {bounds:?}, only {count} pixels"
        );
    }

    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let account = Account::new(
        "Theme fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    let aid = account.id;
    data.add_account(account).unwrap();
    let user = Message::new(
        Role::User,
        "Stock semantic user bubble fixture".into(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    let user_id = user.id;
    data.append(aid, user).unwrap();
    let assistant=Message::new(Role::Assistant,"# Theme fixture heading\n\nLiteral **Markdown** body and `inline code`.\n\n```text\nStock semantic code panel\n```".into(),None,Delivery::Accepted).unwrap();
    let assistant_id = assistant.id;
    data.append(aid, assistant).unwrap();
    // Keep the first assistant in the rich budget and cross the virtualization threshold.
    for n in 0..=super::virtual_direct::VIRTUAL_THRESHOLD {
        data.append(
            aid,
            Message::new(Role::User, format!("Filler {n}"), None, Delivery::Accepted).unwrap(),
        )
        .unwrap();
    }
    store
        .save_local_settings(
            &mut data,
            LocalSettings {
                appearance: AppearancePreference::Light,
                ..LocalSettings::default()
            },
        )
        .unwrap();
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
                    size: size(px(WIDTH), px(HEIGHT)),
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
    let (retained, original_messages) = cx
        .update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.click(button("account", aid), cx);
            w.render_frame(cx);
            reveal_old_row(&view, aid, "Stock semantic user bubble fixture", w, cx);
            let timeline = view.read(cx).virtual_direct.as_ref().unwrap();
            (timeline.state().entity_id(), timeline.weak_messages())
        })
        .unwrap();
    for (preference, mode, suffix) in [
        (AppearancePreference::Light, ThemeMode::Light, "light"),
        (AppearancePreference::Dark, ThemeMode::Dark, "dark"),
        (
            AppearancePreference::Light,
            ThemeMode::Light,
            "light-reread",
        ),
    ] {
        let (colors, user_bounds, assistant_bounds) = cx
            .update_window(handle, |_, w, cx| {
                view.update(cx, |v, cx| v.set_appearance(preference, w, cx));
                w.render_frame(cx);
                assert_eq!(Theme::global(cx).mode, mode);
                let timeline = view.read(cx).virtual_direct.as_ref().unwrap();
                assert_eq!(timeline.state().entity_id(), retained);
                assert!(std::sync::Weak::ptr_eq(
                    &timeline.weak_messages(),
                    &original_messages
                ));
                let user = w.find(button("chat-message", user_id));
                let assistant = w.find(button("chat-message", assistant_id));
                assert!(user.visible() && assistant.visible());
                assert!(view.read(cx).credentials.is_empty() && view.read(cx).busy.is_empty());
                (
                    Theme::global(cx).color_tokens(),
                    user.bounds(),
                    assistant.bounds(),
                )
            })
            .unwrap();
        cx.run_until_parked();
        let frame = cx
            .capture_screenshot(handle)
            .expect("actual native stock-theme frame");
        assert_color(&frame, user_bounds, colors.secondary, "user bubble");
        assert_color(
            &frame,
            assistant_bounds,
            colors.surface,
            "assistant surface",
        );
        assert_color(
            &frame,
            assistant_bounds,
            colors.muted,
            "Markdown code panel",
        );
        if let Some(dir) = std::env::var_os("CONCLAVE_DIRECT_THEME_SCREENSHOTS") {
            frame
                .save(std::path::Path::new(&dir).join(format!("direct-{suffix}.png")))
                .unwrap();
        }
    }
    // Nonvirtual fallback uses the exact same semantic row renderer.
    let (colors, user_bounds, assistant_bounds) = cx
        .update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.virtual_direct_disabled = true;
                v.set_appearance(AppearancePreference::Dark, w, cx);
                cx.notify();
            });
            w.render_frame(cx);
            assert!(view.read(cx).virtual_direct.is_none());
            (
                Theme::global(cx).color_tokens(),
                w.find(button("chat-message", user_id)).bounds(),
                w.find(button("chat-message", assistant_id)).bounds(),
            )
        })
        .unwrap();
    cx.run_until_parked();
    let frame = cx.capture_screenshot(handle).unwrap();
    assert_color(
        &frame,
        user_bounds,
        colors.secondary,
        "fallback user bubble",
    );
    assert_color(
        &frame,
        assistant_bounds,
        colors.surface,
        "fallback assistant bubble",
    );
    assert_color(
        &frame,
        assistant_bounds,
        colors.muted,
        "fallback Markdown code panel",
    );
}

/// Actual native short and retained transcripts share chronology, stable
/// message IDs, filtering and prepend invalidation. No provider connection.
#[test]
fn native_direct_chronology_short_and_retained() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_direct_chronology)
        .unwrap()
        .join()
        .unwrap();
}

fn exercise_direct_chronology() {
    const DAY: u64 = 24 * 60 * 60 * 1000;
    use conclave::direct_chronology::RUN_GAP_MS;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("chronology.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let mut fixtures = Vec::new();
    for (name, count) in [
        ("Short chronology", 8),
        (
            "Retained chronology",
            super::virtual_direct::VIRTUAL_THRESHOLD + 1,
        ),
    ] {
        let account = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        let id = account.id;
        data.add_account(account).unwrap();
        let mut ids = Vec::new();
        for (role, body, stamp) in [
            (Role::Assistant, "chronology needle first", DAY + 1000),
            (Role::Assistant, "chronology needle second", DAY + 2000),
            (Role::User, "hidden interruption", DAY + 3000),
            (Role::Assistant, "chronology needle third", DAY + 4000),
            (
                Role::Assistant,
                "exact five minute gap",
                DAY + 4000 + RUN_GAP_MS,
            ),
            (Role::Assistant, "unknown fixture first", 0),
            (Role::Assistant, "unknown fixture second", 0),
            (Role::Assistant, "next day fixture", 2 * DAY),
        ] {
            let mut message = Message::new(role, body.into(), None, Delivery::Accepted).unwrap();
            message.created_at_ms = stamp;
            ids.push(message.id);
            data.append(id, message).unwrap();
        }
        for index in 8..count {
            let mut message = Message::new(
                Role::Assistant,
                format!("Filler {index}"),
                None,
                Delivery::Accepted,
            )
            .unwrap();
            message.created_at_ms = 2 * DAY + index as u64;
            data.append(id, message).unwrap();
        }
        fixtures.push((id, ids, count > super::virtual_direct::VIRTUAL_THRESHOLD));
    }
    store.save(&data).unwrap();
    let slot = Rc::new(RefCell::new(None::<Entity<View>>));
    let capture = slot.clone();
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
    let view = slot.borrow_mut().take().unwrap();

    fn assert_day(w: &gpui_kit::Window, id: Id, expected: &str) {
        let node = button("chat-day-divider", id);
        let item = w.find(node.clone());
        assert!(item.visible(), "Missing visible date divider {id}");
        assert!(item.focused().is_none());
        assert!(
            gpui_kit::base::test_support::texts(w)
                .iter()
                .any(|text| text.visible()
                    && text.text() == expected
                    && text.path().contains(&node.clone().into())),
            "Missing exact date label {expected}"
        );
    }

    for (account, ids, retained) in fixtures {
        cx.update_window(handle, |_, w, cx| {
            w.set_view_retention(false);
            w.render_frame(cx);
            w.click(button("account", account), cx);
            w.render_frame(cx);
            assert_eq!(view.read(cx).virtual_direct.is_some(), retained);
            reveal_old_row(&view, account, "chronology needle first", w, cx);
            assert_day(w, ids[0], "1970-01-02 UTC");
            assert!(w.find(button("chat-run-avatar", ids[0])).visible());
            assert!(w.try_find(button("chat-run-avatar", ids[1])).is_none());
            assert!(w.try_find(button("chat-day-divider", ids[1])).is_none());
            assert!(w.find(button("chat-run-avatar", ids[3])).visible());
            // The same author exactly five minutes later starts a new run,
            // but remains under the current day heading.
            assert!(w.find(button("chat-run-avatar", ids[4])).visible());
            assert!(w.try_find(button("chat-day-divider", ids[4])).is_none());
            w.click("direct-search-toggle", cx);
            view.update(cx, |v, cx| {
                v.direct_search_query
                    .update(cx, |input, cx| input.set_value("chronology needle", w, cx));
                cx.notify();
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.click("direct-search-filter", cx);
            w.render_frame(cx);
            assert_eq!(
                view.read(cx).direct_search.as_ref().unwrap().selected,
                Some(ids[0])
            );
            if retained {
                assert_eq!(
                    view.read(cx).virtual_direct.as_ref().unwrap().ids(),
                    vec![ids[0], ids[1], ids[3]]
                );
            }
            assert_day(w, ids[0], "1970-01-02 UTC");
            assert!(w.find(button("chat-message", ids[3])).visible());
            assert!(w.try_find(button("chat-run-avatar", ids[3])).is_none());
            let mut prepend = Message::new(
                Role::Assistant,
                "chronology needle earlier".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap();
            prepend.created_at_ms = DAY + 500;
            let prepended = prepend.id;
            view.update(cx, |v, cx| {
                v.data
                    .conversations
                    .get_mut(&account)
                    .unwrap()
                    .messages
                    .insert(0, prepend);
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(
                view.read(cx).direct_search.as_ref().unwrap().selected,
                Some(ids[0])
            );
            assert!(w.find(button("chat-message", ids[0])).visible());
            assert!(w.try_find(button("chat-day-divider", ids[0])).is_none());
            if retained {
                assert_eq!(
                    view.read(cx).virtual_direct.as_ref().unwrap().ids(),
                    vec![prepended, ids[0], ids[1], ids[3]]
                );
            }
            w.click("direct-search-prev", cx);
            w.render_frame(cx);
            assert_eq!(
                view.read(cx).direct_search.as_ref().unwrap().selected,
                Some(prepended)
            );
            assert_day(w, prepended, "1970-01-02 UTC");
            view.update(cx, |v, cx| {
                v.direct_search_query
                    .update(cx, |input, cx| input.set_value("unknown fixture", w, cx));
                cx.notify();
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert_day(w, ids[5], "Date unavailable");
            assert!(w.find(button("chat-run-avatar", ids[5])).visible());
            assert!(w.find(button("chat-run-avatar", ids[6])).visible());
            assert!(w.try_find(button("chat-day-divider", ids[6])).is_none());
            if retained {
                assert_eq!(
                    view.read(cx).virtual_direct.as_ref().unwrap().ids(),
                    vec![ids[5], ids[6]]
                );
            }
            view.update(cx, |v, cx| {
                v.direct_search_query
                    .update(cx, |input, cx| input.set_value("next day fixture", w, cx));
                cx.notify();
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert_day(w, ids[7], "1970-01-03 UTC");
            w.click("direct-search-toggle", cx);
        })
        .unwrap();
    }
}

/// Native short direct viewport: actual pointer jump, wheel back, filter/empty
/// and exact route-generation guards. No provider or transcript mutation.
#[test]
fn native_short_direct_jump_latest() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_short_direct_jump)
        .unwrap()
        .join()
        .unwrap();
}
fn exercise_short_direct_jump() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("short-jump.json");
    let store = Store::new(path.clone()).lock().unwrap();
    let mut data = Snapshot::default();
    let chat = Account::new("Short jump", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    let empty = Account::new("Empty jump", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    let (chat_id, empty_id) = (chat.id, empty.id);
    data.add_account(chat).unwrap();
    data.add_account(empty).unwrap();
    let mut ids = Vec::new();
    for i in 0..24 {
        let message = Message::new(
            if i % 2 == 0 {
                Role::Assistant
            } else {
                Role::User
            },
            format!(
                "fixture row {i}\n{}",
                "Bounded local message text for scrolling.\n".repeat(4)
            ),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        ids.push(message.id);
        data.append(chat_id, message).unwrap();
    }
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
    cx.update(|cx| Theme::change(ThemeMode::Light, None, cx));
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
    let view = slot.borrow_mut().take().unwrap();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click(button("account", chat_id), cx);
        w.render_frame(cx);
        assert!(view.read(cx).virtual_direct.is_none());
    })
    .unwrap();
    cx.run_until_parked();
    let stale = cx
        .update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.try_find("short-direct-jump-latest").is_none());
            w.scroll(
                "messages",
                gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(1500.))),
                cx,
            );
            w.render_frame(cx);
            let control = w.find("short-direct-jump-latest");
            assert!(control.visible());
            assert_eq!(control.role(), Some(gpui_kit::Role::Button));
            assert_eq!(control.label(), Some("Jump to latest"));
            let transcript = w.find("messages").bounds();
            assert!(
                control.bounds().center().y >= transcript.origin.y
                    && control.bounds().center().y <= transcript.origin.y + transcript.size.height
            );
            let v = view.read(cx);
            assert!(v.direct_search_scroll.max_offset().y > px(120.));
            let presented = v
                .short_direct_jump_pin(chat_id, v.data.messages(chat_id))
                .unwrap();
            w.click("short-direct-jump-latest", cx);
            presented
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let v = view.read(cx);
        assert_eq!(
            v.direct_search_scroll.offset().y,
            -v.direct_search_scroll.max_offset().y
        );
        assert!(
            w.find(button("chat-message", *ids.last().unwrap()))
                .visible()
        );
        assert!(w.try_find("short-direct-jump-latest").is_none());
        assert!(v.composer.read(cx).focus_handle(cx).is_focused(w));
        // Wheel back to the earlier rows through the actual native viewport.
        w.scroll(
            "messages",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(1500.))),
            cx,
        );
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("short-direct-jump-latest").visible());
        w.click("direct-search-toggle", cx);
        view.update(cx, |v, cx| {
            v.direct_search_query
                .update(cx, |input, cx| input.set_value("fixture row", w, cx));
            cx.notify();
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("direct-search-filter", cx);
        assert!(w.try_find("short-direct-jump-latest").is_none());
        view.update(cx, |v, cx| {
            let selected = v.direct_search.as_ref().unwrap().selected;
            assert!(!v.apply_short_direct_jump(&stale, w, cx));
            assert_eq!(v.direct_search.as_ref().unwrap().selected, selected);
        });
        w.click("direct-search-toggle", cx);
        w.click(button("account", empty_id), cx);
        assert!(w.try_find("short-direct-jump-latest").is_none());
        view.update(cx, |v, cx| {
            assert!(!v.apply_short_direct_jump(&stale, w, cx))
        });
        w.click(button("account", chat_id), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.try_find("short-direct-jump-latest").is_none());
        w.scroll(
            "messages",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(1500.))),
            cx,
        );
        w.render_frame(cx);
        assert!(w.find("short-direct-jump-latest").visible());
        view.update(cx, |v, cx| {
            let offset = v.direct_search_scroll.offset();
            assert!(
                !v.apply_short_direct_jump(&stale, w, cx),
                "old same-account epoch must reject"
            );
            assert_eq!(v.direct_search_scroll.offset(), offset);
            assert_eq!(
                v.data
                    .messages(chat_id)
                    .iter()
                    .map(|m| m.id)
                    .collect::<Vec<_>>(),
                ids
            );
        });
    })
    .unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), baseline);
}

/// Actual native Copy footer in the ordinary and retained direct transcript.
#[test]
fn native_direct_copy_exact_row_short_and_retained() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_direct_copy)
        .unwrap()
        .join()
        .unwrap();
}

fn exercise_direct_copy() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("copy-row.json");
    let store = Store::new(path.clone()).lock().unwrap();
    let mut data = Snapshot::default();
    let mut fixtures = Vec::new();
    const EXACT: &str = "  Exact selected answer Ω\n**literal Markdown**  ";
    for (name, count) in [
        ("short", 4),
        ("retained", super::virtual_direct::VIRTUAL_THRESHOLD + 1),
    ] {
        let mut account =
            Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        account.remote_profile = Some(format!("fixture-profile-{name}"));
        account.remote_room = Some(format!("fixture-room-{name}"));
        let id = account.id;
        data.add_account(account).unwrap();
        let adjacent = Message::new(
            Role::User,
            "PRIVATE adjacent prompt".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        let adjacent_id = adjacent.id;
        data.append(id, adjacent).unwrap();
        let mut selected =
            Message::new(Role::Assistant, EXACT.to_owned(), None, Delivery::Accepted).unwrap();
        selected.remote_id = Some(format!("fixture-copy-{name}"));
        selected
            .dot_attachments
            .push(conclave::dot::RemoteAttachment {
                attachment_id: Some(format!("fixture-attachment-{name}")),
                file_id: Some(format!("file_fixture-{name}")),
                name: Some("PRIVATE-attachment.txt".into()),
                mime_type: Some("text/plain".into()),
            });
        let selected_id = selected.id;
        data.append(id, selected).unwrap();
        let unknown = Message::new(
            Role::Assistant,
            "Unresolved text".into(),
            None,
            Delivery::Unknown,
        )
        .unwrap();
        let unknown_id = unknown.id;
        data.append(id, unknown).unwrap();
        let redacted = Message::new(
            Role::Assistant,
            conclave::export::REMOTE_DELETED_NOTICE.into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        let redacted_id = redacted.id;
        data.append(id, redacted).unwrap();
        for i in 4..count {
            data.append(
                id,
                Message::new(
                    Role::Assistant,
                    format!("Filler {i}"),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        }
        fixtures.push((
            id,
            selected_id,
            adjacent_id,
            unknown_id,
            redacted_id,
            count > super::virtual_direct::VIRTUAL_THRESHOLD,
        ));
    }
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
    cx.update(|cx| Theme::change(ThemeMode::Light, None, cx));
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
    let view = slot.borrow_mut().take().unwrap();

    for (account, selected, adjacent, unknown, redacted, retained) in fixtures {
        cx.update_window(handle, |_, w, cx| {
            w.set_view_retention(false);
            w.render_frame(cx);
            w.click(button("account", account), cx);
            w.render_frame(cx);
            assert_eq!(view.read(cx).virtual_direct.is_some(), retained);
            reveal_old_row(&view, account, "PRIVATE adjacent prompt", w, cx);
            let control = w.find(button("direct-copy-message", selected));
            assert!(control.visible());
            assert_eq!(control.role(), Some(gpui_kit::Role::Button));
            assert_eq!(control.label(), Some("Copy message"));
            for excluded in [adjacent, unknown, redacted] {
                assert!(
                    w.try_find(button("direct-copy-message", excluded))
                        .is_none()
                );
            }
            let pin = view.update(cx, |v, cx| {
                let action = v.direct_copy_action(account, cx).unwrap();
                action
                    .pin(
                        v.data
                            .messages(account)
                            .iter()
                            .find(|m| m.id == selected)
                            .unwrap(),
                    )
                    .unwrap()
            });
            // Explicit actual native pointer activation copies literal body
            // only, never neighboring prompt / attachment name / rendered text.
            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("sentinel".into()));
            w.click(button("direct-copy-message", selected), cx);
            assert_eq!(
                cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                Some(EXACT)
            );
            view.update(cx, |v, cx| {
                let original = v.data.clone();
                v.data
                    .conversations
                    .get_mut(&account)
                    .unwrap()
                    .messages
                    .iter_mut()
                    .find(|m| m.id == selected)
                    .unwrap()
                    .text = "Changed same UUID".into();
                assert!(!v.copy_direct_message(&pin, w, cx));
                assert_eq!(
                    cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                    Some(EXACT)
                );
                v.data = original.clone();
                v.data
                    .create_owned_room(
                        "Synthetic ownership change",
                        vec![account],
                        conclave::room::RoomMode::Manual,
                    )
                    .unwrap();
                assert!(!v.copy_direct_message(&pin, w, cx));
                v.data = original;
                assert_eq!(
                    cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                    Some(EXACT)
                );
                cx.notify();
            });
            w.click("workspace", cx);
            view.update(cx, |v, cx| assert!(!v.copy_direct_message(&pin, w, cx)));
            w.click(button("account", account), cx);
            view.update(cx, |v, cx| assert!(!v.copy_direct_message(&pin, w, cx)));
            assert_eq!(
                cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                Some(EXACT)
            );
            assert!(view.read(cx).credentials.is_empty() && view.read(cx).busy.is_empty());
        })
        .unwrap();
    }
    assert_eq!(std::fs::read(&path).unwrap(), baseline);
}

/// A real retained scroller with a fresh exact tombstone. Stable subsequent
/// renders/searches must not rebuild an entire 10k-style projection merely
/// because one row is deleted. Core test covers deterministic 10k counts;
/// this native fixture uses 600 rows to keep actual offscreen paint bounded.
#[test]
fn native_virtual_direct_tombstone_projection_reused_and_redacted() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_tombstone_projection)
        .unwrap()
        .join()
        .unwrap();
}
fn exercise_tombstone_projection() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let mut a = Account::new(
        "Tombstone fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    a.remote_profile = Some("fixture-profile".into());
    a.remote_room = Some("fixture-room".into());
    let id = a.id;
    data.add_account(a.clone()).unwrap();
    let b = Account::new(
        "Other fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    let other = b.id;
    data.add_account(b).unwrap();
    let mut first = None;
    for i in 0..600 {
        let text = if i == 0 {
            "PRIVATE-DELETED-EXACT-FIXTURE".into()
        } else {
            format!("Fixture {i} {}", "x ".repeat(300))
        };
        let mut m = Message::new(Role::Assistant, text, None, Delivery::Accepted).unwrap();
        m.remote_id = Some(format!("fixture-row-{i}"));
        if i == 0 {
            first = Some(m.id);
        }
        data.append(id, m).unwrap();
    }
    let first = first.unwrap();
    store.save(&data).unwrap();
    let baseline = std::fs::read(store.path()).unwrap();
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
                    size: size(px(1440.), px(900.)),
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
    let window = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = slot.borrow_mut().take().unwrap();
    let (before, count) = cx
        .update_window(window, |_, w, cx| {
            w.click(button("account", id), cx);
            w.render_frame(cx);
            reveal_old_row(&view, id, "PRIVATE-DELETED-EXACT-FIXTURE", w, cx);
            assert!(w.find(button("chat-message", first)).visible());
            assert!(w.try_find(button("direct-copy-message", first)).is_some());
            let v = view.read(cx);
            let timeline = v.virtual_direct.as_ref().unwrap();
            (timeline.weak_messages(), timeline.full_projection_builds())
        })
        .unwrap();
    cx.update_window(window, |_, w, cx| {
        view.update(cx, |v, cx| {
            let page =
                conclave::dot::tombstone_page_for_desktop_fixture(&a, "fixture-row-0").unwrap();
            assert_eq!(v.data.merge_dot_page(id, page).unwrap().updated, 1);
            cx.notify();
        });
        w.render_frame(cx);
        let timeline = view.read(cx).virtual_direct.as_ref().unwrap();
        assert_eq!(timeline.full_projection_builds(), count + 1);
        assert_eq!(
            timeline.projected_messages()[0].text,
            conclave::export::REMOTE_DELETED_NOTICE
        );
        assert!(w.find(button("chat-message", first)).visible());
        assert!(w.try_find(button("direct-copy-message", first)).is_none());
        assert!(
            super::current_direct_message_hits(
                &view.read(cx).data,
                id,
                "PRIVATE-DELETED-EXACT-FIXTURE"
            )
            .is_empty()
        );
        assert_eq!(
            super::current_direct_message_hits(&view.read(cx).data, id, "Remote message deleted"),
            vec![first]
        );
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        assert!(
            before.upgrade().is_none(),
            "prior unredacted render projection retained"
        );
        let stable = view
            .read(cx)
            .virtual_direct
            .as_ref()
            .unwrap()
            .weak_messages();
        for _ in 0..3 {
            view.update(cx, |_, cx| cx.notify());
            w.render_frame(cx);
            let timeline = view.read(cx).virtual_direct.as_ref().unwrap();
            assert_eq!(timeline.full_projection_builds(), count + 1);
            assert!(std::sync::Weak::ptr_eq(&stable, &timeline.weak_messages()));
        }
        w.click("direct-search-toggle", cx);
        view.update(cx, |v, cx| {
            v.direct_search_query
                .update(cx, |i, cx| i.set_value("Remote message deleted", w, cx));
        });
        w.render_frame(cx);
        let timeline = view.read(cx).virtual_direct.as_ref().unwrap();
        assert_eq!(timeline.full_projection_builds(), count + 1);
        assert_eq!(
            timeline.search_hits("Remote message deleted"),
            Some(&[first][..])
        );
        assert!(std::sync::Weak::ptr_eq(&stable, &timeline.weak_messages()));
        view.update(cx, |v, cx| {
            // Exact other visible source text change must rebuild once,
            // while the deleted row still stays redacted.
            v.data.conversations.get_mut(&id).unwrap().messages[1]
                .text
                .push_str(" changed");
            cx.notify();
        });
        w.render_frame(cx);
        let timeline = view.read(cx).virtual_direct.as_ref().unwrap();
        assert_eq!(timeline.full_projection_builds(), count + 2);
        assert_eq!(
            timeline.projected_messages()[0].text,
            conclave::export::REMOTE_DELETED_NOTICE
        );
        assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
        w.click(button("account", other), cx);
        w.render_frame(cx);
        assert!(view.read(cx).virtual_direct.is_none());
        assert!(w.try_find(button("chat-message", first)).is_none());
        assert!(view.read(cx).credentials.is_empty() && view.read(cx).busy.is_empty());
    })
    .unwrap();
}

/// Real stock eager/virtual scrollers around the exact threshold. The older
/// page is a verified synthetic local merge, never a provider request.
#[test]
fn native_direct_eager_to_virtual_preserves_older_page_reading_anchor() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_direct_eager_anchor)
        .unwrap()
        .join()
        .unwrap();
}

fn exercise_direct_eager_anchor() {
    use conclave::dot_history_older::OlderHistoryScope;
    use serde_json::json;

    fn merge_older(v: &mut View, account: &Account, cx: &mut gpui_kit::Context<View>) {
        // Install a synthetic credential only for the pure parser/merge proof
        // after navigation, and never start the real observer or adapter.
        v.credentials
            .set(account.id, "synthetic-older-local-only".into())
            .unwrap();
        let (scope, _) = OlderHistoryScope::capture(&v.data, &v.credentials, account.id).unwrap();
        let rows: Vec<_> = (0..32)
            .map(|i| {
                json!({
                    "id":format!("older-{i}"),
                    "room_id":"direct-anchor-room",
                    "account_user_id":"fixture-dot-member",
                    "created_at":format!("2026-01-01T23:59:59.{:03}Z",i+1),
                    "content":{"text":format!("Older local fixture {i}")}
                })
            })
            .collect();
        let page = conclave::dot::verified_older_page_for_desktop_fixture(
            scope,
            &json!({"items":rows,"has_more":false}),
        )
        .unwrap();
        let mut next = v.data.clone();
        let (report, progress) = page
            .merge_direct_with_progress(&mut next, &v.credentials)
            .unwrap();
        assert_eq!(report.merged.added, 32);
        assert_eq!(next.messages(account.id).len(), 282);
        v.data = next;
        v.older_history_progress = Some(progress);
        cx.notify();
    }

    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("anchor.json")).lock().unwrap();
    let mut data = Snapshot::default();
    let mut account = Account::new(
        "Anchor fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    account.remote_profile = Some("direct-anchor-profile".into());
    account.remote_room = Some("direct-anchor-room".into());
    let other = Account::new(
        "Other fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    let oid = other.id;
    let aid = account.id;
    data.add_account(account.clone()).unwrap();
    data.add_account(other).unwrap();
    for i in 0..250 {
        let text = format!(
            "Reading fixture row {i}\n{}",
            "variable-height reading line\n".repeat(4 + i % 7)
        );
        let row = conclave::dot::verified_message_for_desktop_fixture(
            &account,
            &json!({
                "id":format!("retained-{i}"),
                "room_id":"direct-anchor-room",
                "account_user_id":"fixture-dot-member",
                "created_at":format!("2026-01-02T00:00:00.{:03}Z",i+1),
                "content":{"text":if i == 200 {format!("{text} unique-threshold-find")} else {text}}
            }),
        )
        .unwrap();
        data.append(aid, row).unwrap();
    }
    let original_rows = data.messages(aid).to_vec();
    let find_target = original_rows[200].id;
    store.save(&data).unwrap();
    let baseline = std::fs::read(store.path()).unwrap();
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
    let view = slot.borrow_mut().take().unwrap();

    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click(button("account", aid), cx);
        assert!(view.read(cx).virtual_direct.is_none());
        // Exactly positioned eager row in the real rendered list.
        view.update(cx, |v, cx| {
            v.direct_search_scroll.scroll_to_top_of_item(120);
            cx.notify();
        });
        w.render_frame(cx);
        view.update(cx, |v, cx| {
            let p = v.direct_search_scroll.offset();
            v.direct_search_scroll
                .set_offset(gpui_kit::point(p.x, p.y - px(19.)));
            cx.notify();
        });
        w.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();

    let (anchor, offset) = cx
        .update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let v = view.read(cx);
            assert_eq!(v.direct_search_scroll.children_count(), 250);
            let (index, distance) = v.direct_search_scroll.logical_scroll_top();
            assert_eq!(index, 120);
            assert!(distance < px(0.));
            let anchor = original_rows[index].id;
            assert!(w.find(button("chat-message", anchor)).visible());
            let offset = -distance;
            view.update(cx, |v, cx| merge_older(v, &account, cx));
            (anchor, offset)
        })
        .unwrap();
    cx.run_until_parked();

    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let v = view.read(cx);
        let timeline = v.virtual_direct.as_ref().unwrap();
        let position = timeline.state().read(cx).logical_scroll_top();
        assert_eq!(timeline.ids()[position.item_ix], anchor);
        assert_eq!(position.offset_in_item, offset);
        assert!(w.find(button("chat-message", anchor)).visible());
        assert!(
            w.try_find(button("chat-message", v.data.messages(aid)[0].id))
                .is_none()
        );
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
        // Fresh navigation must not reuse an old reading anchor. Remove
        // synthetic credential before navigating to avoid any real watcher.
        view.update(cx, |v, _| v.credentials.remove(aid));
        w.click(button("account", oid), cx);
        w.click(button("account", aid), cx);
        w.render_frame(cx);
        let timeline = view.read(cx).virtual_direct.as_ref().unwrap();
        assert!(timeline.state().read(cx).is_following_tail());
        assert!(
            w.find(button(
                "chat-message",
                view.read(cx).data.messages(aid).last().unwrap().id
            ))
            .visible()
        );
    })
    .unwrap();

    // Reset only the synthetic in-memory fixture while viewing another
    // account. A real Find action and a prepend in the same event turn
    // must prioritize the requested target over the old reading anchor.
    cx.update_window(handle, |_, w, cx| {
        w.click(button("account", oid), cx);
        view.update(cx, |v, cx| {
            v.data.conversations.get_mut(&aid).unwrap().messages = original_rows.clone();
            cx.notify();
        });
        w.click(button("account", aid), cx);
        w.render_frame(cx);
        assert!(view.read(cx).virtual_direct.is_none());
        view.update(cx, |v, cx| {
            v.direct_search_scroll.scroll_to_top_of_item(120);
            cx.notify();
        });
        w.render_frame(cx);
        w.click("direct-search-toggle", cx);
        view.update(cx, |v, cx| {
            v.direct_search_query.update(cx, |input, cx| {
                input.set_value("unique-threshold-find", w, cx)
            });
            v.direct_search_changed(cx);
            assert_eq!(
                v.direct_search.as_ref().unwrap().selected,
                Some(find_target)
            );
            merge_older(v, &account, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let v = view.read(cx);
        let timeline = v.virtual_direct.as_ref().unwrap();
        let position = timeline.state().read(cx).logical_scroll_top();
        assert_eq!(timeline.ids()[position.item_ix], find_target);
        assert!(w.find(button("chat-message", find_target)).visible());
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
        assert!(v.busy.is_empty() && v.dot_watch.is_none() && v.dot_live.is_none());
        view.update(cx, |v, _| v.credentials.remove(aid));
    })
    .unwrap();
}

#[test]
fn native_virtual_direct_settings_roundtrip_retains_reading_anchor() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_direct_settings_anchor)
        .unwrap()
        .join()
        .unwrap();
}

fn exercise_direct_settings_anchor() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("settings-anchor.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let account = Account::new(
        "Settings anchor fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    let aid = account.id;
    data.add_account(account).unwrap();
    let other = Account::new(
        "Other anchor fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    let oid = other.id;
    data.add_account(other).unwrap();
    for i in 0..300 {
        let message = Message::new(
            Role::Assistant,
            format!(
                "Settings anchor row {i}\n{}",
                "Reading line\n".repeat(4 + i % 8)
            ),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        data.append(aid, message).unwrap();
    }
    let anchor = data.messages(aid)[120].id;
    let appended = Message::new(
        Role::Assistant,
        "Message appended locally while Settings is visible".into(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    let appended_id = appended.id;
    store.save(&data).unwrap();
    let baseline = std::fs::read(store.path()).unwrap();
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
    let view = slot.borrow_mut().take().unwrap();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click(button("account", aid), cx);
        view.update(cx, |v, cx| {
            v.virtual_direct
                .as_ref()
                .unwrap()
                .state()
                .update(cx, |state, cx| {
                    state.scroll_to_offset(
                        gpui_kit::ListOffset {
                            item_ix: 120,
                            offset_in_item: px(19.),
                        },
                        cx,
                    );
                });
            cx.notify();
        });
        w.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let timeline = view.read(cx).virtual_direct.as_ref().unwrap();
        let position = timeline.state().read(cx).logical_scroll_top();
        assert_eq!(timeline.ids()[position.item_ix], anchor);
        assert_eq!(position.offset_in_item, px(19.));
        assert!(w.find(button("chat-message", anchor)).visible());
        w.click("app-settings-open", cx);
        w.render_frame(cx);
        assert!(view.read(cx).app_settings_open);
        assert!(view.read(cx).selection == Selection::Account(aid));
        assert!(w.try_find(button("chat-message", anchor)).is_none());
        view.update(cx, |v, cx| {
            v.data.append(aid, appended).unwrap();
            cx.notify();
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("app-settings-back", cx);
        w.render_frame(cx);
        let v = view.read(cx);
        assert!(!v.app_settings_open);
        let timeline = v.virtual_direct.as_ref().unwrap();
        let position = timeline.state().read(cx).logical_scroll_top();
        assert_eq!(
            timeline.ids()[position.item_ix],
            anchor,
            "Settings roundtrip reading UUID"
        );
        assert_eq!(position.offset_in_item, px(19.));
        assert_eq!(timeline.ids().last().copied(), Some(appended_id));
        assert!(w.find(button("chat-message", anchor)).visible());
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
        assert!(v.busy.is_empty() && v.dot_watch.is_none() && v.dot_live.is_none());
        // A credential generation change while Settings owns the center
        // invalidates the hidden viewport. This synthetic token is removed
        // before returning to chat; no adapter or watcher is invoked.
        w.click("app-settings-open", cx);
        w.render_frame(cx);
        assert!(view.read(cx).virtual_direct.is_some());
        view.update(cx, |v, cx| {
            v.credentials
                .set(aid, "synthetic-settings-only".into())
                .unwrap();
            cx.notify();
        });
        w.render_frame(cx);
        assert!(view.read(cx).virtual_direct.is_none());
        view.update(cx, |v, cx| {
            v.credentials.remove(aid);
            cx.notify();
        });
        w.click("app-settings-back", cx);
        w.render_frame(cx);
        let timeline = view.read(cx).virtual_direct.as_ref().unwrap();
        let position = timeline.state().read(cx).logical_scroll_top();
        assert_eq!(position.item_ix, 0);
        assert_eq!(position.offset_in_item, px(0.));

        // A fresh navigation is not a return from Settings and opens the
        // latest row even after another real positive intra-row scroll.
        view.update(cx, |v, cx| {
            v.virtual_direct
                .as_ref()
                .unwrap()
                .state()
                .update(cx, |state, cx| {
                    state.scroll_to_offset(
                        gpui_kit::ListOffset {
                            item_ix: 120,
                            offset_in_item: px(19.),
                        },
                        cx,
                    );
                });
            cx.notify();
        });
        w.render_frame(cx);
        w.click("app-settings-open", cx);
        w.render_frame(cx);
        w.click(button("account", oid), cx);
        w.click(button("account", aid), cx);
        w.render_frame(cx);
        let timeline = view.read(cx).virtual_direct.as_ref().unwrap();
        assert!(timeline.state().read(cx).is_following_tail());
        let v = view.read(cx);
        assert!(
            w.find(button(
                "chat-message",
                v.data.messages(aid).last().unwrap().id
            ))
            .visible()
        );
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
        assert!(v.busy.is_empty() && v.dot_watch.is_none() && v.dot_live.is_none());
    })
    .unwrap();
}

/// Recorded message clocks are exact presentation, never inferred from the
/// machine, role, deleted body, or surrounding messages.
#[test]
fn native_direct_recorded_clock_eager_virtual_and_exact_anchor() {
    for retained in [false, true] {
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(move || exercise_recorded_clock(retained))
            .unwrap()
            .join()
            .unwrap();
    }
}
fn exercise_recorded_clock(retained: bool) {
    use gpui_kit::base::test_support::texts;
    const DAY: u64 = 86_400_000;
    const MINUTE: u64 = 60_000;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let store = Store::new(path.clone()).lock().unwrap();
    let mut data = Snapshot::default();
    let mut account = Account::new(
        "Recorded clock fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    account.remote_profile = Some("clock-profile".into());
    account.remote_room = Some("clock-room".into());
    let aid = account.id;
    data.add_account(account.clone()).unwrap();
    if retained {
        for n in 0..600 {
            let mut row = Message::new(
                Role::User,
                format!("Earlier cached row {n}"),
                None,
                Delivery::Accepted,
            )
            .unwrap();
            row.created_at_ms = DAY + n;
            data.append(aid, row).unwrap();
        }
    }
    let mut append = |role, body: &str, stamp, remote: Option<&str>| {
        let mut row = Message::new(role, body.into(), None, Delivery::Accepted).unwrap();
        row.created_at_ms = stamp;
        row.remote_id = remote.map(str::to_owned);
        data.append(aid, row).unwrap()
    };
    let user = append(
        Role::User,
        "Recorded local user message",
        DAY + 9 * 60 * MINUTE + 41 * MINUTE + 59_999,
        None,
    );
    let assistant = append(
        Role::Assistant,
        "Recorded assistant message",
        2 * DAY - 1,
        None,
    );
    let absent = append(Role::Assistant, "Missing remote timestamp", 0, None);
    let invalid = append(Role::Assistant, "Invalid remote timestamp", u64::MAX, None);
    let system = append(
        Role::System,
        "Local system notice",
        DAY + 10 * 60 * MINUTE,
        None,
    );
    let deleted = append(
        Role::Assistant,
        "Remote deleted clock fixture",
        DAY + 12 * 60 * MINUTE + 34 * MINUTE,
        Some("clock-deleted"),
    );
    let anchor = append(
        Role::User,
        "Clock reading anchor",
        DAY + 12 * 60 * MINUTE + 35 * MINUTE,
        None,
    );
    if retained {
        for n in 0..20 {
            append(
                Role::User,
                &format!("Following cached row {n}"),
                DAY + 13 * 60 * MINUTE + n,
                None,
            );
        }
    }
    let original = data.clone();
    store.save(&data).unwrap();
    let baseline = std::fs::read(&path).unwrap();
    let slot = Rc::new(RefCell::new(None::<Entity<View>>));
    let capture = slot.clone();
    let mut app = gpui_kit::HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(gpui_kit::assets::Assets),
        gpui_kit::platform::current_headless_renderer,
    );
    app.update(gpui_kit::init);
    let opening = app.update(move |cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Default::default(),
                    size: size(
                        px(if retained { 1024. } else { 1440. }),
                        px(if retained { 768. } else { 900. }),
                    ),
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
    let view = slot.borrow_mut().take().unwrap();
    let assert_clock = |id: Id, clock: &str, w: &gpui_kit::Window| {
        let node = button("direct-recorded-clock", id);
        let painted = w.find(node.clone());
        assert!(painted.visible() && painted.focused().is_none());
        assert!(
            texts(w).iter().any(|text| text.visible()
                && text.text() == clock
                && text.path().contains(&node.clone().into())),
            "{id}: {clock}"
        );
    };
    app.update_window(window, |_, w, cx| {
        view.update(cx, |v, cx| {
            v.navigate_inner_with_mode(
                Selection::Account(aid),
                false,
                super::NavigationMode::LocalHistory,
                w,
                cx,
            );
            v.dot_pane = super::DotPane::Chat;
            v.inspector = false;
            cx.notify();
        });
        w.set_view_retention(false);
        w.render_frame(cx);
        reveal_old_row(&view, aid, "Recorded local user message", w, cx);
        assert_eq!(view.read(cx).virtual_direct.is_some(), retained);
        assert_clock(user, "09:41 UTC", w);
        reveal_old_row(&view, aid, "Recorded assistant message", w, cx);
        assert_clock(assistant, "23:59 UTC", w);
        for (id, query) in [
            (absent, "Missing remote timestamp"),
            (invalid, "Invalid remote timestamp"),
            (system, "Local system notice"),
        ] {
            reveal_old_row(&view, aid, query, w, cx);
            assert!(w.find(button("chat-message", id)).visible());
            assert!(w.try_find(button("direct-recorded-clock", id)).is_none());
        }
        reveal_old_row(&view, aid, "Remote deleted clock fixture", w, cx);
        assert_clock(deleted, "12:34 UTC", w);
        assert!(
            super::direct_message_hits(view.read(cx).data.messages(aid), "09:41 UTC").is_empty()
        );
    })
    .unwrap();
    app.run_until_parked();
    app.update_window(window, |_, w, cx| {
        if retained {
            view.update(cx, |v, cx| {
                let t = v.virtual_direct.as_ref().unwrap();
                let index = t.ids().iter().position(|id| *id == anchor).unwrap();
                t.state().update(cx, |state, cx| {
                    state.scroll_to_offset(
                        gpui_kit::ListOffset {
                            item_ix: index,
                            offset_in_item: px(8.),
                        },
                        cx,
                    )
                });
                cx.notify();
            });
            w.render_frame(cx);
        }
        let before = if retained {
            let t = view.read(cx).virtual_direct.as_ref().unwrap();
            let offset = t.state().read(cx).logical_scroll_top();
            Some((
                t.ids()[offset.item_ix],
                offset.offset_in_item,
                t.layout_revision(),
            ))
        } else {
            None
        };
        if let Some((id, _, _)) = before {
            assert_eq!(id, anchor);
        }
        // Same UUID, new exact recorded time (minute boundary). Row equality
        // must remeasure the changed footer without losing another row anchor.
        view.update(cx, |v, cx| {
            let row = v
                .data
                .conversations
                .get_mut(&aid)
                .unwrap()
                .messages
                .iter_mut()
                .find(|m| m.id == user)
                .unwrap();
            row.created_at_ms = DAY + 9 * 60 * MINUTE + 42 * MINUTE;
            cx.notify();
        });
        w.render_frame(cx);
        if let Some((anchor, offset, revision)) = before {
            let t = view.read(cx).virtual_direct.as_ref().unwrap();
            let now = t.state().read(cx).logical_scroll_top();
            assert_eq!((t.ids()[now.item_ix], now.offset_in_item), (anchor, offset));
            assert_ne!(t.layout_revision(), revision);
        }
        reveal_old_row(&view, aid, "Recorded local user message", w, cx);
        assert_clock(user, "09:42 UTC", w);
        // Remote deletion retains only recorded timing metadata in the
        // redacted Direct row, not the removed literal body.
        view.update(cx, |v, cx| {
            v.data
                .merge_dot_page(
                    aid,
                    conclave::dot::tombstone_page_for_desktop_fixture(&account, "clock-deleted")
                        .unwrap(),
                )
                .unwrap();
            cx.notify();
        });
        reveal_old_row(&view, aid, conclave::export::REMOTE_DELETED_NOTICE, w, cx);
        assert_clock(deleted, "12:34 UTC", w);
        assert!(
            !texts(w)
                .iter()
                .any(|t| t.visible() && t.text().contains("Remote deleted clock fixture"))
        );
    })
    .unwrap();
    app.run_until_parked();
    app.update_window(window, |_, w, cx| {
        // Original group component has no per-row clock. The retained private
        // row remains local and visible, but this Direct-only affordance is absent.
        view.update(cx, |v, cx| {
            v.data = original.clone();
            v.data
                .conversations
                .get_mut(&aid)
                .unwrap()
                .messages
                .retain(|m| m.id == user || m.id == assistant);
            let group = v
                .data
                .create_owned_room("Group fixture", vec![aid], conclave::RoomMode::Manual)
                .unwrap();
            v.navigate_inner_with_mode(
                Selection::Room(group),
                false,
                super::NavigationMode::LocalHistory,
                w,
                cx,
            );
            v.room_history_limits.insert(aid, 20);
            v.set_group_watch(None);
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.find(button("group-retained-row", user)).visible());
        assert!(w.try_find(button("direct-recorded-clock", user)).is_none());
        assert!(
            w.try_find(button("direct-recorded-clock", assistant))
                .is_none()
        );
        let v = view.read(cx);
        assert!(
            v.credentials.is_empty()
                && v.busy.is_empty()
                && v.dot_watch.is_none()
                && v.dot_live.is_none()
                && v.group_watch.is_none()
        );
    })
    .unwrap();
    assert_eq!(std::fs::read(path).unwrap(), baseline);
}
