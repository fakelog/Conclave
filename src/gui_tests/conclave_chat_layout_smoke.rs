//! Actual native responsive conversation fixture, no credentials or network.
//! Screenshot native WGPU frames at standard logical window sizes and keep
//! both device-pixel originals and normal-size viewing copies.
use super::{DotPane, Selection, View};
use conclave::{
    Account, Delivery, Id, Message, Provider, Role, Snapshot, Store,
    dot_celsius::{CelsiusEvent, CelsiusObservation},
    room::RoomMode,
    room_async_projection::RoomProjection,
};
use gpui_kit::{
    AppContext as _, Bounds, Entity, SharedString, WindowBounds, WindowOptions,
    component::{Theme, ThemeMode},
    px, size,
    test::TestWindowExt,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[test]
fn native_responsive_chat_layout() {
    std::thread::Builder::new()
        .name("conclave-layout-fixture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            for mode in [ThemeMode::Light, ThemeMode::Dark] {
                for (w, h) in [(1440, 900), (1024, 768)] {
                    exercise(w, h, mode);
                }
            }
        })
        .unwrap()
        .join()
        .unwrap();
}
fn account(name: &str, suffix: &str) -> Account {
    let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    a.remote_profile = Some(format!("fixture-dot-{suffix}"));
    a.remote_room = Some(format!("fixture-room-{suffix}"));
    a
}
fn button(prefix: &str, id: Id) -> SharedString {
    SharedString::from(format!("{prefix}-{id}"))
}
fn message(role: Role, text: &str, remote: &str) -> Message {
    let mut m = Message::new(role, text.into(), None, Delivery::Accepted).unwrap();
    m.remote_id = Some(remote.into());
    m
}
fn save_screenshot(
    cx: &mut gpui_kit::HeadlessAppContext,
    handle: gpui_kit::AnyWindowHandle,
    kind: &str,
    w: u32,
    h: u32,
) {
    let output = cx
        .capture_screenshot(handle)
        .expect("actual native WGPU frame");
    assert!(output.pixels().any(|p| p.0 != output.get_pixel(0, 0).0));
    if let Some(dir) = std::env::var_os("CONCLAVE_CHAT_LAYOUT_SCREENSHOTS") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let stem = format!("{kind}-{w}x{h}");
        output.save(dir.join(format!("{stem}-native.png"))).unwrap();
        // Logical-resolution viewing copy of this exact rendered frame.
        image::imageops::resize(&output, w, h, image::imageops::FilterType::Lanczos3)
            .save(dir.join(format!("{stem}.png")))
            .unwrap();
    }
    println!(
        "Rendered {kind} {w}x{h} logical / {:?} physical",
        output.dimensions()
    );
}
fn exercise(w: u32, h: u32, mode: ThemeMode) {
    use conclave::local_settings::AppearancePreference;
    let assert_hitbox = |window: &gpui_kit::Window, id: &'static str, logical: f32| {
        let control = window.find(id);
        assert!(control.visible(), "hidden compact icon control {id}");
        let bounds = control.bounds();
        assert_eq!(
            bounds.size,
            size(px(logical), px(logical)),
            "hit target changed for {id}"
        );
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let store = Store::new(path.clone()).lock().unwrap();
    let mut data = Snapshot::default();
    data.local_settings.appearance = if mode.is_dark() {
        AppearancePreference::Dark
    } else {
        AppearancePreference::Light
    };
    let direct = account("Engineering assistant", "direct");
    let research = account("Research", "research");
    let builder = account("Builder", "builder");
    let (aid, rid, bid) = (direct.id, research.id, builder.id);
    data.add_account(direct).unwrap();
    data.add_account(research.clone()).unwrap();
    data.add_account(builder.clone()).unwrap();
    let u = message(
        Role::User,
        "Can you outline a reliable rollout for the Linux agents?",
        "direct-user-1",
    );
    let first_user = u.id;
    data.append(aid, u).unwrap();
    let r = message(
        Role::Assistant,
        "Start with a small, monitored group.\n\n1. Validate agent inventory.\n2. Publish a canary release.\n3. Review health before expanding.",
        "direct-answer-1",
    );
    let first_assistant = r.id;
    data.append(aid, r).unwrap();
    data.append(
        aid,
        message(
            Role::User,
            "Keep the rollout reversible, and make the status visible.",
            "direct-user-2",
        ),
    )
    .unwrap();
    data.append(aid,message(Role::Assistant,"Agreed. The dashboard should clearly show what was deployed, what was verified, and what is still pending.","direct-answer-2")).unwrap();
    let mut old = message(
        Role::Assistant,
        "Retained private conversation: an old local research note.",
        "old-private",
    );
    old.created_at_ms = 1;
    let old_id = old.id;
    data.append(rid, old).unwrap();
    let owner = data
        .create_owned_room("Release planning", vec![rid, bid], RoomMode::Manual)
        .unwrap();
    data.rooms[0].messages.push(
        Message::new(
            Role::User,
            "Prepare a concise release checklist for the next milestone.".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap(),
    );
    for (a, text, remote) in [
        (
            &research,
            "The requirements are documented. We should verify the update inventory, package integrity and rollback path.",
            "group-research",
        ),
        (
            &builder,
            "The implementation can be split into independent work items, with each result reviewed before release.",
            "group-builder",
        ),
    ] {
        let joined = data.rooms[0].member_epoch(a.id).unwrap().joined_at_ms;
        let pin = RoomProjection::capture(&data, a.id, owner, joined).unwrap();
        let mut m = message(Role::Assistant, text, remote);
        m.created_at_ms = joined + 1;
        let obs = CelsiusObservation {
            account: a.id,
            profile: a.remote_profile.clone().unwrap(),
            room: a.remote_room.clone().unwrap(),
            event: CelsiusEvent::Message {
                message: Box::new(m),
                update: false,
            },
        };
        assert_eq!(pin.merge_celsius(&mut data, obs).unwrap().group.added, 1);
    }
    let group_first = data.rooms[0].messages[0].id;
    let group_reply = data.rooms[0].messages[1].id;
    store.save(&data).unwrap();
    let baseline = std::fs::read(&path).unwrap();
    let view_cell = Rc::new(RefCell::new(None::<Entity<View>>));
    let capture = view_cell.clone();
    let mut cx = gpui_kit::HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(gpui_kit::assets::Assets),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(gpui_kit::init);
    cx.update(|cx| Theme::change(mode, None, cx));
    let opening = cx.update(move |cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Default::default(),
                    size: size(px(w as f32), px(h as f32)),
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
    let view = view_cell.borrow_mut().take().unwrap();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(button("account", aid), cx);
        crate::open_inspector_section(window, "dot-pane-Chat", cx);
        assert!(view.read(cx).selection == Selection::Account(aid));
        assert!(view.read(cx).dot_pane == DotPane::Chat);
        assert_eq!(Theme::global(cx).is_dark(),mode.is_dark());
        // Stock glyph size is independent from the real clickable frame.
        for id in ["sidebar-collapse","command-palette","add","sidebar-prompts-open"] {
            assert_hitbox(window,id,34.);
        }
        assert_eq!(window.find("app-settings-open").bounds().size.height,px(36.));
        window.click("sidebar-collapse",cx);
        window.render_frame(cx);
        assert!(view.read(cx).sidebar_collapsed);
        assert_hitbox(window,"workspace",44.);
        for id in ["sidebar-expand","command-palette","add","sidebar-prompts-open","app-settings-open"] {
            assert_hitbox(window,id,34.);
        }
        window.click("sidebar-expand",cx);
        window.render_frame(cx);
        assert!(!view.read(cx).sidebar_collapsed);
        assert!(view.read(cx).selection==Selection::Account(aid));
        for id in ["refresh-room","direct-search-toggle","dot-chat-connect","toggle-inspector"] {
            assert_hitbox(window,id,32.);
        }
        let header = window.find("conversation-header").bounds();
        let composer = window.find("conversation-composer").bounds();
        assert_eq!(header.size.height, px(52.));
        assert!(composer.origin.y > header.origin.y + header.size.height);
        let identity=window.find("conversation-identity-pill").bounds();
        let outbox=window.find("chat-outbox-panel").bounds();
        let frame=window.find("conversation-composer-frame").bounds();
        assert!(identity.origin.y >= header.origin.y && identity.origin.y+identity.size.height <= header.origin.y+header.size.height);
        if w >= 1440 { assert!((identity.origin.x+identity.size.width/2.-(header.origin.x+header.size.width/2.)).abs() < px(12.)); }
        assert!(outbox.origin.y+outbox.size.height <= composer.origin.y);
        for tool in ["chat-attach-image","workbench-prompts","workbench-context","send"] {
            assert_hitbox(window,tool,32.);
            let bounds=window.find(tool).bounds();
            assert!(bounds.origin.x>=frame.origin.x && bounds.origin.x+bounds.size.width<=frame.origin.x+frame.size.width);
            assert!(bounds.origin.y>=frame.origin.y && bounds.origin.y+bounds.size.height<=frame.origin.y+frame.size.height);
        }
        let export=window.find("workbench-export").bounds();
        assert!(export.origin.x >= identity.origin.x + identity.size.width);
        println!("Direct layout {w}x{h} header={header:?} identity={identity:?} outbox={outbox:?} composer-frame={frame:?}");
        let user = window.find(button("chat-message", first_user)).bounds();
        let assistant = window
            .find(button("chat-message", first_assistant))
            .bounds();
        assert!(
            user.origin.x > assistant.origin.x,
            "user right and assistant left at {w}: {user:?} {assistant:?}"
        );
        assert!(
            user.size.width < header.size.width * 0.78
                && assistant.size.width < header.size.width * 0.87,
            "readable width at {w}: {user:?} {assistant:?}"
        );
        assert!(window.find("chat-attach-image").visible());
        assert!(window.find("send").visible());
        view.update(cx, |v, cx| {
            v.composer.update(cx, |i, cx| {
                i.set_value("Draft: summarize the validation steps.", window, cx)
            });
            cx.notify();
        });
        window.render_frame(cx);
        assert!(view.read(cx).credentials.is_empty());
        assert!(view.read(cx).busy.is_empty());
    })
    .unwrap();
    cx.run_until_parked();
    save_screenshot(
        &mut cx,
        handle,
        if mode.is_dark() {
            "direct-dark"
        } else {
            "direct"
        },
        w,
        h,
    );
    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |v, cx| {
            v.composer.update(cx, |i, cx| i.set_value("", window, cx));
            cx.notify();
        });
        window.render_frame(cx);
        window.click(button("room", owner), cx);
        assert!(view.read(cx).selection == Selection::Room(owner));
        assert!(
            window
                .try_find(button("group-retained-row", old_id))
                .is_none()
        );
        // Group conversations now open at the latest public rows. At the
        // compact viewport the collapsed retained section can be above the
        // visible area; deliberately scroll upward to inspect it locally.
        // A clipped element may intersect the viewport but its pointer
        // center is outside. Reach the actual click target, not just any
        // visible fragment of the older retained section.
        let reveal = |window: &mut gpui_kit::Window,
                      cx: &mut gpui_kit::App,
                      target: SharedString,
                      delta: f32| {
            for _ in 0..8 {
                window.render_frame(cx);
                if let Some(control) = window
                    .try_find(target.clone())
                    .filter(|control| control.visible())
                {
                    let area = window.find("messages").bounds();
                    let center = control.bounds().center();
                    if center.y > area.origin.y && center.y < area.origin.y + area.size.height {
                        return;
                    }
                }
                window.scroll(
                    "messages",
                    gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(delta))),
                    cx,
                );
            }
            window.render_frame(cx);
            let area = window.find("messages").bounds();
            let control = window.find(target);
            assert!(control.visible());
            let center = control.bounds().center();
            assert!(
                center.y > area.origin.y && center.y < area.origin.y + area.size.height,
                "retained target center clipped: {center:?}, {area:?}"
            );
        };
        let expand = button("expand-group-history", rid);
        reveal(window, cx, expand.clone(), 180.);
        window.click(expand, cx);
        assert_eq!(
            view.read(cx).room_history_limits.get(&rid),
            Some(&20),
            "actual Expand click not delivered"
        );
        assert!(
            !view.read(cx).group_eager_follow,
            "explicit retained-history reading must pause follow"
        );
        window.render_frame(cx);
        let retained = button("group-retained-row", old_id);
        reveal(window, cx, retained.clone(), -120.);
        assert!(window.find(retained).visible());
        let collapse = button("collapse-group-history", rid);
        reveal(window, cx, collapse.clone(), 180.);
        window.click(collapse, cx);
        assert!(
            !view.read(cx).room_history_limits.contains_key(&rid),
            "actual Collapse click not delivered"
        );
        window.render_frame(cx);
        assert!(
            window
                .try_find(button("group-retained-row", old_id))
                .is_none()
        );
        assert!(window.find(button("chat-message", group_first)).visible());
        assert!(window.find(button("chat-message", group_reply)).visible());
        assert!(window.find(button("group-recipient", rid)).visible());
        assert!(window.find("group-recipient-all").visible());
        window.click(button("group-recipient", rid), cx);
        view.update(cx, |v, cx| {
            v.composer.update(cx, |i, cx| {
                i.set_value("Draft: review the checklist.", window, cx)
            });
            cx.notify();
        });
        window.render_frame(cx);
        assert!(window.find("send").visible());
        for id in [
            "group-members-workbench",
            "toggle-inspector",
            "workbench-prompts",
            "send",
        ] {
            assert_hitbox(window, id, 32.);
        }
        let frame = window.find("conversation-composer-frame").bounds();
        let recipients = window.find("group-recipient-clear").bounds();
        assert!(recipients.origin.y + recipients.size.height <= frame.origin.y);
        assert!(window.try_find("chat-outbox-panel").is_none());
        assert!(window.find("group-recipient-clear").visible());
        println!("Group layout {w}x{h} frame={frame:?}, recipients={recipients:?}");
        assert!(view.read(cx).data.rooms[0].queue.is_empty());
        assert!(view.read(cx).credentials.is_empty());
        assert!(view.read(cx).busy.is_empty());
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
    })
    .unwrap();
    cx.run_until_parked();
    save_screenshot(
        &mut cx,
        handle,
        if mode.is_dark() {
            "group-dark"
        } else {
            "group"
        },
        w,
        h,
    );
}
