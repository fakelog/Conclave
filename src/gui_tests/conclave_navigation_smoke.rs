// Synthetic UI regression: all operations are local click dispatch or draft edits.
use super::{DotPane, Selection, View};
use conclave::{Account, Provider, Snapshot, Store};
use gpui_kit::{
    AppContext as _, Bounds, Entity, Focusable as _, SharedString, WindowBounds, WindowOptions,
    component::{Theme, ThemeMode},
    point, px, size,
    test::TestWindowExt,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[test]
fn native_dot_navigation_offscreen_window() {
    std::thread::Builder::new()
        .name("conclave-navigation-fixture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_navigation)
        .expect("navigation test thread")
        .join()
        .expect("navigation fixture completed");
}

fn exercise_navigation() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let mut ids = Vec::new();
    for suffix in ["first", "second"] {
        let a = Account::new(suffix, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        let id = a.id;
        ids.push(id);
        data.add_account(a).unwrap();
        let profile = conclave::dot::parse_profile(&serde_json::json!({
            "id":format!("fixture-{suffix}"),
            "display_name":suffix,
            "messaging_room_id":format!("fixture-room-{suffix}"),
            "active_root_thread_id":format!("fixture-thread-{suffix}"),
            "is_primary":true
        }))
        .unwrap();
        data.choose_dot(id, &profile).unwrap();
    }
    let first = ids[0];
    let second = ids[1];
    store.save(&data).unwrap();
    let view_cell = Rc::new(RefCell::new(None::<Entity<View>>));
    let view_capture = view_cell.clone();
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
                    size: size(px(1400.), px(1000.)),
                })),
                focus: false,
                show: false,
                ..Default::default()
            },
            cx,
            move |window, cx| {
                let view = cx.new(move |cx| View::new(store, data, window, cx));
                *view_capture.borrow_mut() = Some(view.clone());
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
        window.click(SharedString::from(format!("account-{first}")), cx);
        assert!(view.read(cx).selection == Selection::Account(first));
        assert!(view.read(cx).dot_pane == DotPane::Settings);
        assert!(window.try_find("unlock").is_some());

        // This is a placeholder in the masked input, never installed or sent.
        view.update(cx, |v, cx| {
            v.secret.update(cx, |input, cx| {
                input.set_value("fixture-placeholder", window, cx)
            });
            v.composer.update(cx, |input, cx| {
                input.set_value("draft stays on first", window, cx)
            });
        });
        window.render_frame(cx);
        window.click(SharedString::from(format!("account-{second}")), cx);
        assert!(view.read(cx).selection == Selection::Account(first));
        assert_eq!(
            view.read(cx).composer.read(cx).value().as_ref(),
            "draft stays on first"
        );
        assert!(view.read(cx).status.contains("draft"));

        // Palette, workspace and schedule navigation share the same guard,
        // whether in toolbar, workspace nav or collapsed footer tools.
        window.click("advanced-navigation", cx);
        for button in ["command-palette", "workspace", "prompt-schedules"] {
            window.click(button, cx);
            assert!(view.read(cx).selection == Selection::Account(first));
            assert!(view.read(cx).command_palette.is_none());
            assert_eq!(
                view.read(cx).composer.read(cx).value().as_ref(),
                "draft stays on first"
            );
        }
        window.click("advanced-navigation", cx);
        view.update(cx, |v, cx| {
            v.composer
                .update(cx, |input, cx| input.set_value("", window, cx));
        });
        window.render_frame(cx);
        window.click(SharedString::from(format!("account-{second}")), cx);
        assert!(view.read(cx).selection == Selection::Account(second));
        assert!(view.read(cx).dot_pane == DotPane::Settings);
        assert!(view.read(cx).secret.read(cx).value().is_empty());
        assert!(!view.read(cx).credentials.contains(first));
        assert!(!view.read(cx).credentials.contains(second));

        // Click actual tab controls and assert the distinctive rendered content.
        // No action buttons invoking an account are pressed.
        for (tab, pane, control) in [
            ("Media", DotPane::Media, "dot-prepare-image"),
            ("Goals", DotPane::Goals, "dot-threads-read"),
            ("Library", DotPane::Library, "dot-library-read"),
            ("Runtime", DotPane::Runtime, "dot-runtime-read"),
            ("Dots", DotPane::Profiles, "list-dots"),
            ("Settings", DotPane::Settings, "unlock"),
        ] {
            let category = match tab {
                "Media" => "Pages",
                "Runtime" => "Overview",
                "Goals" => "Memory",
                "Library" => "Pages",
                _ => "Overview",
            };
            if window
                .try_find(SharedString::from(format!("dot-pane-{tab}")))
                .is_none()
            {
                window.click(
                    SharedString::from(format!("workbench-category-{category}")),
                    cx,
                );
            }
            crate::reveal_inspector_section(
                window,
                SharedString::from(format!("dot-pane-{tab}")),
                cx,
            );
            crate::open_inspector_section(
                window,
                SharedString::from(format!("dot-pane-{tab}")),
                cx,
            );
            assert!(view.read(cx).dot_pane == pane, "tab {tab}");
            assert!(
                window.try_find(control).is_some(),
                "missing {control} after {tab}"
            );
        }
        // Newer versions may add an account usage pane. Exercise its
        // navigation when present without referencing a future enum variant.
        window.click("workbench-category-Overview", cx);
        if window.try_find("dot-pane-Usage").is_some() {
            if window.try_find("dot-pane-Usage").is_none() {
                window.click("workbench-category-Overview", cx);
            }
            crate::reveal_inspector_section(window, "dot-pane-Usage", cx);
            crate::open_inspector_section(window, "dot-pane-Usage", cx);
            assert!(view.read(cx).dot_pane.label() == "Usage");
            assert!(window.try_find("unlock").is_none());
        }
        if window.try_find("dot-pane-Chat").is_none() {
            window.click("workbench-category-Overview", cx);
        }
        crate::reveal_inspector_section(window, "dot-pane-Chat", cx);
        crate::open_inspector_section(window, "dot-pane-Chat", cx);
        assert!(view.read(cx).dot_pane == DotPane::Chat);
        assert!(window.try_find("dot-chat-connect").is_some());
        assert!(view.read(cx).busy.is_empty());
        assert!(view.read(cx).dot_live.is_none());
        assert!(view.read(cx).dot_watch.is_none());
        assert!(view.read(cx).data.schedules.is_empty());
    })
    .unwrap();
    cx.run_until_parked();
    let output = cx.capture_screenshot(handle).expect("real WGPU frame");
    assert!(output.pixels().any(|p| p.0 != output.get_pixel(0, 0).0));
    println!(
        "Native UI navigation: two synthetic accounts, target draft protection, cleared masked input, tabs and disconnected state"
    );
}

// Exercise real native group widgets, then inject only an in-process synthetic
// observation (same projection code as the real transport). Never install a
// credential or invoke Send, Refresh, or Observe.
#[test]
fn native_group_membership_offscreen_window() {
    std::thread::Builder::new()
        .name("conclave-group-navigation-fixture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_group_membership)
        .expect("group navigation test thread")
        .join()
        .expect("group navigation fixture completed");
}

fn exercise_group_membership() {
    use conclave::{
        Delivery, Message, Role, RoomMode,
        dot_celsius::{CelsiusEvent, CelsiusObservation},
        room_async_projection::RoomProjection,
        room_ownership::RoomOwner,
    };
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let mut ids = Vec::new();
    for suffix in ["group anchor", "joining bot"] {
        let a = Account::new(suffix, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        let id = a.id;
        ids.push(id);
        data.add_account(a).unwrap();
        let profile = conclave::dot::parse_profile(&serde_json::json!({
            "id":format!("fixture-profile-{id}"),
            "display_name":suffix,
            "messaging_room_id":format!("fixture-room-{id}"),
            "active_root_thread_id":format!("fixture-thread-{id}"),
            "is_primary":true
        }))
        .unwrap();
        data.choose_dot(id, &profile).unwrap();
    }
    let anchor = ids[0];
    let joining = ids[1];
    let mut private = Message::new(
        Role::Assistant,
        "Original private answer (local only)".into(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    private.remote_id = Some("fixture-old-private".into());
    private.created_at_ms = 1;
    let old_id = data.append(joining, private.clone()).unwrap();
    let owner = data
        .create_owned_room("Synthetic group", vec![anchor], RoomMode::Manual)
        .unwrap();
    store.save(&data).unwrap();
    let view_cell = Rc::new(RefCell::new(None::<Entity<View>>));
    let view_capture = view_cell.clone();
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
                    size: size(px(1400.), px(1000.)),
                })),
                focus: false,
                show: false,
                ..Default::default()
            },
            cx,
            move |window, cx| {
                let view = cx.new(move |cx| View::new(store, data, window, cx));
                *view_capture.borrow_mut() = Some(view.clone());
                view
            },
        )
    });
    cx.run_until_parked();
    let handle = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = view_cell.borrow_mut().take().unwrap();
    let button = |prefix: &str, id| SharedString::from(format!("{prefix}-{id}"));
    let mut observed_id = None;
    let mut projected_id = None;
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find(button("account", anchor)).is_none(),
            "group anchor must not appear in DMs"
        );
        window.click(button("account", joining), cx);
        assert!(view.read(cx).selection == Selection::Account(joining));
        assert!(window.try_find(button("chat-message", old_id)).is_some());
        window.click(button("room", owner), cx);
        assert!(view.read(cx).selection == Selection::Room(owner));
        window.click("group-members-workbench", cx);
        assert!(window.try_find(button("join-member", joining)).is_some());
        window.click(button("join-member", joining), cx);
        assert_eq!(
            view.read(cx).data.room_owner(joining).unwrap(),
            RoomOwner::Group(owner)
        );
        assert!(
            window.try_find(button("account", joining)).is_none(),
            "joined DM must disappear"
        );
        assert!(
            window.try_find(button("join-member", joining)).is_none(),
            "member cannot join twice"
        );
        assert!(
            window
                .try_find(button("group-retained-row", old_id))
                .is_none(),
            "retained private history starts collapsed"
        );
        window.click(button("expand-group-history", joining), cx);
        assert_eq!(view.read(cx).room_history_limits.get(&joining), Some(&20));
        assert!(
            window
                .try_find(button("group-retained-row", old_id))
                .is_some(),
            "private history is available locally after explicit expansion"
        );
        assert!(
            view.read(cx).data.rooms[0].messages.is_empty(),
            "joining must not copy private history into group context"
        );

        // Real recipient pointer controls: no implicit first or all, exact
        // UUID chips (not aliases), @ takes precedence, unknown @ cannot
        // fall back to the selected chips. No Send action is invoked.
        assert!(
            super::composer_group_targets(&view.read(cx).data, owner, "fixture", None).is_err()
        );
        window.click(button("group-recipient", joining), cx);
        assert_eq!(
            super::composer_group_targets(
                &view.read(cx).data,
                owner,
                "one fixture",
                view.read(cx).group_recipients.as_ref()
            )
            .unwrap(),
            vec![joining]
        );
        window.click("group-recipient-all", cx);
        assert_eq!(
            super::composer_group_targets(
                &view.read(cx).data,
                owner,
                "both fixture",
                view.read(cx).group_recipients.as_ref()
            )
            .unwrap()
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>(),
            std::collections::BTreeSet::from([anchor, joining])
        );
        assert_eq!(
            super::composer_group_targets(
                &view.read(cx).data,
                owner,
                "@group_anchor",
                view.read(cx).group_recipients.as_ref()
            )
            .unwrap(),
            vec![anchor]
        );
        assert!(
            super::composer_group_targets(
                &view.read(cx).data,
                owner,
                "@missing",
                view.read(cx).group_recipients.as_ref()
            )
            .is_err()
        );
        window.click("group-recipient-clear", cx);
        assert!(view.read(cx).group_recipients.is_none());
        assert!(view.read(cx).data.rooms[0].queue.is_empty());
        // Synthetic remote observation is projected exactly once through the
        // same core routine, with no real HTTP or WebSocket calls.
        view.update(cx, |v, cx| {
            let joined = v.data.rooms[0].member_epoch(joining).unwrap().joined_at_ms;
            let a = v.data.account(joining).unwrap().clone();
            let pin = RoomProjection::capture(&v.data, joining, owner, joined).unwrap();
            let mut incoming = Message::new(
                Role::Assistant,
                "New group observation (synthetic)".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap();
            incoming.remote_id = Some("fixture-new-group".into());
            incoming.created_at_ms = joined.checked_add(1).unwrap();
            let event = CelsiusObservation {
                account: joining,
                profile: a.remote_profile.unwrap(),
                room: a.remote_room.unwrap(),
                event: CelsiusEvent::Message {
                    message: Box::new(incoming),
                    update: false,
                },
            };
            let merge = pin.merge_celsius(&mut v.data, event.clone()).unwrap();
            assert_eq!(merge.group.added, 1);
            assert_eq!(
                pin.merge_celsius(&mut v.data, event).unwrap().group.added,
                0
            );
            observed_id = Some(
                v.data
                    .messages(joining)
                    .iter()
                    .find(|m| m.remote_id.as_deref() == Some("fixture-new-group"))
                    .unwrap()
                    .id,
            );
            projected_id = Some(v.data.rooms[0].messages[0].id);
            v.store.save(&v.data).unwrap();
            cx.notify();
        });
        let observed = observed_id.unwrap();
        let projected = projected_id.unwrap();
        window.render_frame(cx);
        assert!(
            window
                .try_find(button("group-retained-row", old_id))
                .is_some()
        );
        assert!(
            window
                .try_find(button("group-retained-row", observed))
                .is_none(),
            "projected reply not repeated in retained section"
        );
        assert_eq!(
            window.find_all(button("chat-message", projected)).len(),
            1,
            "one rendered canonical group observation"
        );
        // BotArk Follow up is a local composer action, not a dispatch:
        // exact author chip, focused existing draft, never sends or quotes.
        let before_followup = std::fs::read(view.read(cx).store.path()).unwrap();
        view.update(cx, |v, cx| {
            v.composer.update(cx, |input, cx| {
                input.set_value("Clarify this observation, please", window, cx);
            })
        });
        window.render_frame(cx);
        let follow = button("group-follow-up", projected);
        assert!(window.find(follow.clone()).visible());
        assert_ne!(window.find(follow.clone()).disabled(), Some(true));
        window.click(follow.clone(), cx);
        assert!(
            view.read(cx)
                .composer
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
        );
        assert_eq!(
            view.read(cx).composer.read(cx).value().as_ref(),
            "Clarify this observation, please"
        );
        assert_eq!(
            view.read(cx).group_recipients.as_ref().unwrap().selected,
            std::collections::BTreeSet::from([joining])
        );
        assert_eq!(
            std::fs::read(view.read(cx).store.path()).unwrap(),
            before_followup
        );
        assert!(view.read(cx).data.rooms[0].queue.is_empty());
        window.click("group-recipient-clear", cx);
        window.click(button("group-recipient", anchor), cx);
        window.click(follow.clone(), cx);
        assert_eq!(
            view.read(cx).group_recipients.as_ref().unwrap().selected,
            std::collections::BTreeSet::from([anchor])
        );
        assert!(view.read(cx).status.contains("conflicting recipient chips"));
        window.click("group-recipient-clear", cx);
        view.update(cx, |v, cx| {
            v.composer.update(cx, |input, cx| {
                input.set_value("@group_anchor preserve this explicit address", window, cx);
            })
        });
        window.render_frame(cx);
        window.click(follow, cx);
        assert!(view.read(cx).group_recipients.is_none());
        assert!(
            view.read(cx)
                .status
                .contains("conflicting or ambiguous @aliases")
        );
        assert_eq!(
            view.read(cx).composer.read(cx).value().as_ref(),
            "@group_anchor preserve this explicit address"
        );
        assert_eq!(
            std::fs::read(view.read(cx).store.path()).unwrap(),
            before_followup
        );
        view.update(cx, |v, cx| {
            v.composer
                .update(cx, |input, cx| input.set_value("", window, cx))
        });
        window.render_frame(cx);
        // Actual group contribution forward preview. It pins the observed
        // message and exact other member; discard without claiming or sending.
        window.click(
            SharedString::from(format!("forward-{projected}-{anchor}")),
            cx,
        );
        assert!(window.try_find("group-forward-review").is_some());
        {
            let app = view.read(cx);
            let draft = app.group_forward.as_ref().expect("forward review").draft();
            assert_eq!(draft.source().id, projected);
            assert_eq!(draft.target().id, anchor);
            assert!(draft.prompt().contains("New group observation (synthetic)"));
            assert!(!draft.prompt().contains("Original private answer"));
            assert!(app.data.rooms[0].queue.is_empty());
        }
        window.click("group-forward-discard", cx);
        assert!(view.read(cx).group_forward.is_none());
        assert!(view.read(cx).data.rooms[0].queue.is_empty());
        // Synthetic older local history makes the real group expansion control
        // appear, while keeping the existing pre-join DM visibility assertion.
        let mut oldest = None;
        view.update(cx, |v, cx| {
            let mut earlier = Vec::new();
            for n in 0..20 {
                let mut m = Message::new(
                    Role::Assistant,
                    format!("Older local fixture {n}"),
                    None,
                    Delivery::Accepted,
                )
                .unwrap();
                m.remote_id = Some(format!("fixture-earlier-{n}"));
                m.created_at_ms = 1;
                if n == 0 {
                    oldest = Some(m.id);
                }
                earlier.push(m);
            }
            let history = &mut v.data.conversations.get_mut(&joining).unwrap().messages;
            earlier.append(history);
            *history = earlier;
            v.store.save(&v.data).unwrap();
            cx.notify();
        });
        window.render_frame(cx);
        assert!(
            window
                .try_find(button("group-member-status", joining))
                .is_some()
        );
        assert!(
            window
                .try_find(button("group-retained-row", oldest.unwrap()))
                .is_none()
        );
        window.click(button("expand-group-history", joining), cx);
        assert!(
            window
                .try_find(button("group-retained-row", oldest.unwrap()))
                .is_some()
        );
        assert_eq!(view.read(cx).room_history_limits.get(&joining), Some(&40));
        window.click(button("collapse-group-history", joining), cx);
        assert!(
            window
                .try_find(button("group-retained-row", oldest.unwrap()))
                .is_none()
        );
        assert!(!view.read(cx).room_history_limits.contains_key(&joining));
        // Restore baseline fixture size for management and DM screenshot.
        view.update(cx, |v, cx| {
            v.data
                .conversations
                .get_mut(&joining)
                .unwrap()
                .messages
                .retain(|m| {
                    !m.remote_id
                        .as_deref()
                        .is_some_and(|id| id.starts_with("fixture-earlier-"))
                });
            v.store.save(&v.data).unwrap();
            cx.notify();
        });
        window.render_frame(cx);
        window.click(button("history-member", joining), cx);
        assert!(window.try_find("group-private-history").is_some());
        assert!(
            window
                .try_find(button("group-private-row", old_id))
                .is_some()
        );
        assert!(
            window
                .try_find(button("group-private-row", observed))
                .is_none(),
            "projected reply not repeated in inspector"
        );
        assert!(view.read(cx).busy.is_empty());
        assert!(!view.read(cx).credentials.contains(joining));
    })
    .unwrap();
    cx.run_until_parked();
    let output = cx
        .capture_screenshot(handle)
        .expect("actual offscreen group frame");
    assert!(output.pixels().any(|p| p.0 != output.get_pixel(0, 0).0));
    if let Some(path) = std::env::var_os("CONCLAVE_GROUP_SMOKE_SCREENSHOT") {
        output.save(path).unwrap();
    }

    cx.update_window(handle, |_, window, cx| {
        window.click(button("manage-member", joining), cx);
        assert!(view.read(cx).selection == Selection::Account(joining));
        assert!(view.read(cx).group_management);
        assert!(view.read(cx).dot_pane == DotPane::Settings);
        assert!(
            window.try_find("unlock").is_some(),
            "credential settings accessible"
        );
        assert!(
            window.try_find("send").is_none(),
            "management cannot become direct chat"
        );
        assert!(window.try_find("dot-pane-Chat").is_none());
        assert!(window.try_find("dot-pane-Media").is_none());
        window.click("return-to-owned-group", cx);
        assert!(view.read(cx).selection == Selection::Room(owner));
        assert!(!view.read(cx).group_management);
        window.click("group-recipient-all", cx);
        assert!(view.read(cx).group_recipients.is_some());
        window.click(button("leave-member", joining), cx);
        assert!(
            view.read(cx).group_recipients.is_none(),
            "membership change must clear recipient review"
        );
        assert_eq!(
            view.read(cx).data.room_owner(joining).unwrap(),
            RoomOwner::Direct
        );
        assert!(
            window.try_find(button("account", joining)).is_some(),
            "left member's DM restored"
        );
        assert!(window.try_find(button("manage-member", joining)).is_none());
        assert!(
            window
                .try_find(button("group-retained-row", old_id))
                .is_none(),
            "departed private history no longer displayed in group"
        );
        assert!(
            window
                .try_find(button("chat-message", projected_id.unwrap()))
                .is_some(),
            "group observation retained"
        );
        assert_eq!(
            window
                .find(button("group-follow-up", projected_id.unwrap()))
                .disabled(),
            Some(true)
        );
        window.click(button("account", joining), cx);
        assert!(view.read(cx).selection == Selection::Account(joining));
        assert!(
            window.try_find(button("chat-message", old_id)).is_some(),
            "private DM history preserved"
        );
        assert!(
            window
                .try_find(button("chat-message", observed_id.unwrap()))
                .is_some(),
            "canonical observed reply preserved"
        );
        assert!(
            view.read(cx)
                .data
                .messages(joining)
                .iter()
                .any(|m| m == &private)
        );
        assert_eq!(view.read(cx).data.rooms[0].messages.len(), 1);
        assert!(view.read(cx).busy.is_empty());
        assert!(view.read(cx).dot_live.is_none());
        assert!(view.read(cx).dot_watch.is_none());
        assert!(!view.read(cx).credentials.contains(anchor));
        assert!(!view.read(cx).credentials.contains(joining));
    })
    .unwrap();
    cx.run_until_parked();
    let final_output = cx
        .capture_screenshot(handle)
        .expect("actual offscreen restored DM frame");
    assert!(
        final_output
            .pixels()
            .any(|p| p.0 != final_output.get_pixel(0, 0).0)
    );
    if let Some(path) = std::env::var_os("CONCLAVE_GROUP_RESTORED_SCREENSHOT") {
        final_output.save(path).unwrap();
    }
    println!(
        "Native group UI: pointer join, group history projection dedup, management only, pointer leave and DM restored. No credentials/network."
    );
}

// Native pointer + actual scroll handle regression. All messages are synthetic
// and local; no credential, network, send, or history refresh is used.
#[test]
fn native_direct_transcript_search_offscreen_window() {
    std::thread::Builder::new()
        .name("conclave-direct-search-fixture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_direct_transcript_search)
        .expect("search fixture thread")
        .join()
        .expect("search fixture completed");
}
fn exercise_direct_transcript_search() {
    use conclave::{Delivery, Message, Role};
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let a = Account::new(
        "Direct search fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    let id = a.id;
    data.add_account(a).unwrap();
    let other = Account::new(
        "Other direct fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    let other_id = other.id;
    data.add_account(other).unwrap();
    let mut ids = Vec::new();
    for n in 0..24 {
        let body = if n == 1 || n == 23 {
            format!("NEEDLE exact fixture {n}")
        } else {
            format!(
                "Unrelated fixture row {n}: {}",
                "Long local text. ".repeat(4)
            )
        };
        let mut m = Message::new(Role::Assistant, body, None, Delivery::Accepted).unwrap();
        m.created_at_ms = n + 1;
        ids.push(data.append(id, m).unwrap());
    }
    data.append(
        other_id,
        Message::new(
            Role::Assistant,
            "needle other account".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap(),
    )
    .unwrap();
    store.save(&data).unwrap();
    let view_cell = Rc::new(RefCell::new(None::<Entity<View>>));
    let view_capture = view_cell.clone();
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
                    size: size(px(1400.), px(1000.)),
                })),
                focus: false,
                show: false,
                ..Default::default()
            },
            cx,
            move |window, cx| {
                let view = cx.new(move |cx| View::new(store, data, window, cx));
                *view_capture.borrow_mut() = Some(view.clone());
                view
            },
        )
    });
    cx.run_until_parked();
    let handle = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = view_cell.borrow_mut().take().unwrap();
    let button = |prefix: &str, id| SharedString::from(format!("{prefix}-{id}"));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(button("account", id), cx);
        window.click("direct-search-toggle", cx);
        assert!(window.try_find("direct-transcript-search").is_some());
        view.update(cx, |v, cx| {
            v.direct_search_query
                .update(cx, |input, cx| input.set_value("needle", window, cx))
        });
    })
    .unwrap();
    // GPUI's observe callbacks run after the current app update completes.
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            view.read(cx).direct_search.as_ref().unwrap().selected,
            Some(ids[1])
        );
        assert!(window.try_find("direct-search-current").is_some());
        assert!(window.find(button("chat-message", ids[1])).visible());
        window.click("direct-search-next", cx);
        assert_eq!(
            view.read(cx).direct_search.as_ref().unwrap().selected,
            Some(ids[23])
        );
        assert!(
            window.find(button("chat-message", ids[23])).visible(),
            "next must actually scroll selected row into native viewport"
        );
        assert!(view.read(cx).direct_search_scroll.offset().y < px(0.));
        window.click("direct-search-next", cx);
        assert_eq!(
            view.read(cx).direct_search.as_ref().unwrap().selected,
            Some(ids[1])
        );
        window.click("direct-search-prev", cx);
        assert_eq!(
            view.read(cx).direct_search.as_ref().unwrap().selected,
            Some(ids[23])
        );
        window.click("direct-search-filter", cx);
        assert!(view.read(cx).direct_search.as_ref().unwrap().filter);
        assert!(window.try_find(button("chat-message", ids[0])).is_none());
        assert!(window.try_find(button("chat-message", ids[1])).is_some());
        assert!(window.try_find(button("chat-message", ids[23])).is_some());
        assert!(
            view.read(cx).search_query.read(cx).value().is_empty(),
            "global search query independent"
        );
        assert!(view.read(cx).busy.is_empty());
        assert!(!view.read(cx).credentials.contains(id));
    })
    .unwrap();
    cx.run_until_parked();
    let output = cx
        .capture_screenshot(handle)
        .expect("direct transcript native search frame");
    assert!(
        output
            .pixels()
            .any(|pixel| pixel.0 != output.get_pixel(0, 0).0)
    );
    if let Some(path) = std::env::var_os("CONCLAVE_DIRECT_SEARCH_SMOKE_SCREENSHOT") {
        output.save(path).unwrap();
    }
    cx.update_window(handle, |_, window, cx| {
        window.click("direct-search-clear", cx);
        assert!(
            view.read(cx)
                .direct_search_query
                .read(cx)
                .value()
                .is_empty()
        );
        assert!(
            view.read(cx)
                .direct_search
                .as_ref()
                .unwrap()
                .selected
                .is_none()
        );
        assert!(window.try_find(button("chat-message", ids[0])).is_some());
        window.click("direct-search-toggle", cx);
        assert!(window.try_find("direct-transcript-search").is_none());
        window.click("direct-search-toggle", cx);
        view.update(cx, |v, cx| {
            v.direct_search_query
                .update(cx, |input, cx| input.set_value("needle", window, cx))
        });
        window.render_frame(cx);
        window.click(button("account", other_id), cx);
        assert!(view.read(cx).direct_search.is_none());
        assert!(
            view.read(cx)
                .direct_search_query
                .read(cx)
                .value()
                .is_empty()
        );
        assert!(window.try_find("direct-transcript-search").is_none());
        assert!(view.read(cx).busy.is_empty());
    })
    .unwrap();
    println!(
        "Native direct transcript local search: exact UUID navigation, actual viewport scroll, filter, clear, account isolation. No credentials/network."
    );
}

// Native prompt-variable fill regression. Real pointer + focused input events
// are used. Every value is synthetic and manually typed: no clipboard access,
// credential, send, or remote request occurs.
#[test]
fn native_prompt_variable_fill_offscreen_window() {
    std::thread::Builder::new()
        .name("conclave-prompt-fill-fixture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_prompt_variable_fill)
        .unwrap()
        .join()
        .unwrap();
}
fn exercise_prompt_variable_fill() {
    use conclave::prompts::PromptDraft;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let mut accounts = Vec::new();
    for suffix in ["prompt-first", "prompt-second"] {
        let a = Account::new(suffix, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        let id = a.id;
        data.add_account(a).unwrap();
        let profile = conclave::dot::parse_profile(&serde_json::json!({
            "id":format!("fixture-{suffix}"),
            "display_name":suffix,
            "messaging_room_id":format!("fixture-room-{suffix}"),
            "active_root_thread_id":format!("fixture-thread-{suffix}"),
            "is_primary":true
        }))
        .unwrap();
        data.choose_dot(id, &profile).unwrap();
        accounts.push(id);
    }
    let first = accounts[0];
    let second = accounts[1];
    let body = r"Hello {{name}} / {{name}} / {{date}} / {{bot}} / {{clipboard}} / \{{literal}} {{cursor}} end";
    let draft = PromptDraft::new(
        "Variable fill fixture",
        body,
        None,
        None,
        Some("fill".into()),
    )
    .unwrap();
    let template = data.prompts.create(draft.clone(), 1).unwrap();
    store.save(&data).unwrap();
    let path = store.path().to_owned();
    let view_cell = Rc::new(RefCell::new(None::<Entity<View>>));
    let view_capture = view_cell.clone();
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
                    size: size(px(1400.), px(1800.)),
                })),
                focus: false,
                show: false,
                ..Default::default()
            },
            cx,
            move |window, cx| {
                let view = cx.new(move |cx| View::new(store, data, window, cx));
                *view_capture.borrow_mut() = Some(view.clone());
                view
            },
        )
    });
    cx.run_until_parked();
    let handle = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = view_cell.borrow_mut().take().unwrap();
    let button = |prefix: &str, id| SharedString::from(format!("{prefix}-{id}"));
    let template_button = button("prompt-insert", template);
    let expanded = "Hello typed {{bot}} / typed {{bot}} / manual-date / manual-bot / manual-clip / {{literal}}  end";
    let cursor = expanded.len() - " end".len();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(button("account", first), cx);
        if window.try_find("dot-pane-Chat").is_none() {
            window.click("workbench-category-Overview", cx);
        }
        crate::reveal_inspector_section(window, "dot-pane-Chat", cx);
        crate::open_inspector_section(window, "dot-pane-Chat", cx);
        window.click("workbench-prompts", cx);
        assert!(window.find(template_button.clone()).visible());
        window.click(template_button.clone(), cx);
        assert!(window.find("prompt-variable-form").visible());
        assert!(window.try_find("prompt-variable-confirm").is_none());
        assert!(view.read(cx).composer.read(cx).value().is_empty());
        let fill = view.read(cx).prompt_fill.as_ref().unwrap();
        assert_eq!(
            fill.fields
                .iter()
                .map(|(name, _)| name.as_str())
                .collect::<Vec<_>>(),
            vec!["name", "date", "bot", "clipboard"]
        );
        assert!(
            fill.fields
                .iter()
                .all(|(_, field)| field.read(cx).value().is_empty()),
            "reserved fields never auto-filled"
        );
        for (index, value) in ["typed {{bot}}", "manual-date", "manual-bot", "manual-clip"]
            .into_iter()
            .enumerate()
        {
            window.click(SharedString::from(format!("prompt-variable-{index}")), cx);
            window.input(value, cx);
            assert_eq!(
                view.read(cx).prompt_fill.as_ref().unwrap().fields[index]
                    .1
                    .read(cx)
                    .value()
                    .as_ref(),
                value
            );
        }
        window.click("prompt-variable-review", cx);
        assert!(window.find("prompt-variable-preview").visible());
        assert_eq!(
            view.read(cx)
                .prompt_fill
                .as_ref()
                .unwrap()
                .reviewed
                .as_ref()
                .unwrap()
                .expanded
                .text,
            expanded
        );
        assert_eq!(
            view.read(cx)
                .prompt_fill
                .as_ref()
                .unwrap()
                .reviewed
                .as_ref()
                .unwrap()
                .expanded
                .cursor,
            cursor
        );
        assert!(view.read(cx).composer.read(cx).value().is_empty());
        assert_eq!(
            view.read(cx)
                .data
                .prompts
                .get(template)
                .unwrap()
                .usage_count,
            0
        );
        assert!(view.read(cx).data.messages(first).is_empty());
    })
    .unwrap();
    cx.run_until_parked();
    let image = cx
        .capture_screenshot(handle)
        .expect("native prompt review image");
    assert!(image.pixels().any(|p| p.0 != image.get_pixel(0, 0).0));
    if let Some(path) = std::env::var_os("CONCLAVE_PROMPT_FILL_SMOKE_SCREENSHOT") {
        image.save(path).unwrap();
    }
    // Alter a reviewed field. The old preview remains visible but cannot be
    // confirmed. Re-review restores explicit insert and single-substitution.
    cx.update_window(handle, |_, window, cx| {
        window.click("prompt-variable-0", cx);
        window.press("ctrl-a", cx);
        window.input("changed", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("prompt-variable-confirm").disabled(),
            Some(true)
        );
        assert!(view.read(cx).composer.read(cx).value().is_empty());
        window.click("prompt-variable-0", cx);
        window.press("ctrl-a", cx);
        window.input("typed {{bot}}", cx);
        window.click("prompt-variable-review", cx);
        assert_ne!(
            window.find("prompt-variable-confirm").disabled(),
            Some(true)
        );
        window.click("prompt-variable-confirm", cx);
        let v = view.read(cx);
        assert!(v.prompt_fill.is_none());
        assert_eq!(v.composer.read(cx).value().as_ref(), expanded);
        assert_eq!(v.composer.read(cx).selections()[0].0, cursor..cursor);
        assert!(v.selection == Selection::Account(first));
        assert_eq!(v.data.prompts.get(template).unwrap().usage_count, 1);
        assert!(v.data.messages(first).is_empty() && v.data.messages(second).is_empty());
        assert_eq!(window.find(template_button.clone()).disabled(), Some(true));
        assert!(v.busy.is_empty());
        assert!(!v.credentials.contains(first) && !v.credentials.contains(second));
    })
    .unwrap();
    let persisted = std::fs::read_to_string(&path).unwrap();
    assert!(
        !persisted.contains("manual-clip") && !persisted.contains("typed {{bot}}"),
        "typed values remain only in composer, not durable template store"
    );
    // Changing account, exact target, template revision or composer contents
    // revokes an open form before it can mutate the new target.
    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |v, cx| {
            v.composer
                .update(cx, |input, cx| input.set_value("", window, cx))
        });
        window.render_frame(cx);
        window.click(template_button.clone(), cx);
        assert!(view.read(cx).prompt_fill.is_some());
        view.update(cx, |v, cx| {
            v.navigate(Selection::Account(second), window, cx)
        });
        window.render_frame(cx);
        assert!(view.read(cx).prompt_fill.is_none());
        assert!(view.read(cx).composer.read(cx).value().is_empty());
        window.click(button("account", first), cx);
        if window.try_find("dot-pane-Chat").is_none() {
            window.click("workbench-category-Overview", cx);
        }
        crate::reveal_inspector_section(window, "dot-pane-Chat", cx);
        crate::open_inspector_section(window, "dot-pane-Chat", cx);
        window.click("workbench-prompts", cx);
        window.click(template_button.clone(), cx);
        assert!(view.read(cx).prompt_fill.is_some());
        // Test-only local metadata change: do not call any remote discovery.
        view.update(cx, |v, cx| {
            v.data
                .account_mut(first)
                .unwrap()
                .set_proxy("http://127.0.0.1:1")
                .unwrap();
            cx.notify();
        });
        window.render_frame(cx);
        assert!(view.read(cx).prompt_fill.is_none());
        assert!(window.try_find("prompt-variable-confirm").is_none());
        window.click(template_button.clone(), cx);
        assert!(view.read(cx).prompt_fill.is_some());
        view.update(cx, |v, cx| {
            let mut changed = draft.clone();
            changed.body.push_str(" revised");
            v.data.prompts.update(template, changed, 2).unwrap();
            cx.notify();
        });
        window.render_frame(cx);
        assert!(view.read(cx).prompt_fill.is_none());
        assert!(view.read(cx).composer.read(cx).value().is_empty());
        window.click(template_button.clone(), cx);
        assert!(view.read(cx).prompt_fill.is_some());
        view.update(cx, |v, cx| {
            v.composer.update(cx, |input, cx| {
                input.set_value("Existing user draft", window, cx)
            });
            cx.notify();
        });
        window.render_frame(cx);
        assert!(view.read(cx).prompt_fill.is_none());
        assert_eq!(
            view.read(cx).composer.read(cx).value().as_ref(),
            "Existing user draft"
        );
        assert!(window.try_find("prompt-variable-confirm").is_none());
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |v, cx| {
            v.composer
                .update(cx, |input, cx| input.set_value("", window, cx))
        });
        window.render_frame(cx);
        assert!(
            view.read(cx).prompt_fill.is_none(),
            "old form cannot reappear after clearing composer"
        );
        assert_eq!(
            view.read(cx)
                .data
                .prompts
                .get(template)
                .unwrap()
                .usage_count,
            1
        );
        assert!(
            view.read(cx).data.messages(first).is_empty()
                && view.read(cx).data.messages(second).is_empty()
        );
        assert!(view.read(cx).busy.is_empty());
        assert!(
            !view.read(cx).credentials.contains(first)
                && !view.read(cx).credentials.contains(second)
        );
    })
    .unwrap();
    println!(
        "Conclave native prompt variables: typed repeated/reserved fields, exact one-pass review, cursor and empty draft insertion, stale values/account/route/template/draft blocked; no clipboard/network/send."
    );
}

// Native local-auth settings regression. The only credentials are unsigned,
// synthetic JWT-shaped bytes and an opaque fixture in the in-memory
// Credentials map. No account has a remote profile/room, and no discover,
// refresh, login, or provider operation is invoked.
#[test]
fn native_local_auth_hints_offscreen_window() {
    std::thread::Builder::new()
        .name("conclave-local-auth-hints-fixture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_local_auth_hints)
        .unwrap()
        .join()
        .unwrap();
}
fn exercise_local_auth_hints() {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    use gpui_kit::base::test_support::texts;
    use serde_json::json;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let mut ids = Vec::new();
    for suffix in [
        "jwt-shaped fixture",
        "missing fixture",
        "opaque fixture",
        "expired fixture",
    ] {
        let mut a = Account::new(suffix, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.set_dot_account_id("fixture-workspace").unwrap();
        // No remote target exists, so there is no room/poller to start.
        let id = a.id;
        data.add_account(a).unwrap();
        ids.push(id);
    }
    store.save(&data).unwrap();
    let store_path = store.path().to_owned();
    let baseline = std::fs::read(&store_path).unwrap();
    let current_secs = conclave::now_ms() / 1000;
    let build_token = |name: &str, plan: &str, workspace: &str, expiry: u64| {
        format!(
            "{}.{}.",
            URL_SAFE_NO_PAD.encode(br#"{"alg":"none","typ":"JWT"}"#),
            URL_SAFE_NO_PAD.encode(
                json!({
                    "https://api.openai.com/auth":{
                        "chatgpt_account_id":workspace,
                        "chatgpt_plan_type":plan
                    },
                    "https://api.openai.com/profile":{
                        "name":name,
                        "email":"local-only@example.invalid"
                    },
                    "exp":expiry,
                    "access_token":"SYNTHETIC_IGNORED_PAYLOAD_SENTINEL"
                })
                .to_string()
            )
        )
    };
    let valid = build_token(
        "Synthetic Claimed Name",
        "fixture-plan",
        "other-workspace",
        current_secs + 86400,
    );
    let expired = build_token("Expired Claimed Name", "old-plan", "fixture-workspace", 1);
    let opaque = "synthetic-opaque-auth-hint-fixture".to_string();
    let [first, missing, opaque_id, expired_id] = [ids[0], ids[1], ids[2], ids[3]];
    let valid_copy = valid.clone();
    let expired_copy = expired.clone();
    let opaque_copy = opaque.clone();
    let view_cell = Rc::new(RefCell::new(None::<Entity<View>>));
    let view_capture = view_cell.clone();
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
                let view = cx.new(move |cx| {
                    let mut v = View::new(store, data, window, cx);
                    v.credentials.set(first, valid_copy).unwrap();
                    v.credentials.set(opaque_id, opaque_copy).unwrap();
                    v.credentials.set(expired_id, expired_copy).unwrap();
                    v
                });
                *view_capture.borrow_mut() = Some(view.clone());
                view
            },
        )
    });
    cx.run_until_parked();
    let handle = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = view_cell.borrow_mut().take().unwrap();
    let button = |id| SharedString::from(format!("account-{id}"));
    // Text registrations represent actual drawn native UI, not a second view
    // model. Include clipped/invisible text in the secret-leak assertion.
    let assert_no_secret = |window: &gpui_kit::Window| {
        let painted = texts(window);
        for item in &painted {
            assert!(!item.text().contains(valid.as_str()));
            assert!(!item.text().contains(expired.as_str()));
            assert!(!item.text().contains(opaque.as_str()));
            assert!(!item.text().contains("SYNTHETIC_IGNORED_PAYLOAD_SENTINEL"));
        }
    };
    let visible = |window: &gpui_kit::Window, needle: &str| {
        texts(window)
            .iter()
            .any(|t| t.visible() && t.text().contains(needle))
    };
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(button(first), cx);
        if window.try_find("dot-pane-Settings").is_none() {
            window.click("workbench-category-Overview", cx);
        }
        crate::reveal_inspector_section(window, "dot-pane-Settings", cx);
        crate::open_inspector_section(window, "dot-pane-Settings", cx);
        assert!(!view.read(cx).dot_auth_hints_open);
        assert!(!visible(window, "Synthetic Claimed Name"));
        window.click("local-auth-hints", cx);
        assert!(view.read(cx).dot_auth_hints_open);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle,|_,window,cx|{
        window.render_frame(cx);
        for expected in [
            "Credential present: true · token format: UnverifiedJwt",
            "Expiry hint: NotExpiredByClaim · workspace hint: DiffersFromConfiguredHint",
            "Unverified local payload hints only; signature, remote identity and authorization were not checked.",
            "Claimed name: Synthetic Claimed Name",
            "Claimed email: local-only@example.invalid",
            "Claimed plan: fixture-plan"
        ] {assert!(visible(window,expected),"missing visible local hint: {expected}");}
        assert_no_secret(window);
        let v=view.read(cx);
        assert_eq!(v.data.account(first).unwrap().dot_account_id.as_deref(),Some("fixture-workspace"));
        assert!(v.data.account(first).unwrap().remote_profile.is_none());
        assert!(v.busy.is_empty()&&v.dot_watch.is_none()&&v.dot_live.is_none());
        assert!(!v.status.contains(valid.as_str()));
        assert!(v.secret.read(cx).value().is_empty());
    }).unwrap();
    cx.run_until_parked();
    let image = cx
        .capture_screenshot(handle)
        .expect("native unverified hints frame");
    assert!(image.pixels().any(|p| p.0 != image.get_pixel(0, 0).0));
    if let Some(path) = std::env::var_os("CONCLAVE_LOCAL_AUTH_HINTS_SMOKE_SCREENSHOT") {
        image.save(path).unwrap();
    }
    cx.update_window(handle, |_, window, cx| {
        // Every account switch closes the previous claims before a new
        // explicit inspect. Missing and opaque are never interpreted as a plan.
        window.click(button(missing), cx);
        if window.try_find("dot-pane-Settings").is_none() {
            window.click("workbench-category-Overview", cx);
        }
        crate::reveal_inspector_section(window, "dot-pane-Settings", cx);
        crate::open_inspector_section(window, "dot-pane-Settings", cx);
        assert!(!view.read(cx).dot_auth_hints_open);
        assert!(!visible(window, "Synthetic Claimed Name"));
        window.click("local-auth-hints", cx);
        window.render_frame(cx);
        assert!(visible(
            window,
            "Credential present: false · token format: Missing"
        ));
        assert!(visible(
            window,
            "Expiry hint: Unknown · workspace hint: Unknown"
        ));
        assert!(!visible(window, "Claimed name:") && !visible(window, "Claimed plan:"));
        window.click(button(opaque_id), cx);
        if window.try_find("dot-pane-Settings").is_none() {
            window.click("workbench-category-Overview", cx);
        }
        crate::reveal_inspector_section(window, "dot-pane-Settings", cx);
        crate::open_inspector_section(window, "dot-pane-Settings", cx);
        assert!(!view.read(cx).dot_auth_hints_open);
        window.click("local-auth-hints", cx);
        window.render_frame(cx);
        assert!(visible(
            window,
            "Credential present: true · token format: Opaque"
        ));
        assert!(visible(
            window,
            "Expiry hint: Unknown · workspace hint: Unknown"
        ));
        assert!(!visible(window, "Claimed name:"));
        assert_no_secret(window);

        window.click(button(expired_id), cx);
        if window.try_find("dot-pane-Settings").is_none() {
            window.click("workbench-category-Overview", cx);
        }
        crate::reveal_inspector_section(window, "dot-pane-Settings", cx);
        crate::open_inspector_section(window, "dot-pane-Settings", cx);
        assert!(!view.read(cx).dot_auth_hints_open);
        window.click("local-auth-hints", cx);
        window.render_frame(cx);
        assert!(visible(
            window,
            "Credential present: true · token format: UnverifiedJwt"
        ));
        assert!(visible(
            window,
            "Expiry hint: ExpiredByClaim · workspace hint: MatchesConfiguredHint"
        ));
        assert!(visible(window, "Claimed name: Expired Claimed Name"));
        assert!(visible(window, "Claimed plan: old-plan"));
        assert!(!visible(window, "Synthetic Claimed Name"));
        assert_no_secret(window);
        window.click("local-auth-hints", cx);
        window.render_frame(cx);
        assert!(!view.read(cx).dot_auth_hints_open);
        assert!(!visible(window, "Expired Claimed Name"));
        window.click(button(first), cx);
        if window.try_find("dot-pane-Settings").is_none() {
            window.click("workbench-category-Overview", cx);
        }
        crate::reveal_inspector_section(window, "dot-pane-Settings", cx);
        crate::open_inspector_section(window, "dot-pane-Settings", cx);
        assert!(!view.read(cx).dot_auth_hints_open);
        assert!(!visible(window, "Synthetic Claimed Name"));
        let v = view.read(cx);
        assert!(v.busy.is_empty() && v.dot_watch.is_none() && v.dot_live.is_none());
        for id in &ids {
            assert!(v.data.messages(*id).is_empty());
        }
        assert!(!v.dot_auth_hints_open);
    })
    .unwrap();
    assert!(
        std::fs::read(store_path).unwrap() == baseline,
        "inspection never changes durable data"
    );
    println!(
        "Conclave native local auth hints: explicitly inspected synthetic claims labeled unverified, missing/opaque/expired states, account switch clears, no credential painted or persisted, no network."
    );
}

// Actual native sidebar layout with enough synthetic direct/group chats to
// overflow each independent list. No credential, discover, send or network.
#[test]
fn native_sidebar_layout_viewports() {
    for (width, height, env, direct_count, group_count) in [
        (1440., 900., "CONCLAVE_SIDEBAR_1440_SCREENSHOT", 18, 12),
        (1024., 768., "CONCLAVE_SIDEBAR_1024_SCREENSHOT", 18, 12),
        (1440., 900., "CONCLAVE_SIDEBAR_SINGLE_SCREENSHOT", 1, 1),
        (1024., 768., "CONCLAVE_SIDEBAR_SINGLE_1024_SCREENSHOT", 1, 1),
    ] {
        std::thread::Builder::new()
            .name(format!("sidebar-{width}"))
            .stack_size(64 * 1024 * 1024)
            .spawn(move || exercise_sidebar_layout(width, height, env, direct_count, group_count))
            .unwrap()
            .join()
            .unwrap();
    }
}
fn exercise_sidebar_layout(
    width: f32,
    height: f32,
    env: &str,
    direct_count: usize,
    group_count: usize,
) {
    use conclave::{Delivery, Message, Role, RoomMode};
    use gpui_kit::{ScrollDelta, point};
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let mut directs = Vec::new();
    let mut groups = Vec::new();
    for n in 1..=direct_count {
        let account = Account::new(
            format!("Direct assistant {n:02}").as_str(),
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let id = account.id;
        data.add_account(account).unwrap();
        directs.push(id);
        if n <= 4 {
            data.append(
                id,
                Message::new(
                    Role::Assistant,
                    format!("Local preview for assistant {n}: implementation complete"),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        }
    }
    for n in 1..=group_count {
        let account = Account::new(
            format!("Group member {n:02}").as_str(),
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let id = account.id;
        data.add_account(account).unwrap();
        let group = data
            .create_owned_room(
                format!("Team {n:02} · project").as_str(),
                vec![id],
                RoomMode::Manual,
            )
            .unwrap();
        groups.push(group);
    }
    data.append(directs[0],Message::new(Role::Assistant,"Synthetic offline conversation. The two sidebar lists scroll independently while navigation and creation remain available.".into(),None,Delivery::Accepted).unwrap()).unwrap();
    store.save(&data).unwrap();
    let view_cell = Rc::new(RefCell::new(None::<Entity<View>>));
    let capture = view_cell.clone();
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
                    size: size(px(width), px(height)),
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
    let button = |prefix: &str, id| SharedString::from(format!("{prefix}-{id}"));
    let persisted = cx.update(|app| std::fs::read(view.read(app).store.path()).unwrap());
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        for stable in [
            "add",
            "new-room",
            "command-palette",
            "workspace",
            "app-settings-open",
            "advanced-navigation",
            "sidebar-direct-list",
            "sidebar-group-list",
        ] {
            assert!(
                window.find(stable).visible(),
                "hidden sidebar control {stable} at {width}x{height}"
            );
        }
        for id in [
            "local-search",
            "prompt-schedules",
            "slack-workspace",
            "mcp-workspace",
        ] {
            assert!(window.try_find(id).is_none());
        }
        assert!(
            window.try_find("sidebar-pinned-grid").is_none(),
            "unpinned workspace unexpectedly has tiles"
        );
        let direct_bounds = window.find("sidebar-direct-list").bounds();
        let group_bounds = window.find("sidebar-group-list").bounds();
        let settings_bounds = window.find("app-settings-open").bounds();
        let group_bottom = group_bounds.origin.y + group_bounds.size.height;
        assert!(
            settings_bounds.origin.y >= group_bottom
                && settings_bounds.origin.y - group_bottom < px(25.),
            "group list not anchored above settings: {group_bounds:?}, {settings_bounds:?}"
        );
        if group_count == 1 {
            assert!(
                group_bounds.size.height >= px(50.) && group_bounds.size.height <= px(58.),
                "single group must use natural row size: {group_bounds:?}"
            );
            assert!(
                direct_bounds.size.height > group_bounds.size.height * 3.,
                "unused sidebar space must go to direct list"
            );
        } else {
            assert!(
                group_bounds.size.height
                    <= (group_bounds.size.height + direct_bounds.size.height) * 0.45,
                "group list exceeds 40% cap accounting for headers"
            );
        }
        assert!(window.find(button("account", directs[0])).visible());
        assert!(window.find(button("room", groups[0])).visible());
        // Native modal keeps the prior workspace visible and pins the
        // original unfiltered model indices, including all owned routes.
        window.click("command-palette", cx);
        assert!(view.read(cx).selection == Selection::Workspace);
        assert!(view.read(cx).command_palette.is_some());
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        assert!(window.find("command").visible());
        window.input("Direct assistant 01", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        let command = view.read(cx).command_palette.as_ref().unwrap().1.clone();
        assert_eq!(command.read(cx).matched_count(), 1);
        assert_eq!(command.read(cx).selected_index().unwrap().row, 5);
        window.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        assert!(view.read(cx).selection == Selection::Account(directs[0]));
        assert!(view.read(cx).command_palette.is_none());

        // Pointer confirm of a filtered group row: original index is after
        // all direct accounts, not the visible row 0.
        window.click("command-palette", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.input("Team 01", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        let command = view.read(cx).command_palette.as_ref().unwrap().1.clone();
        assert_eq!(command.read(cx).matched_count(), 1);
        let group_path = gpui_kit::component::IndexPath::new(5 + direct_count);
        assert_eq!(command.read(cx).selected_index(), Some(group_path));
        window.click(group_path, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        assert!(view.read(cx).selection == Selection::Room(groups[0]));
        assert!(view.read(cx).command_palette.is_none());

        // Native Escape clears text first, then dismisses the modal without
        // navigating or mutating the local workspace.
        window.click("command-palette", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.input("not a matching command", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        let command = view.read(cx).command_palette.as_ref().unwrap().1.clone();
        assert_eq!(command.read(cx).matched_count(), 0);
        window.press("escape", cx);
        assert!(view.read(cx).command_palette.is_some());
        assert!(command.read(cx).query(cx).is_empty());
        window.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        assert!(view.read(cx).command_palette.is_none());
        assert!(view.read(cx).selection == Selection::Room(groups[0]));
        assert_eq!(
            std::fs::read(view.read(cx).store.path()).unwrap(),
            persisted
        );
        window.click("workspace", cx);
        assert!(view.read(cx).selection == Selection::Workspace);
        window.click(button("account", directs[0]), cx);
        assert!(view.read(cx).selection == Selection::Account(directs[0]));
        crate::reveal_inspector_section(window, "dot-pane-Chat", cx);
        crate::open_inspector_section(window, "dot-pane-Chat", cx);
        let owned = view
            .read(cx)
            .data
            .rooms
            .iter()
            .find(|r| r.id == groups[0])
            .unwrap()
            .members[0];
        let snapshot = serde_json::to_value(&view.read(cx).data).unwrap();
        view.update(cx, |this, cx| {
            this.composer.update(cx, |input, cx| {
                input.set_value("Draft stays with the exact DM", window, cx)
            });
        });
        window.render_frame(cx);
        window.click("sidebar-collapse", cx);
        assert!(view.read(cx).sidebar_collapsed);
        assert!(window.find("sidebar-collapsed-rail").visible());
        assert_eq!(
            window.find("sidebar-collapsed-rail").bounds().size.width,
            px(60.)
        );
        assert!(window.try_find("sidebar-collapse").is_none());
        // Both physical disclosure buttons share one real focus handle and
        // one logical AX identifier. Keyboard activation must not lose the
        // focus when the old button is replaced by the other one.
        let disclosure = view.read(cx).sidebar_toggle_focus.clone();
        disclosure.focus(window, cx);
        window.render_frame(cx);
        assert!(disclosure.is_focused(window));
        window.press("enter", cx);
        assert!(!view.read(cx).sidebar_collapsed);
        assert!(window.find("sidebar-collapse").visible());
        assert!(
            disclosure.is_focused(window),
            "focus lost on keyboard expansion"
        );
        window.press("space", cx);
        assert!(view.read(cx).sidebar_collapsed);
        assert!(window.find("sidebar-expand").visible());
        assert!(
            disclosure.is_focused(window),
            "focus lost on keyboard collapse"
        );
        // The disclosure is only a normal tab stop, not a focus trap.
        window.press("tab", cx);
        assert!(!disclosure.is_focused(window));
        assert!(
            window.try_find(button("account", owned)).is_none(),
            "group-owned DM leaked into compact rail"
        );
        assert!(view.read(cx).selection == Selection::Account(directs[0]));
        assert_eq!(
            view.read(cx).composer.read(cx).value().as_ref(),
            "Draft stays with the exact DM"
        );
        window.click(button("room", groups[0]), cx);
        assert!(
            view.read(cx).selection == Selection::Account(directs[0]),
            "compact rail bypassed draft guard"
        );
        assert_eq!(
            view.read(cx).composer.read(cx).value().as_ref(),
            "Draft stays with the exact DM"
        );
        assert_eq!(
            serde_json::to_value(&view.read(cx).data).unwrap(),
            snapshot,
            "collapse and blocked navigation must not alter durable state"
        );
        view.update(cx, |this, cx| {
            this.composer
                .update(cx, |input, cx| input.set_value("", window, cx));
        });
        window.render_frame(cx);
        window.click(button("room", groups[0]), cx);
        assert!(view.read(cx).selection == Selection::Room(groups[0]));
        window.click(button("account", directs[0]), cx);
        assert!(view.read(cx).selection == Selection::Account(directs[0]));
        window.click("sidebar-prompts-open", cx);
        assert!(view.read(cx).workbench_tool.is_some());
        window.click("workbench-tool-close", cx);
        assert!(view.read(cx).workbench_tool.is_none());
        window.click("app-settings-open", cx);
        assert!(view.read(cx).app_settings_open);
        window.click(button("account", directs[0]), cx);
        assert!(!view.read(cx).app_settings_open);
    })
    .unwrap();
    cx.run_until_parked();
    let collapsed_image = cx
        .capture_screenshot(handle)
        .expect("native collapsed sidebar frame");
    if let Some(path) = std::env::var_os(format!("{env}_COLLAPSED")) {
        collapsed_image.save(path).unwrap();
    }
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("sidebar-expand", cx);
        assert!(!view.read(cx).sidebar_collapsed);
        assert!(window.try_find("sidebar-collapsed-rail").is_none());
        assert!(window.find("sidebar-collapse").visible());
        assert!(view.read(cx).selection == Selection::Account(directs[0]));
        crate::reveal_inspector_section(window, "dot-pane-Chat", cx);
        crate::open_inspector_section(window, "dot-pane-Chat", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let image = cx.capture_screenshot(handle).expect("native sidebar frame");
    assert!(image.pixels().any(|p| p.0 != image.get_pixel(0, 0).0));
    if let Some(path) = std::env::var_os(env) {
        image.save(path).unwrap();
    }
    println!(
        "Native sidebar logical {width}x{height}, physical {:?}",
        image.dimensions()
    );
    cx.update_window(handle, |_, window, cx| {
        let group_first = window.find(button("room", groups[0])).bounds();
        for _ in 0..5 {
            let item = window
                .find(button("account", *directs.last().unwrap()))
                .bounds();
            let list = window.find("sidebar-direct-list").bounds();
            let center = item.origin.y + item.size.height / 2.;
            if center >= list.origin.y && center < list.origin.y + list.size.height {
                break;
            }
            window.scroll(
                "sidebar-direct-list",
                ScrollDelta::Pixels(point(px(0.), px(-250.))),
                cx,
            );
        }
        assert!(
            window
                .find(button("account", *directs.last().unwrap()))
                .visible(),
            "last DM unreachable"
        );
        assert_eq!(
            window.find(button("room", groups[0])).bounds(),
            group_first,
            "direct scroll moved group list"
        );
        window.click(button("account", *directs.last().unwrap()), cx);
        assert!(view.read(cx).selection == Selection::Account(*directs.last().unwrap()));
        let direct_last = window
            .find(button("account", *directs.last().unwrap()))
            .bounds();
        for _ in 0..5 {
            let item = window
                .find(button("room", *groups.last().unwrap()))
                .bounds();
            let list = window.find("sidebar-group-list").bounds();
            let center = item.origin.y + item.size.height / 2.;
            if center >= list.origin.y && center < list.origin.y + list.size.height {
                break;
            }
            window.scroll(
                "sidebar-group-list",
                ScrollDelta::Pixels(point(px(0.), px(-250.))),
                cx,
            );
        }
        assert!(
            window
                .find(button("room", *groups.last().unwrap()))
                .visible(),
            "last group unreachable"
        );
        assert_eq!(
            window
                .find(button("account", *directs.last().unwrap()))
                .bounds(),
            direct_last,
            "group scroll moved direct list"
        );
        let item = window
            .find(button("room", *groups.last().unwrap()))
            .bounds();
        let list = window.find("sidebar-group-list").bounds();
        let center = item.origin.y + item.size.height / 2.;
        assert!(
            center >= list.origin.y && center < list.origin.y + list.size.height,
            "last group center clipped"
        );
        window.click(button("room", *groups.last().unwrap()), cx);
        assert!(view.read(cx).selection == Selection::Room(*groups.last().unwrap()));
        window.click("advanced-navigation", cx);
        assert!(window.find("slack-workspace").visible() && window.find("mcp-workspace").visible());
        assert!(window.find("local-search").visible());
        window.click("advanced-navigation", cx);
        assert!(window.try_find("slack-workspace").is_none());
        assert!(window.find("add").visible() && window.find("new-room").visible());
        assert!(view.read(cx).credentials.is_empty() && view.read(cx).busy.is_empty());
        // Only explicit persisted pins appear in the tile grid. Do not create
        // synthetic pins in production or duplicate them in the regular list.
        view.update(cx, |this, cx| {
            this.store
                .save_account_pin(&mut this.data, directs[0], true)
                .unwrap();
            if direct_count > 1 {
                this.store
                    .save_account_pin(&mut this.data, directs[1], true)
                    .unwrap();
                this.store
                    .save_account_pin(&mut this.data, directs[2], true)
                    .unwrap();
            }
            cx.notify();
        });
        window.render_frame(cx);
        for _ in 0..5 {
            window.scroll(
                "sidebar-direct-list",
                ScrollDelta::Pixels(point(px(0.), px(500.))),
                cx,
            );
        }
        let grid = window.find("sidebar-pinned-grid").bounds();
        let tile = window.find(button("account", directs[0])).bounds();
        assert!(
            tile.size.height >= px(90.)
                && tile.origin.y >= grid.origin.y
                && tile.origin.y + tile.size.height <= grid.origin.y + grid.size.height
        );
        if direct_count > 1 {
            let second = window.find(button("account", directs[1])).bounds();
            let third = window.find(button("account", directs[2])).bounds();
            let unpinned = window.find(button("account", directs[3])).bounds();
            assert!(tile.origin.x < second.origin.x && second.origin.x < third.origin.x);
            assert_eq!(tile.origin.y, second.origin.y);
            assert_eq!(tile.origin.y, third.origin.y);
            assert!(unpinned.origin.y >= grid.origin.y + grid.size.height);
            assert!(unpinned.size.height < px(60.));
        }
        window.click(button("account", directs[0]), cx);
        assert!(view.read(cx).selection == Selection::Account(directs[0]));
    })
    .unwrap();
    cx.run_until_parked();
    if let Some(path) = std::env::var_os(format!("{env}_PINNED")) {
        cx.capture_screenshot(handle).unwrap().save(path).unwrap();
    }
    cx.update_window(handle, |_, window, cx| {
        let group = *groups.last().unwrap();
        // Model fixture simulates an exact membership change; real UI routing
        // still must hide the pinned card and restore it after leaving.
        view.update(cx, |this, cx| {
            this.data.add_owned_member(group, directs[0]).unwrap();
            this.store.save(&this.data).unwrap();
            cx.notify();
        });
        window.render_frame(cx);
        assert!(window.try_find(button("account", directs[0])).is_none());
        if direct_count == 1 {
            assert!(window.try_find("sidebar-pinned-grid").is_none());
        }
        window.click("sidebar-collapse", cx);
        assert!(window.try_find(button("account", directs[0])).is_none());
        view.update(cx, |this, cx| {
            this.data.remove_owned_member(group, directs[0]).unwrap();
            this.store.save(&this.data).unwrap();
            cx.notify();
        });
        window.render_frame(cx);
        assert!(window.find(button("account", directs[0])).visible());
        window.click("sidebar-expand", cx);
        assert!(view.read(cx).data.is_account_pinned(directs[0]));
        assert!(window.find("sidebar-pinned-grid").visible());
        assert!(window.find(button("account", directs[0])).visible());
        view.update(cx, |this, cx| {
            this.store
                .save_account_pin(&mut this.data, directs[0], false)
                .unwrap();
            if direct_count > 1 {
                this.store
                    .save_account_pin(&mut this.data, directs[1], false)
                    .unwrap();
                this.store
                    .save_account_pin(&mut this.data, directs[2], false)
                    .unwrap();
            }
            cx.notify();
        });
        window.render_frame(cx);
        assert!(window.try_find("sidebar-pinned-grid").is_none());
        assert!(window.find(button("account", directs[0])).visible());
        assert!(
            window
                .find(button("account", directs[0]))
                .bounds()
                .size
                .height
                < px(60.)
        );
    })
    .unwrap();
}

// Real keyboard path from a freshly mounted workspace, no click-to-focus
// precondition. The only account and text values are entirely synthetic.
#[test]
fn startup_navigation_shortcut_focus_offscreen() {
    std::thread::Builder::new()
        .name("conclave-startup-shortcuts".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_startup_shortcuts)
        .unwrap()
        .join()
        .unwrap();
}
fn exercise_startup_shortcuts() {
    use gpui_kit::Focusable as _;
    use std::time::Duration;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let account = Account::new(
        "Offline fixture",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    let id = account.id;
    data.add_account(account).unwrap();
    store.save(&data).unwrap();
    let expected = std::fs::read(store.path()).unwrap();
    let captured = Rc::new(RefCell::new(None::<Entity<View>>));
    let output = captured.clone();
    let mut cx = gpui_kit::HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(gpui_kit::assets::Assets),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(gpui_kit::init);
    cx.update(super::bind_navigation_keys);
    let opening = cx.update(move |app| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Default::default(),
                    size: size(px(1024.), px(768.)),
                })),
                focus: false,
                show: false,
                ..Default::default()
            },
            app,
            move |w, app| {
                let view = app.new(move |cx| View::new(store, data, w, cx));
                *output.borrow_mut() = Some(view.clone());
                view
            },
        )
    });
    cx.run_until_parked();
    let window = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = captured.borrow_mut().take().unwrap();

    cx.update_window(window, |_, w, app| {
        w.render_frame(app);
        assert!(view.read(app).selection == Selection::Workspace);
        assert!(view.read(app).shortcut_focus.is_focused(w));
        w.press("ctrl-k", app);
        assert!(view.read(app).command_palette.is_some());
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, w, app| {
        w.render_frame(app);
        let state = view.read(app).command_palette.as_ref().unwrap().1.clone();
        assert!(state.read(app).focus_handle(app).is_focused(w));
        assert!(!view.read(app).shortcut_focus.is_focused(w));
    })
    .unwrap();
    let shot = cx
        .capture_screenshot(window)
        .expect("real WGPU startup keyboard palette");
    assert!(shot.pixels().any(|p| p.0 != shot.get_pixel(0, 0).0));
    if let Some(path) = std::env::var_os("CONCLAVE_STARTUP_PALETTE_SCREENSHOT") {
        shot.save(path).unwrap();
    }
    cx.update_window(window, |_, w, app| w.press("escape", app))
        .unwrap();
    cx.run_until_parked();
    cx.advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    cx.update_window(window, |_, w, app| {
        w.render_frame(app);
        assert!(view.read(app).command_palette.is_none());
        assert!(view.read(app).shortcut_focus.is_focused(w));
        w.press("ctrl-shift-p", app);
        assert!(view.read(app).command_palette.is_some());
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, w, app| w.press("escape", app))
        .unwrap();
    cx.advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    cx.update_window(window, |_, w, app| {
        w.render_frame(app);
        assert!(view.read(app).shortcut_focus.is_focused(w));
        w.press("ctrl-shift-f", app);
        assert!(view.read(app).selection == Selection::Search);
        w.render_frame(app);
        let search = view.read(app).search_query.read(app).focus_handle(app);
        assert!(search.is_focused(w));
        w.input("synthetic search", app);
        assert_eq!(
            view.read(app).search_query.read(app).value().as_ref(),
            "synthetic search"
        );
        w.press("ctrl-k", app);
        assert!(view.read(app).command_palette.is_some());
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, w, app| w.press("escape", app))
        .unwrap();
    cx.advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    cx.update_window(window, |_, w, app| {
        w.render_frame(app);
        assert!(
            view.read(app)
                .search_query
                .read(app)
                .focus_handle(app)
                .is_focused(w)
        );
        assert_eq!(
            view.read(app).search_query.read(app).value().as_ref(),
            "synthetic search"
        );
        // Remove the focused search input through a route transition. The
        // nearest surviving application ancestor (not a modal) gets focus.
        view.update(app, |v, cx| v.navigate(Selection::Workspace, w, cx));
        w.render_frame(app);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, w, app| {
        w.render_frame(app);
        assert!(view.read(app).shortcut_focus.is_focused(w));
        w.click(SharedString::from(format!("account-{id}")), app);
        assert!(view.read(app).selection == Selection::Account(id));
        let composer = view.read(app).composer.read(app).focus_handle(app);
        composer.focus(w, app);
        w.render_frame(app);
        w.input("keep this exact draft", app);
        for shortcut in ["ctrl-k", "ctrl-shift-p", "ctrl-shift-f"] {
            w.press(shortcut, app);
            assert!(view.read(app).command_palette.is_none());
            assert!(view.read(app).selection == Selection::Account(id));
            assert!(composer.is_focused(w));
            assert_eq!(
                view.read(app).composer.read(app).value().as_ref(),
                "keep this exact draft"
            );
        }
        assert_eq!(
            std::fs::read(view.read(app).store.path()).unwrap(),
            expected
        );
        assert!(view.read(app).busy.is_empty());
    })
    .unwrap();
}

// Native AppShell composition across local scopes. No credentials, remote
// profiles, account discovery, or network actions. Dialog activation is by
// keyboard so that focus restoration is measured against its actual opener.
#[test]
fn native_appshell_scope_transition_and_dialog_focus() {
    for (width, height) in [(1440., 900.), (1024., 768.)] {
        std::thread::Builder::new()
            .name(format!("appshell-scope-{width}"))
            .stack_size(64 * 1024 * 1024)
            .spawn(move || exercise_appshell_scope(width, height))
            .unwrap()
            .join()
            .unwrap();
    }
}

fn exercise_appshell_scope(width: f32, height: f32) {
    use conclave::{Delivery, Message, Role, RoomMode};
    use gpui_kit::{Role as AxRole, test::TestQueryExt as _};
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let direct = Account::new(
        "Synthetic direct",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    let direct_id = direct.id;
    data.add_account(direct).unwrap();
    let member = Account::new(
        "Synthetic group member",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    let member_id = member.id;
    data.add_account(member).unwrap();
    let room = data
        .create_owned_room("Synthetic group", vec![member_id], RoomMode::Manual)
        .unwrap();
    let message = Message::new(
        Role::Assistant,
        "Synthetic private local transcript".into(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    let message_id = message.id;
    data.append(direct_id, message).unwrap();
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
                    size: size(px(width), px(height)),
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
    let dm = SharedString::from(format!("account-{direct_id}"));
    let group = SharedString::from(format!("room-{room}"));
    let owned = SharedString::from(format!("account-{member_id}"));
    let old = SharedString::from(format!("chat-message-{message_id}"));
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click(dm.clone(), cx);
        if !view.read(cx).inspector {
            w.click("toggle-inspector", cx);
        }
        assert!(view.read(cx).selection == Selection::Account(direct_id));
        assert!(w.find("conversation-composer").visible());
        assert!(w.find(old.clone()).visible());
        assert!(w.find("workbench-scroll").visible());
        assert_eq!(
            w.within("workbench-tabs")
                .find_all_by_role(AxRole::Tab)
                .len(),
            3
        );
        for (ix, label) in ["Overview", "Memory", "Pages"].into_iter().enumerate() {
            let tab = w.within("workbench-tabs").find(ix);
            assert_eq!(tab.role(), Some(AxRole::Tab));
            assert_eq!(tab.label(), Some(label));
        }
        w.click("workbench-category-Overview", cx);
        crate::reveal_inspector_section(w, "dot-pane-Chat", cx);
        crate::open_inspector_section(w, "dot-pane-Chat", cx);
        assert!(w.find("dot-watch").visible());
        w.click("app-settings-open", cx);
        w.render_frame(cx);
        assert!(view.read(cx).app_settings_open);
        assert!(w.find("app-settings-back").visible());
        assert!(crate::app_settings::has_settings_page(w, "Overview"));
        // Actual rendered UI removal, not mere application-state flags:
        // neither composer, transcript, old inspector heading nor its body
        // and controls are reachable while settings replaces the center.
        for id in [
            "conversation-header",
            "conversation-composer",
            "conversation-composer-frame",
            "workbench-tabs",
            "workbench-category-Overview",
            "workbench-category-Memory",
            "workbench-category-Pages",
            "workbench-scroll",
            "close-workbench",
            "dot-watch",
            "dot-pane-Chat",
        ] {
            assert!(
                w.try_find(id).is_none(),
                "stale direct control {id} in Settings"
            );
        }
        assert!(w.try_find(old.clone()).is_none());
        assert!(w.find(dm.clone()).visible());
        assert!(w.find(group.clone()).visible());
        assert!(w.try_find(owned.clone()).is_none());
        w.click(group.clone(), cx);
        assert!(view.read(cx).selection == Selection::Room(room));
        assert!(!view.read(cx).app_settings_open);
        assert!(w.try_find("app-settings-back").is_none());
        assert!(w.find("conversation-composer").visible());
        assert!(w.try_find(old.clone()).is_none());
        assert!(w.find("workbench-scroll").visible());
        let tabs = w.within("workbench-tabs").find_all_by_role(AxRole::Tab);
        assert_eq!(tabs.len(), 2, "group inspector must not expose direct tabs");
        assert_eq!(
            w.within("workbench-tabs").find(0usize).label(),
            Some("Coordination")
        );
        assert_eq!(
            w.within("workbench-tabs").find(1usize).label(),
            Some("Workspace")
        );
        for id in [
            "workbench-category-Memory",
            "workbench-category-Pages",
            "dot-pane-Chat",
            "dot-pane-Settings",
            "dot-watch",
            "dot-library-read",
            "dot-memory-count",
            "pin-account",
            "direct-search-toggle",
        ] {
            assert!(
                w.try_find(id).is_none(),
                "direct control {id} in group scope"
            );
        }
        assert!(w.find("room-dispatch-section").visible());
        w.click("workbench-category-Workspace", cx);
        assert_eq!(
            w.within("workbench-tabs").find(1usize).selected(),
            Some(true)
        );
        assert!(w.try_find("dot-watch").is_none());
        w.click("workbench-category-Overview", cx);
        assert_eq!(
            w.within("workbench-tabs").find(0usize).selected(),
            Some(true)
        );
    })
    .unwrap();
    // Open each dialog by real keyboard traversal, not a direct callback.
    // Reusing the disclosure's tracked focus only sets a known starting
    // point; Tab must reach the actual rendered opener and Enter opens it.
    for (opener, title, body) in [
        (
            "sidebar-prompts-open",
            "Prompt library",
            "workbench-tool-dialog",
        ),
        ("add", "New bot", "add-bot-dialog"),
    ] {
        cx.update_window(handle, |_, w, cx| {
            view.read(cx).sidebar_toggle_focus.clone().focus(w, cx);
            w.render_frame(cx);
            for _ in 0..24 {
                if w.find(opener).focused() == Some(true) {
                    break;
                }
                w.press("tab", cx);
            }
            let control = w.find(opener);
            assert_eq!(control.role(), Some(AxRole::Button));
            assert_eq!(control.focused(), Some(true), "Tab did not reach {opener}");
            w.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.find(body).visible());
            let dialogs = w.find_all_by_role(AxRole::Dialog);
            assert_eq!(dialogs.len(), 1, "one semantic modal");
            assert_eq!(dialogs[0].label(), Some(title));
            assert_ne!(
                w.find(opener).focused(),
                Some(true),
                "modal must take keyboard focus"
            );
            w.press("escape", cx);
        })
        .unwrap();
        cx.advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(
                w.try_find(body).is_none(),
                "modal body still mounted after Escape"
            );
            assert!(w.find_all_by_role(AxRole::Dialog).is_empty());
            assert_eq!(
                w.find(opener).focused(),
                Some(true),
                "focus did not return to {opener}"
            );
            assert!(view.read(cx).workbench_tool.is_none());
            assert!(view.read(cx).add_dialog.is_none());
            assert!(view.read(cx).selection == Selection::Room(room));
            assert!(w.find("conversation-composer").visible());
            assert!(w.find("room-dispatch-section").visible());
            assert!(w.try_find(old.clone()).is_none());
            assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
            assert!(view.read(cx).credentials.is_empty());
            assert!(view.read(cx).busy.is_empty());
        })
        .unwrap();
    }
    println!("Native AppShell scopes and semantic dialog focus restored at {width}x{height}");
}

#[test]
fn session_text_drafts_exact_routes_offscreen() {
    std::thread::Builder::new()
        .name("conclave-kept-drafts".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_session_text_drafts)
        .unwrap()
        .join()
        .unwrap();
}
fn exercise_session_text_drafts() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let mut ids = Vec::new();
    for name in ["Alpha", "Beta", "Gamma", "Delta"] {
        let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some(format!("profile-{name}"));
        a.remote_room = Some(format!("room-{name}"));
        ids.push(a.id);
        data.add_account(a).unwrap();
    }
    let (a, b) = (ids[0], ids[1]);
    let room = data
        .create_owned_room(
            "Offline group",
            vec![ids[2], ids[3]],
            conclave::RoomMode::Manual,
        )
        .unwrap();
    store.save(&data).unwrap();
    let initial = std::fs::read(store.path()).unwrap();
    let captured = Rc::new(RefCell::new(None::<Entity<View>>));
    let output = captured.clone();
    let mut cx = gpui_kit::HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(gpui_kit::assets::Assets),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(gpui_kit::init);
    let opening = cx.update(move |app| {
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
            app,
            move |w, app| {
                let view = app.new(move |cx| View::new(store, data, w, cx));
                *output.borrow_mut() = Some(view.clone());
                view
            },
        )
    });
    cx.run_until_parked();
    let handle = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = captured.borrow_mut().take().unwrap();
    let account = |id| SharedString::from(format!("account-{id}"));
    cx.update_window(handle, |_, w, app| {
        // Local synthetic keys only to test the exact credential pin. No
        // provider operation or clock advancement is performed.
        view.update(app, |v, cx| {
            for (i, id) in ids.iter().enumerate() {
                v.credentials.set(*id, format!("fixture-only-{i}")).unwrap();
            }
            cx.notify();
        });
        w.render_frame(app);
        w.click(account(a), app);
        view.update(app, |v, cx| {
            v.composer
                .update(cx, |i, cx| i.set_value("Private A", w, cx))
        });
        w.render_frame(app);
        w.click(account(b), app);
        assert!(view.read(app).selection == Selection::Account(a));
        // Attachment-bearing draft not eligible for Keep.
        view.update(app, |v, cx| {
            v.dot_files_input.update(cx, |i, cx| {
                i.set_value("/fixture | text.txt | text/plain", w, cx)
            })
        });
        w.render_frame(app);
        assert_eq!(w.find("keep-text-draft").disabled(), Some(true));
        view.update(app, |v, cx| {
            v.dot_files_input.update(cx, |i, cx| i.set_value("", w, cx))
        });
        w.render_frame(app);
        w.click("keep-text-draft", app);
        let da = view.read(app).kept_drafts.entries()[0].id();
        assert!(view.read(app).composer.read(app).value().is_empty());
        w.click(account(b), app);
        assert!(view.read(app).selection == Selection::Account(b));
        assert!(view.read(app).composer.read(app).value().is_empty());
        w.click("kept-drafts-toggle", app);
        let restore_a = SharedString::from(format!("restore-draft-{da}"));
        assert_eq!(w.find(restore_a.clone()).disabled(), Some(true));
        view.update(app, |v, cx| {
            v.composer
                .update(cx, |i, cx| i.set_value("Private B", w, cx))
        });
        w.render_frame(app);
        w.click("keep-text-draft", app);
        assert_eq!(view.read(app).kept_drafts.entries().len(), 2);
        w.click(account(a), app);
        w.render_frame(app);
        assert_ne!(w.find(restore_a.clone()).disabled(), Some(true));
        w.click(restore_a, app);
        assert_eq!(
            view.read(app).composer.read(app).value().as_ref(),
            "Private A"
        );
        assert_eq!(view.read(app).kept_drafts.entries().len(), 1);
        assert!(view.read(app).restored_draft.is_some());
        assert_eq!(std::fs::read(view.read(app).store.path()).unwrap(), initial);
        // Rotate and restore the same secret: active restored draft remains
        // quarantined; every composer-dependent send is rejected before any IO.
        view.update(app, |v, cx| {
            let mut candidate = v.credentials.clone();
            let accounts = v.data.accounts.clone();
            candidate.set(a, "fixture-rotated".into()).unwrap();
            v.install_credential_map(candidate, &accounts).unwrap();
            let mut candidate = v.credentials.clone();
            candidate.set(a, "fixture-only-0".into()).unwrap();
            v.install_credential_map(candidate, &accounts).unwrap();
            assert!(v.restored_draft_stale());
            v.send_account(a, w, cx);
            v.send_dot_files(a, w, cx);
            assert!(v.image_send_pin(a, cx).is_none());
            assert!(v.data.messages(a).is_empty());
            assert!(v.busy.is_empty());
        });
        w.render_frame(app);
        assert_eq!(w.find("send").disabled(), Some(true));
        w.click("discard-stale-text-draft", app);
        assert!(view.read(app).composer.read(app).value().is_empty());
        // Group text may be retained only with no selected chips. Disable
        // automatic observer immediately, before leaving this local fixture.
        w.click(SharedString::from(format!("room-{room}")), app);
        view.update(app, |v, cx| {
            v.group_watch = None;
            v.composer
                .update(cx, |i, cx| i.set_value("@Gamma private group", w, cx));
        });
        w.render_frame(app);
        w.click("keep-text-draft", app);
        let dg = view
            .read(app)
            .kept_drafts
            .entries()
            .iter()
            .find(|d| d.pin().target() == conclave::local_drafts::DraftTarget::Group(room))
            .unwrap()
            .id();
        w.click(account(a), app);
        w.click(SharedString::from(format!("room-{room}")), app);
        view.update(app, |v, cx| {
            v.group_watch = None;
            cx.notify();
        });
        w.render_frame(app);
        w.click(SharedString::from(format!("restore-draft-{dg}")), app);
        assert_eq!(
            view.read(app).composer.read(app).value().as_ref(),
            "@Gamma private group"
        );
        // Membership cannot change under an active text draft.
        view.update(app, |v, cx| v.change_group_member(room, a, true, cx));
        assert!(view.read(app).data.require_direct_owner(a).is_ok());
        w.click("keep-text-draft", app);
        view.update(app, |v, cx| {
            v.change_group_member(room, b, true, cx);
            v.change_group_member(room, b, false, cx);
            assert!(v.kept_drafts.entries().iter().all(|d| d.quarantined()));
            assert!(v.busy.is_empty());
            assert!(v.data.rooms[0].messages.is_empty());
        });
        assert!(view.read(app).composer.read(app).value().is_empty());
    })
    .unwrap();
    let image = cx
        .capture_screenshot(handle)
        .expect("actual retained draft WGPU frame");
    assert!(image.pixels().any(|p| p.0 != image.get_pixel(0, 0).0));
}

// Native profile roster controls. All profiles and credential bytes below
// are synthetic local fixtures; only the local review/cancel path is
// activated. Actual reviewed POST is separately tested on loopback.
#[test]
fn native_other_profile_runtime_local_review_viewports() {
    for (width, height) in [(1440., 900.), (1024., 768.)] {
        std::thread::Builder::new()
            .name(format!("other-profile-runtime-{width}"))
            .stack_size(64 * 1024 * 1024)
            .spawn(move || exercise_other_profile_runtime(width, height))
            .unwrap()
            .join()
            .unwrap();
    }
}
fn reveal_other_profile_runtime_control(
    window: &mut gpui_kit::Window,
    id: impl Into<gpui_kit::ElementId>,
    cx: &mut gpui_kit::App,
) {
    use gpui_kit::{InputEvent, MouseMoveEvent, ScrollDelta, ScrollEvent, point};
    let id = id.into();
    let mut previous = None;
    for _ in 0..24 {
        window.render_frame(cx);
        let target = window.find(id.clone());
        let scroll = window.find("workbench-scroll").bounds();
        let viewport = window.viewport_size();
        let center = target.bounds().center();
        // Intersect the actual scroll host with the visible window. A
        // registered offscreen child is not a reachable pointer target.
        let top = if scroll.origin.y > px(0.) {
            scroll.origin.y
        } else {
            px(0.)
        };
        let bottom = if scroll.origin.y + scroll.size.height < viewport.height {
            scroll.origin.y + scroll.size.height
        } else {
            viewport.height
        };
        let left = if scroll.origin.x > px(0.) {
            scroll.origin.x
        } else {
            px(0.)
        };
        let right = if scroll.origin.x + scroll.size.width < viewport.width {
            scroll.origin.x + scroll.size.width
        } else {
            viewport.width
        };
        assert!(
            bottom - top > px(4.) && right - left > px(4.),
            "inspector scroll host is not pointer-reachable: {scroll:?}, window {viewport:?}"
        );
        if target.visible()
            && center.y >= top + px(2.)
            && center.y <= bottom - px(2.)
            && center.x >= left + px(2.)
            && center.x <= right - px(2.)
        {
            return;
        }
        // Fixed +/-120px can overshoot on a compact measured viewport,
        // especially after review-body insertion/removal reflows the rows.
        // Aim at the measured visible viewport midpoint instead.
        let delta = (top + bottom) / 2. - center.y;
        if previous == Some(center) {
            // The host-center wheel can land over an interactive descendant
            // (e.g. a nested input). Dispatch the same real pointer wheel
            // at the scroll host's edge padding, away from row controls.
            // This is not a programmatic scroll offset or a direct callback.
            let position = point(left + px(2.), (top + bottom) / 2.);
            let modifiers = window.modifiers();
            window.dispatch_event(
                MouseMoveEvent {
                    position,
                    pressed_button: None,
                    modifiers,
                }
                .to_platform_input(),
                cx,
            );
            window.render_frame(cx);
            window.dispatch_event(
                ScrollEvent {
                    position,
                    delta: ScrollDelta::Pixels(point(px(0.), delta)),
                    modifiers,
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
            window.render_frame(cx);
        } else {
            window.scroll(
                "workbench-scroll",
                ScrollDelta::Pixels(point(px(0.), delta)),
                cx,
            );
        }
        previous = Some(center);
    }
    let target = window.find(id.clone());
    panic!(
        "inspector target center not reachable: {id:?}, target {:?} visible={}, host {:?}, window {:?}",
        target.bounds(),
        target.visible(),
        window.find("workbench-scroll").bounds(),
        window.viewport_size()
    );
}
fn exercise_other_profile_runtime(width: f32, height: f32) {
    use conclave::dot::parse_profile;
    use gpui_kit::Role as AxRole;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let account = Account::new(
        "Synthetic owner",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    let id = account.id;
    data.add_account(account).unwrap();
    let alias = Account::new(
        "Synthetic alias",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    let alias_id = alias.id;
    data.add_account(alias).unwrap();
    let paused=parse_profile(&serde_json::json!({"id":"fixture-paused","display_name":"Paused Dot","messaging_room_id":"fixture-paused-room","is_paused":true})).unwrap();
    let running=parse_profile(&serde_json::json!({"id":"fixture-running","display_name":"Running Dot","messaging_room_id":"fixture-running-room","is_paused":false})).unwrap();
    let unknown=parse_profile(&serde_json::json!({"id":"fixture-unknown","display_name":"Unknown Dot","messaging_room_id":"fixture-unknown-room"})).unwrap();
    let pinned=parse_profile(&serde_json::json!({"id":"fixture-pinned","display_name":"Pinned Dot","messaging_room_id":"fixture-pinned-room","is_paused":false})).unwrap();
    data.choose_dot(alias_id, &pinned).unwrap();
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
                    size: size(px(width), px(height)),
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
    let action = |suffix: &str| SharedString::from(format!("review-runtime-profile-{suffix}"));
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            // Synthetic session credential only, no selected remote route for
            // owner so no watcher/auto refresh; do not click any HTTP action.
            v.credentials
                .set(id, "synthetic-other-profile-token".into())
                .unwrap();
            v.dots.insert(
                id,
                vec![
                    running.clone(),
                    paused.clone(),
                    unknown.clone(),
                    pinned.clone(),
                ],
            );
            // The other local account has an existing selected route; its
            // synthetic roster is display-only and no credentials are set.
            v.dots
                .insert(alias_id, vec![pinned.clone(), running.clone()]);
            cx.notify();
        });
        w.render_frame(cx);
        w.click(SharedString::from(format!("account-{id}")), cx);
        if !view.read(cx).inspector {
            w.click("toggle-inspector", cx);
        }
        crate::open_inspector_section(w, "dot-pane-Dots", cx);
        assert!(view.read(cx).selection == Selection::Account(id));
        assert!(
            view.read(cx)
                .data
                .account(id)
                .unwrap()
                .remote_profile
                .is_none()
        );
        assert_eq!(
            w.find(action("fixture-running")).role(),
            Some(AxRole::Button)
        );
        assert_eq!(
            w.find(action("fixture-running")).label(),
            Some("Running Dot: Review pause")
        );
        assert_eq!(
            w.find(action("fixture-paused")).label(),
            Some("Paused Dot: Review resume")
        );
        assert_eq!(w.find(action("fixture-unknown")).disabled(), Some(true));
        assert_eq!(w.find(action("fixture-pinned")).disabled(), Some(true));
        // A profile's actions are descendants of that same stable row,
        // rather than a detached parallel list of destructive actions.
        let row_id =
            gpui_kit::ElementId::from(SharedString::from("dot-profile-row-fixture-running"));
        assert_eq!(w.find("dot-fixture-running").selected(), Some(false));
        for action_id in [
            "dot-fixture-running",
            "review-runtime-profile-fixture-running",
            "review-delete-profile-fixture-running",
        ] {
            assert!(
                w.find(action_id).path().contains(&row_id),
                "wrong row for {action_id}"
            );
        }
        let stale_row = view
            .read(cx)
            .other_profile_runtime_row_pin(id, &running)
            .unwrap();
        reveal_other_profile_runtime_control(w, action("fixture-running"), cx);
        w.click(action("fixture-running"), cx);
        let draft = view.read(cx).other_profile_runtime_draft.as_ref().unwrap();
        assert_eq!(draft.before().id, "fixture-running");
        assert_eq!(draft.before().room, "fixture-running-room");
        assert!(draft.desired_paused());
        reveal_other_profile_runtime_control(w, "other-profile-runtime-confirm", cx);
        assert!(w.find("other-profile-runtime-review").visible());
        assert_ne!(
            w.find("other-profile-runtime-confirm").disabled(),
            Some(true)
        );
        assert_eq!(
            w.find("other-profile-runtime-confirm").label(),
            Some("Pause reviewed Dot")
        );
        // Replace review A directly with B; the old painted Pause,
        // Cancel and row preview cannot consume/replace Resume B.
        let stale_a = view.read(cx).other_profile_runtime_review_pin().unwrap();
        reveal_other_profile_runtime_control(w, action("fixture-paused"), cx);
        w.click(action("fixture-paused"), cx);
        view.update(cx, |v, cx| {
            let fresh = v.other_profile_runtime_review_pin().unwrap();
            assert!(fresh != stale_a);
            v.apply_other_profile_runtime(&stale_a, w, cx);
            v.discard_other_profile_runtime(&stale_a, w, cx);
            v.preview_other_profile_runtime(&stale_row, w, cx);
            assert!(v.other_profile_runtime_review_pin().as_ref() == Some(&fresh));
            assert_eq!(v.other_runtime_fixture_attempts, 0);
            assert!(v.busy.is_empty());
            assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
        });
        // Compact inspector wraps Cancel onto the next row.
        w.render_frame(cx);
        reveal_other_profile_runtime_control(w, "other-profile-runtime-cancel", cx);
        w.click("other-profile-runtime-cancel", cx);
        assert!(view.read(cx).other_profile_runtime_draft.is_none());
        reveal_other_profile_runtime_control(w, action("fixture-paused"), cx);
        w.click(action("fixture-paused"), cx);
        let draft = view.read(cx).other_profile_runtime_draft.as_ref().unwrap();
        assert_eq!(draft.before().id, "fixture-paused");
        assert!(!draft.desired_paused());
        reveal_other_profile_runtime_control(w, "other-profile-runtime-confirm", cx);
        assert_eq!(
            w.find("other-profile-runtime-confirm").label(),
            Some("Resume reviewed Dot")
        );
    })
    .unwrap();
    cx.run_until_parked();
    if let Some(path) = std::env::var_os(if width > 1300. {
        "CONCLAVE_OTHER_PROFILE_STANDARD_SCREENSHOT"
    } else {
        "CONCLAVE_OTHER_PROFILE_COMPACT_SCREENSHOT"
    }) {
        cx.capture_screenshot(handle).unwrap().save(path).unwrap();
    }
    cx.update_window(handle, |_, w, cx| {
        // Change away and back without an intermediate rendered frame: the
        // credential generation, not just byte equality, invalidates review.
        view.update(cx, |v, cx| {
            v.credentials
                .set(id, "synthetic-changed-token".into())
                .unwrap();
            v.credentials
                .set(id, "synthetic-other-profile-token".into())
                .unwrap();
            cx.notify();
        });
        w.render_frame(cx);
        assert!(view.read(cx).other_profile_runtime_draft.is_none());
        assert!(w.try_find("other-profile-runtime-confirm").is_none());
        reveal_other_profile_runtime_control(w, action("fixture-running"), cx);
        w.click(action("fixture-running"), cx);
        assert!(view.read(cx).other_profile_runtime_draft.is_some());
        // A local roster state update similarly invalidates instead of
        // reusing the opposite-direction review.
        view.update(cx, |v, cx| {
            v.dots
                .get_mut(&id)
                .unwrap()
                .iter_mut()
                .find(|row| row.id == "fixture-running")
                .unwrap()
                .paused = Some(true);
            cx.notify();
        });
        w.render_frame(cx);
        assert!(view.read(cx).other_profile_runtime_draft.is_none());
        assert!(w.try_find("other-profile-runtime-confirm").is_none());
        reveal_other_profile_runtime_control(w, action("fixture-paused"), cx);
        w.click(action("fixture-paused"), cx);
        assert!(view.read(cx).other_profile_runtime_draft.is_some());
        w.click(SharedString::from(format!("account-{alias_id}")), cx);
        assert!(view.read(cx).other_profile_runtime_draft.is_none());
        assert!(w.try_find("other-profile-runtime-review").is_none());
        crate::open_inspector_section(w, "dot-pane-Dots", cx);
        assert_eq!(w.find("dot-fixture-pinned").selected(), Some(true));
        assert!(
            w.find("dot-fixture-pinned")
                .label()
                .unwrap()
                .contains("selected")
        );
        assert_eq!(w.find("dot-fixture-running").selected(), Some(false));
        assert!(w.try_find("review-delete-profile-fixture-pinned").is_none());
        assert!(
            w.try_find("review-runtime-profile-fixture-pinned")
                .is_none()
        );
        assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
        assert!(
            view.read(cx)
                .data
                .account(id)
                .unwrap()
                .remote_profile
                .is_none()
        );
        assert!(view.read(cx).busy.is_empty());
        assert!(!view.read(cx).other_profile_runtime_in_flight);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.click(SharedString::from(format!("account-{id}")), cx);
        if !view.read(cx).inspector {
            w.click("toggle-inspector", cx);
        }
        crate::open_inspector_section(w, "dot-pane-Dots", cx);
        reveal_other_profile_runtime_control(w, action("fixture-paused"), cx);
        w.click(action("fixture-paused"), cx);
        assert!(view.read(cx).other_profile_runtime_review_pin().is_some());
        reveal_other_profile_runtime_control(w, "other-profile-runtime-confirm", cx);
        // Every native test operation is hard-cancelled before Adapter.
        w.click("other-profile-runtime-confirm", cx);
        let v = view.read(cx);
        assert_eq!(v.other_runtime_fixture_attempts, 1);
        assert_eq!(
            v.other_runtime_fixture_last.as_ref(),
            Some(&("fixture-paused".into(), false))
        );
        assert!(v.other_profile_runtime_draft.is_none());
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let v = view.read(cx);
        assert!(v.busy.is_empty());
        assert!(!v.other_profile_runtime_in_flight);
        assert!(v.other_profile_runtime_draft.is_none());
        assert!(v.data.account(id).unwrap().remote_profile.is_none());
        assert!(
            v.data.account(alias_id).unwrap().remote_profile.as_deref() == Some("fixture-pinned")
        );
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
    })
    .unwrap();
}

// Explicit verified history button remains isolated to direct Dot chat with
// selected route and session credential. No credential is installed in this
// native fixture; actual authenticated request shape is tested on loopback.
#[test]
fn native_verified_history_direct_scope_guards() {
    for (width, height) in [(1440., 900.), (1024., 768.)] {
        std::thread::Builder::new()
            .name(format!("verified-history-{width}"))
            .stack_size(64 * 1024 * 1024)
            .spawn(move || exercise_verified_history_guards(width, height))
            .unwrap()
            .join()
            .unwrap();
    }
}
fn exercise_verified_history_guards(width: f32, height: f32) {
    use gpui_kit::Role as AxRole;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let account = Account::new(
        "Synthetic direct",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    let id = account.id;
    data.add_account(account).unwrap();
    let p=conclave::dot::parse_profile(&serde_json::json!({"id":"fixture-aeon","display_name":"Fixture","messaging_room_id":"fixture-room","status":"active"})).unwrap();
    data.choose_dot(id, &p).unwrap();
    let group_member = Account::new(
        "Group member",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    let mid = group_member.id;
    data.add_account(group_member).unwrap();
    let room = data
        .create_owned_room("Synthetic group", vec![mid], conclave::RoomMode::Manual)
        .unwrap();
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
                    size: size(px(width), px(height)),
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
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click(SharedString::from(format!("account-{id}")), cx);
        if !view.read(cx).inspector {
            w.click("toggle-inspector", cx);
        }
        crate::open_inspector_section(w, "dot-pane-Chat", cx);
        let control = w.find("dot-verified-history");
        assert_eq!(control.role(), Some(AxRole::Button));
        assert_eq!(control.label(), Some("Verify room & read recent history"));
        assert_eq!(control.disabled(), Some(true));
        let scroll = w.find("workbench-scroll").bounds();
        for _ in 0..18 {
            let target = w.find("dot-verified-history").bounds();
            let center = target.center().y;
            if center >= scroll.origin.y + px(2.)
                && center <= scroll.origin.y + scroll.size.height - px(2.)
            {
                break;
            }
            w.scroll(
                "workbench-scroll",
                gpui_kit::ScrollDelta::Pixels(gpui_kit::point(
                    px(0.),
                    px(if center < scroll.origin.y {
                        120.
                    } else {
                        -120.
                    }),
                )),
                cx,
            );
        }
        // Actual disabled-button pointer click must start no transport.
        w.click("dot-verified-history", cx);
        assert!(view.read(cx).busy.is_empty());
        assert!(view.read(cx).credentials.is_empty());
        assert!(view.read(cx).dot_watch.is_none());
        for (button, label) in [
            ("dot-live", "Observe SSE"),
            ("dot-celsius-live", "Observe Celsius"),
        ] {
            for _ in 0..18 {
                let target = w.find(button).bounds();
                let center = target.center().y;
                if center >= scroll.origin.y + px(2.)
                    && center <= scroll.origin.y + scroll.size.height - px(2.)
                {
                    break;
                }
                w.scroll(
                    "workbench-scroll",
                    gpui_kit::ScrollDelta::Pixels(gpui_kit::point(
                        px(0.),
                        px(if center < scroll.origin.y {
                            120.
                        } else {
                            -120.
                        }),
                    )),
                    cx,
                );
            }
            let control = w.find(button);
            assert_eq!(control.role(), Some(AxRole::Button));
            assert_eq!(control.label(), Some(label));
            assert_eq!(control.disabled(), Some(true));
            w.click(button, cx);
            assert!(view.read(cx).dot_live.is_none());
        }
        // The profile diagnostic is explicit and independent of the roster.
        crate::open_inspector_section(w,"dot-pane-Dots",cx);
        let control=w.find("inspect-dot-primary");
        assert_eq!(control.role(),Some(AxRole::Button));
        assert_eq!(control.label(),Some("Inspect primary Dot (read only)"));
        assert_eq!(control.disabled(),Some(true));
        crate::reveal_inspector_section(w,"inspect-dot-primary",cx);
        w.click("inspect-dot-primary",cx);
        assert!(view.read(cx).dot_primary_pending.is_none());
        assert!(view.read(cx).dot_primary_observed.is_none());
        assert!(view.read(cx).busy.is_empty());
        // Pure typed local fixture only: never click enabled network action.
        view.update(cx,|v,cx|{
            v.credentials.set(id,"synthetic-primary-token".into()).unwrap();
            let account=v.data.account(id).unwrap();
            let observed=conclave::dot_primary::primary_observation_for_desktop_fixture(
                account,"synthetic-primary-token",
                &serde_json::json!({"selection":{"available":true,"aeon_id":"observed-other-profile","messaging_room_id":"observed-other-room","thread_id":"observed-thread"}}),
                &serde_json::json!({"id":"observed-other-profile","messaging_room_id":"observed-other-room","status":"active","display_name":"Other Primary"}),
                &serde_json::json!({"type":"DM","app_source":"chatgpt:messaging","id":"observed-other-room","aeon_id":"observed-other-profile","members":[{"account_user_id":"opaque-dot","aeon_id":"observed-other-profile"},{"account_user_id":"human"}]})
            ).unwrap();
            v.dot_primary_observed=Some((v.credentials.generation(id).unwrap(),observed));
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.try_find("dot-primary-observation").is_some());
        use gpui_kit::base::test_support::texts;
        let painted=texts(w);
        assert!(painted.iter().any(|text|text.text().contains("Observed primary: Other Primary")));
        assert!(painted.iter().any(|text|text.text().contains("Thread: observed-thread (selection only; not echoed)")));
        assert!(painted.iter().all(|text|!text.text().contains("synthetic-primary-token")));
        assert!(!view.read(cx).dots.contains_key(&id));
        assert_eq!(view.read(cx).data.account(id).unwrap().remote_profile.as_deref(),Some("fixture-aeon"));
        view.update(cx,|v,cx|{
            v.credentials.set(id,"synthetic-replacement-token".into()).unwrap();
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.try_find("dot-primary-observation").is_none());
        assert!(view.read(cx).dot_primary_observed.is_none());
        view.update(cx,|v,cx|{
            let account=v.data.account(id).unwrap();
            let observed=conclave::dot_primary::primary_observation_for_desktop_fixture(
                account,"synthetic-replacement-token",&serde_json::json!({"selection":null}),
                &serde_json::Value::Null,&serde_json::Value::Null
            ).unwrap();
            v.dot_primary_observed=Some((v.credentials.generation(id).unwrap(),observed));
            cx.notify();
        });
        w.render_frame(cx);
        assert!(texts(w).iter().any(|text|text.text().contains("No available primary Dot reported")));
        w.click("app-settings-open", cx);
        assert!(w.try_find("dot-verified-history").is_none());
        assert!(w.try_find("dot-primary-observation").is_none());
        assert!(w.try_find("inspect-dot-primary").is_none());
        assert!(w.try_find("dot-live").is_none());
        assert!(w.try_find("dot-celsius-live").is_none());
        w.click(SharedString::from(format!("room-{room}")), cx);
        assert!(view.read(cx).selection == Selection::Room(room));
        assert!(w.try_find("dot-verified-history").is_none());
        assert!(w.try_find("dot-primary-observation").is_none());
        assert!(w.try_find("inspect-dot-primary").is_none());
        assert!(w.try_find("dot-live").is_none());
        assert!(w.try_find("dot-celsius-live").is_none());
        assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
        assert!(view.read(cx).busy.is_empty());
    })
    .unwrap();
}

/// Schedule cards live inside a real scroll viewport. Kit's pointer click
/// targets the full element center even when clipped; reveal that center
/// through the actual scroll owner before dispatching a pointer event.
fn click_schedule_list_control(w: &mut gpui_kit::Window, id: SharedString, cx: &mut gpui_kit::App) {
    w.render_frame(cx);
    for _ in 0..12 {
        let scroll = w.find("schedule-list").bounds();
        let target = w.find(id.clone());
        let bounds = target.bounds();
        let center = bounds.center();
        assert!(
            bounds.origin.x >= scroll.origin.x
                && bounds.origin.x + bounds.size.width <= scroll.origin.x + scroll.size.width,
            "schedule control {id} must wrap within its scrolling viewport: {bounds:?}, list {scroll:?}"
        );
        if target.visible()
            && center.y >= scroll.origin.y + px(2.)
            && center.y <= scroll.origin.y + scroll.size.height - px(2.)
            && center.y >= px(2.)
            && center.y <= w.viewport_size().height - px(2.)
        {
            w.click(id, cx);
            return;
        }
        assert!(
            scroll.size.height > px(4.),
            "schedule list has no clickable viewport: {scroll:?}"
        );
        // Exact displacement rather than a fixed wheel increment, which
        // can overshoot on compact windows or different CI font metrics.
        w.scroll(
            "schedule-list",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), scroll.center().y - center.y)),
            cx,
        );
    }
    panic!(
        "schedule control {id} is not reachable: target {:?}, list {:?}",
        w.find(id.clone()).bounds(),
        w.find("schedule-list").bounds()
    );
}

#[test]
fn native_schedule_creation_review_stale_form_guard() {
    for (width, height) in [(1440., 900.), (1024., 768.)] {
        std::thread::Builder::new()
            .name(format!("schedule-review-{width}"))
            .stack_size(64 * 1024 * 1024)
            .spawn(move || exercise_schedule_creation_review(width, height))
            .unwrap()
            .join()
            .unwrap();
    }
}
#[test]
fn native_schedule_review_scope_generation_and_navigation() {
    for (width, height) in [(1440., 900.), (1024., 768.)] {
        std::thread::Builder::new()
            .name(format!("schedule-auth-{width}"))
            .stack_size(64 * 1024 * 1024)
            .spawn(move || exercise_schedule_review_scope(width, height))
            .unwrap()
            .join()
            .unwrap();
    }
}
fn exercise_schedule_review_scope(width: f32, height: f32) {
    use conclave::schedule::Schedule;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let path = store.path().to_path_buf();
    let mut state = Snapshot::default();
    let mut account = Account::new(
        "Fixture Dot",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    account.remote_profile = Some("fixture-profile".into());
    account.remote_room = Some("fixture-room".into());
    let aid = account.id;
    state.add_account(account.clone()).unwrap();
    let mut job = Schedule::new(
        account,
        "Existing paused job",
        "Existing paused prompt",
        conclave::now_ms(),
        1440,
        Some(60),
    )
    .unwrap();
    job.pause();
    let sid = job.id;
    state.add_schedule(job.clone()).unwrap();
    store.save(&state).unwrap();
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
                    size: size(px(width), px(height)),
                })),
                focus: false,
                show: false,
                ..Default::default()
            },
            cx,
            move |w, cx| {
                let view = cx.new(move |cx| {
                    let mut v = View::new(store, state, w, cx);
                    v.advanced_navigation = true;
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
    let timing_button = SharedString::from(format!("timing-local-schedule-{sid}"));
    let click = |w: &mut gpui_kit::Window, id: SharedString, cx: &mut gpui_kit::App| {
        w.render_frame(cx);
        let e = w.find(id.clone());
        let center = e.bounds().center();
        assert!(
            e.visible()
                && e.disabled() != Some(true)
                && center.x >= px(2.)
                && center.x <= px(width - 2.)
                && center.y >= px(2.)
                && center.y <= px(height - 2.),
            "{id} unreachable at {width}x{height}: {:?}",
            e.bounds()
        );
        w.click(id, cx);
        w.render_frame(cx);
    };
    let timing_form = |w: &mut gpui_kit::Window, repeat: &str, cx: &mut gpui_kit::App| {
        view.update(cx, |v, cx| {
            v.schedule_delay
                .update(cx, |i, cx| i.set_value("1440", w, cx));
            v.schedule_repeat
                .update(cx, |i, cx| i.set_value(repeat, w, cx));
            cx.notify();
        });
        w.render_frame(cx);
    };
    cx.update_window(handle, |_, w, cx| {
        click(w, "prompt-schedules".into(), cx);
        assert!(view.read(cx).selection == Selection::Schedules);
        view.update(cx, |v, cx| {
            v.schedule_name
                .update(cx, |i, cx| i.set_value("Unreviewed new draft", w, cx));
            v.schedule_prompt
                .update(cx, |i, cx| i.set_value("Exact new draft prompt", w, cx));
            v.schedule_delay
                .update(cx, |i, cx| i.set_value("1440", w, cx));
            v.schedule_repeat
                .update(cx, |i, cx| i.set_value("60", w, cx));
            cx.notify();
        });
        click(w, format!("schedule-target-{aid}").into(), cx);
        click(w, "review-schedule-create".into(), cx);
        let creation_a = view
            .read(cx)
            .schedule_create_review
            .as_ref()
            .unwrap()
            .candidate()
            .id;
        assert!(w.find("enable-schedule").visible());
        click(w, "workspace".into(), cx);
        assert!(view.read(cx).selection == Selection::Workspace);
        assert!(view.read(cx).schedule_create_review.is_none());
        view.update(cx, |v, cx| v.create_schedule(creation_a, false, w, cx));
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        click(w, "prompt-schedules".into(), cx);
        assert!(view.read(cx).schedule_create_review.is_none());
        assert_eq!(
            view.read(cx).schedule_name.read(cx).value().as_ref(),
            "Unreviewed new draft"
        );
        assert_eq!(
            view.read(cx).schedule_prompt.read(cx).value().as_ref(),
            "Exact new draft prompt"
        );
        assert_eq!(
            view.read(cx).schedule_delay.read(cx).value().as_ref(),
            "1440"
        );
        assert_eq!(
            view.read(cx).schedule_repeat.read(cx).value().as_ref(),
            "60"
        );
        click(w, "review-schedule-create".into(), cx);
        let creation_b = view
            .read(cx)
            .schedule_create_review
            .as_ref()
            .unwrap()
            .candidate()
            .id;
        assert_ne!(creation_a, creation_b);
        view.update(cx, |v, cx| {
            v.create_schedule(creation_a, false, w, cx);
            v.cancel_schedule_create_review(creation_a, cx);
            assert_eq!(
                v.schedule_create_review.as_ref().unwrap().candidate().id,
                creation_b
            );
        });
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        // An actual settings navigation (same underlying selection)
        // invalidates consent without discarding the creation draft.
        click(w, "app-settings-open".into(), cx);
        assert!(view.read(cx).app_settings_open);
        assert!(view.read(cx).schedule_create_review.is_none());
        view.update(cx, |v, cx| v.create_schedule(creation_b, false, w, cx));
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        click(w, "app-settings-back".into(), cx);
        assert!(!view.read(cx).app_settings_open);
        assert!(view.read(cx).selection == Selection::Schedules);
        assert!(view.read(cx).schedule_create_review.is_none());
        assert_eq!(
            view.read(cx).schedule_prompt.read(cx).value().as_ref(),
            "Exact new draft prompt"
        );
        click_schedule_list_control(w, timing_button.clone(), cx);
        w.render_frame(cx);
        timing_form(w, "90", cx);
        click(w, "review-schedule-timing".into(), cx);
        let a = view.read(cx).schedule_timing_action_token().unwrap();
        assert_eq!(
            view.read(cx)
                .schedule_timing_review
                .as_ref()
                .unwrap()
                .candidate()
                .id,
            sid
        );
        timing_form(w, "91", cx);
        click(w, "review-schedule-timing".into(), cx);
        let b = view.read(cx).schedule_timing_action_token().unwrap();
        assert_eq!(a.0, b.0);
        assert_ne!(a.1, b.1);
        view.update(cx, |v, cx| {
            // These are the exact old painted callbacks, not a new
            // pointer event for the replacement review.
            v.confirm_schedule_timing_edit(a, w, cx);
            v.cancel_schedule_timing_action(a, w, cx);
            v.preview_schedule_timing_edit(a, w, cx);
            assert_eq!(v.schedule_timing_action_token(), Some(b));
            assert_eq!(v.data.schedules[0], job);
        });
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        click(w, "workspace".into(), cx);
        assert!(view.read(cx).schedule_timing_action_token().is_none());
        click(w, "prompt-schedules".into(), cx);
        click_schedule_list_control(w, timing_button, cx);
        w.render_frame(cx);
        timing_form(w, "100", cx);
        click(w, "review-schedule-timing".into(), cx);
        let c = view.read(cx).schedule_timing_action_token().unwrap();
        assert_ne!(b.0, c.0);
        let expected = view
            .read(cx)
            .schedule_timing_review
            .as_ref()
            .unwrap()
            .candidate()
            .clone();
        assert_eq!(expected.id, sid);
        assert_eq!(expected.repeat_minutes, Some(100));
        view.update(cx, |v, cx| {
            v.confirm_schedule_timing_edit(b, w, cx);
            v.cancel_schedule_timing_action(b, w, cx);
            assert_eq!(v.schedule_timing_action_token(), Some(c));
            assert_eq!(v.data.schedules[0], job);
        });
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        click(w, "confirm-schedule-timing".into(), cx);
        let v = view.read(cx);
        assert!(v.schedule_timing_action_token().is_none());
        assert_eq!(v.data.schedules[0], expected);
        assert_eq!(v.store.load().unwrap().schedules[0], expected);
        assert!(!v.data.schedules[0].due(conclave::now_ms()));
        assert!(v.data.messages(aid).is_empty() && v.credentials.is_empty() && v.busy.is_empty());
        let exact_slot = expected.recorded_next_slot_label(conclave::now_ms());
        // Ignore only the naturally moving relative minute suffix; the stored
        // UTC instant and explicit Future marker must be painted verbatim.
        let exact_prefix = exact_slot.split_once(" (in ").unwrap().0;
        assert!(
            gpui_kit::base::test_support::texts(w)
                .iter()
                .any(|t| t.text().starts_with(exact_prefix))
        );

        // Actual Pause/Resume pointer commands retain their painted direction.
        // Replaying a stale Pause on a now-paused row used to arm a run.
        let old_pause = v.schedule_toggle_pin(&v.data.schedules[0]).unwrap();
        let toggle = SharedString::from(format!("toggle-schedule-{sid}"));
        click_schedule_list_control(w, toggle.clone(), cx);
        let paused = view.read(cx).data.schedules[0].clone();
        assert!(paused.next_at_ms.is_none());
        w.render_frame(cx);
        assert!(
            gpui_kit::base::test_support::texts(w)
                .iter()
                .any(|t| t.text() == "Paused • No upcoming run")
        );
        let paused_bytes = std::fs::read(&path).unwrap();
        let resume = view.read(cx).schedule_toggle_pin(&paused).unwrap();
        view.update(cx, |v, cx| v.execute_schedule_row_action(&old_pause, w, cx));
        assert_eq!(std::fs::read(&path).unwrap(), paused_bytes);
        // Navigation A→B→A does not reauthorize the old Resume.
        click(w, "workspace".into(), cx);
        click(w, "prompt-schedules".into(), cx);
        view.update(cx, |v, cx| v.execute_schedule_row_action(&resume, w, cx));
        assert_eq!(std::fs::read(&path).unwrap(), paused_bytes);
        let resume = view.read(cx).schedule_toggle_pin(&paused).unwrap();
        // A credential scope transition invalidates the pin even when the
        // schedule itself remains byte-for-byte unchanged. No dispatch or
        // watcher is started, and the credential is removed before resume.
        view.update(cx, |v, cx| {
            v.credentials
                .set(aid, "synthetic-row-action-only".into())
                .unwrap();
            v.reconcile_local_drafts();
            v.execute_schedule_row_action(&resume, w, cx);
            assert_eq!(v.data.schedules[0], paused);
            v.credentials.remove(aid);
            v.reconcile_local_drafts();
            v.execute_schedule_row_action(&resume, w, cx);
            assert_eq!(v.data.schedules[0], paused);
            cx.notify();
        });
        assert_eq!(std::fs::read(&path).unwrap(), paused_bytes);

        let fresh_resume = view.read(cx).schedule_toggle_pin(&paused).unwrap();
        click_schedule_list_control(w, toggle.clone(), cx);
        let enabled = view.read(cx).data.schedules[0].clone();
        assert!(enabled.next_at_ms.is_some() && !enabled.due(conclave::now_ms()));
        let enabled_bytes = std::fs::read(&path).unwrap();
        view.update(cx, |v, cx| {
            v.execute_schedule_row_action(&fresh_resume, w, cx)
        });
        assert_eq!(std::fs::read(&path).unwrap(), enabled_bytes);
        click_schedule_list_control(w, toggle, cx);
        assert_eq!(view.read(cx).data.schedules[0], paused);
        view.update(cx, |v, cx| {
            v.execute_schedule_row_action(&fresh_resume, w, cx)
        });
        assert_eq!(std::fs::read(&path).unwrap(), paused_bytes);

        // A legacy paused relative-once row may still be explicitly rearmed,
        // but only using the delay painted with that row's action.
        let once = view.update(cx, |v, cx| {
            let mut once = Schedule::new(
                v.data.account(aid).unwrap().clone(),
                "Paused relative once",
                "Literal once prompt",
                conclave::now_ms(),
                1440,
                None,
            )
            .unwrap();
            once.pause();
            v.data.add_schedule(once.clone()).unwrap();
            v.store.save(&v.data).unwrap();
            v.schedule_delay
                .update(cx, |i, cx| i.set_value("1440", w, cx));
            cx.notify();
            once
        });
        w.render_frame(cx);
        let old_rearm = view.read(cx).schedule_rearm_pin(&once, cx).unwrap();
        let once_paused_bytes = std::fs::read(&path).unwrap();
        view.update(cx, |v, cx| {
            v.schedule_delay
                .update(cx, |i, cx| i.set_value("1441", w, cx));
            v.execute_schedule_row_action(&old_rearm, w, cx);
            assert_eq!(v.data.schedules[1], once);
        });
        assert_eq!(std::fs::read(&path).unwrap(), once_paused_bytes);
        w.render_frame(cx);
        let rearm = SharedString::from(format!("rearm-once-{}", once.id));
        let before = conclave::now_ms();
        click_schedule_list_control(w, rearm, cx);
        let v = view.read(cx);
        let slot = v.data.schedules[1].next_at_ms.unwrap();
        assert!(slot >= before + 1441 * 60_000);
        assert!(slot <= conclave::now_ms() + 1441 * 60_000);
        assert!(v.data.schedules[1].history.is_empty());
        assert_eq!(v.store.load().unwrap().schedules[1], v.data.schedules[1]);
        assert!(v.data.messages(aid).is_empty() && v.credentials.is_empty() && v.busy.is_empty());
    })
    .unwrap();
}
#[test]
fn native_paused_schedule_creation_exact_review() {
    for (width, height) in [(1440., 900.), (1024., 768.)] {
        std::thread::Builder::new()
            .name(format!("paused-schedule-review-{width}"))
            .stack_size(64 * 1024 * 1024)
            .spawn(move || exercise_paused_schedule_creation(width, height))
            .unwrap()
            .join()
            .unwrap();
    }
}
fn exercise_paused_schedule_creation(width: f32, height: f32) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let path = store.path().to_path_buf();
    let mut state = Snapshot::default();
    let mut account = Account::new(
        "Fixture Dot",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    account.remote_profile = Some("fixture-profile".into());
    account.remote_room = Some("fixture-room".into());
    let id = account.id;
    state.add_account(account).unwrap();
    store.save(&state).unwrap();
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
                    size: size(px(width), px(height)),
                })),
                focus: false,
                show: false,
                ..Default::default()
            },
            cx,
            move |window, cx| {
                let view = cx.new(move |cx| View::new(store, state, window, cx));
                *capture.borrow_mut() = Some(view.clone());
                view
            },
        )
    });
    cx.run_until_parked();
    let handle = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = cell.borrow_mut().take().unwrap();
    cx.update_window(handle, |_, w, cx| {
        let click = |w: &mut gpui_kit::Window, id: SharedString, cx: &mut gpui_kit::App| {
            w.render_frame(cx);
            let e = w.find(id.clone());
            let center = e.bounds().center();
            assert!(
                e.visible()
                    && e.disabled() != Some(true)
                    && center.x >= px(2.)
                    && center.x <= px(width - 2.)
                    && center.y >= px(2.)
                    && center.y <= px(height - 2.),
                "{id} not reachable at {width}x{height}: {:?}",
                e.bounds()
            );
            w.click(id, cx);
            w.render_frame(cx);
        };
        view.update(cx, |v, cx| {
            v.navigate(Selection::Schedules, w, cx);
            v.schedule_name
                .update(cx, |i, cx| i.set_value("Paused fixture", w, cx));
            v.schedule_prompt
                .update(cx, |i, cx| i.set_value("Local fixture prompt", w, cx));
            v.schedule_delay
                .update(cx, |i, cx| i.set_value("1440", w, cx));
            v.schedule_repeat.update(cx, |i, cx| i.set_value("", w, cx));
            cx.notify();
        });
        click(w, format!("schedule-target-{id}").into(), cx);
        assert_eq!(
            w.find("review-schedule-create-paused").disabled(),
            Some(true)
        );
        assert!(w.try_find("save-schedule-paused").is_none());
        view.update(cx, |v, cx| {
            v.schedule_repeat
                .update(cx, |i, cx| i.set_value("60", w, cx));
            cx.notify();
        });
        click(w, "review-schedule-create-paused".into(), cx);
        let first = view
            .read(cx)
            .schedule_create_review
            .as_ref()
            .unwrap()
            .candidate()
            .id;
        assert!(
            view.read(cx)
                .schedule_create_review
                .as_ref()
                .unwrap()
                .is_paused()
        );
        assert!(w.try_find("enable-schedule").is_none());
        assert!(
            gpui_kit::base::test_support::texts(w)
                .iter()
                .any(|t| t.text() == "No upcoming run (paused)")
        );
        click(w, "cancel-schedule-create".into(), cx);
        assert!(view.read(cx).schedule_create_review.is_none());
        assert_eq!(std::fs::read(&path).unwrap(), baseline);

        // Replacing a preview with an opposite disposition: a stale
        // callback from the previous paused candidate cannot enable it.
        click(w, "review-schedule-create".into(), cx);
        let enabled = view
            .read(cx)
            .schedule_create_review
            .as_ref()
            .unwrap()
            .candidate()
            .id;
        view.update(cx, |v, cx| {
            v.create_schedule(first, true, w, cx);
            assert_eq!(
                v.schedule_create_review.as_ref().unwrap().candidate().id,
                enabled
            );
        });
        assert!(view.read(cx).data.schedules.is_empty());
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        click(w, "review-schedule-create-paused".into(), cx);
        let old_paused = view
            .read(cx)
            .schedule_create_review
            .as_ref()
            .unwrap()
            .candidate()
            .id;
        click(w, "review-schedule-create-paused".into(), cx);
        let fresh = view
            .read(cx)
            .schedule_create_review
            .as_ref()
            .unwrap()
            .candidate()
            .id;
        assert_ne!(old_paused, fresh);
        view.update(cx, |v, cx| {
            v.create_schedule(enabled, false, w, cx);
            v.create_schedule(old_paused, true, w, cx);
            v.cancel_schedule_create_review(old_paused, cx);
            // Same UUID, wrong mode is also rejected.
            v.create_schedule(fresh, false, w, cx);
            assert_eq!(
                v.schedule_create_review.as_ref().unwrap().candidate().id,
                fresh
            );
            v.schedule_repeat
                .update(cx, |i, cx| i.set_value("61", w, cx));
            cx.notify();
        });
        w.render_frame(cx);
        assert_eq!(w.find("save-schedule-paused").disabled(), Some(true));
        w.click("save-schedule-paused", cx);
        assert!(view.read(cx).data.schedules.is_empty());
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        click(w, "review-schedule-create-paused".into(), cx);
        let exact = view
            .read(cx)
            .schedule_create_review
            .as_ref()
            .unwrap()
            .candidate()
            .clone();
        assert!(exact.next_at_ms.is_none() && exact.history.is_empty());
        assert_eq!(exact.repeat_minutes, Some(61));
        assert_eq!(exact.target.id, id);
        assert_ne!(w.find("save-schedule-paused").disabled(), Some(true));
        assert!(w.try_find("enable-schedule").is_none());
        click(w, "save-schedule-paused".into(), cx);
        let v = view.read(cx);
        assert_eq!(v.data.schedules.as_slice(), std::slice::from_ref(&exact));
        assert_eq!(
            v.store.load().unwrap().schedules.as_slice(),
            std::slice::from_ref(&exact)
        );
        assert!(!v.data.schedules[0].due(u64::MAX));
        assert_eq!(
            w.find(SharedString::from(format!(
                "review-run-paused-{}",
                exact.id
            )))
            .disabled(),
            Some(true)
        );
        assert!(v.data.messages(id).is_empty() && v.busy.is_empty() && v.credentials.is_empty());
        assert!(v.schedule_create_review.is_none());
        let paused_bytes = std::fs::read(&path).unwrap();
        // Future absolute once is saved as an exact unchanged instant,
        // with no next slot; no implicit arming, send or retiming.
        let instant = time::OffsetDateTime::from_unix_timestamp_nanos(
            i128::from(conclave::now_ms() + 7_200_000) * 1_000_000,
        )
        .unwrap();
        let rule = format!(
            "once@{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
            instant.year(),
            instant.month() as u8,
            instant.day(),
            instant.hour(),
            instant.minute(),
            instant.second(),
            instant.millisecond()
        );
        let expected = conclave::schedule_once::AbsoluteOnce::parse(&rule).unwrap();
        view.update(cx, |v, cx| {
            v.schedule_name
                .update(cx, |i, cx| i.set_value("Paused absolute", w, cx));
            v.schedule_prompt
                .update(cx, |i, cx| i.set_value("Local fixture once", w, cx));
            v.schedule_repeat
                .update(cx, |i, cx| i.set_value(rule, w, cx));
            cx.notify();
        });
        click(w, "review-schedule-create-paused".into(), cx);
        let absolute = view
            .read(cx)
            .schedule_create_review
            .as_ref()
            .unwrap()
            .candidate()
            .clone();
        assert_eq!(absolute.absolute_once, Some(expected));
        assert!(absolute.next_at_ms.is_none());
        assert_eq!(std::fs::read(&path).unwrap(), paused_bytes);
        click(w, "save-schedule-paused".into(), cx);
        let v = view.read(cx);
        assert_eq!(v.data.schedules[1], absolute);
        assert_eq!(v.store.load().unwrap().schedules[1], absolute);
        assert!(!v.data.schedules[1].due(u64::MAX));
        assert!(v.data.messages(id).is_empty() && v.busy.is_empty() && v.credentials.is_empty());
        assert!(v.schedule_create_review.is_none());
    })
    .unwrap();
}

fn exercise_schedule_creation_review(width: f32, height: f32) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let path = store.path().to_path_buf();
    let mut state = Snapshot::default();
    let mut account = Account::new(
        "Fixture Dot",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    account.remote_profile = Some("fixture-profile".into());
    account.remote_room = Some("fixture-room".into());
    let id = account.id;
    state.add_account(account).unwrap();
    store.save(&state).unwrap();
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
                    size: size(px(width), px(height)),
                })),
                focus: false,
                show: false,
                ..Default::default()
            },
            cx,
            move |window, cx| {
                let view = cx.new(move |cx| View::new(store, state, window, cx));
                *capture.borrow_mut() = Some(view.clone());
                view
            },
        )
    });
    cx.run_until_parked();
    let handle = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = cell.borrow_mut().take().unwrap();
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            v.navigate(Selection::Schedules, w, cx);
            v.schedule_name
                .update(cx, |i, cx| i.set_value("Fixture review", w, cx));
            v.schedule_prompt
                .update(cx, |i, cx| i.set_value("Local fixture prompt", w, cx));
            v.schedule_delay
                .update(cx, |i, cx| i.set_value("1440", w, cx));
            v.schedule_repeat
                .update(cx, |i, cx| i.set_value("60", w, cx));
            cx.notify();
        });
        w.render_frame(cx);
        w.click(SharedString::from(format!("schedule-target-{id}")), cx);
        assert!(w.try_find("enable-schedule").is_none());
        w.click("review-schedule-create", cx);
        w.render_frame(cx);
        assert!(w.try_find("schedule-create-review").is_some());
        assert_ne!(w.find("enable-schedule").disabled(), Some(true));
        assert!(view.read(cx).data.schedules.is_empty());
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        view.update(cx, |v, cx| {
            v.schedule_prompt
                .update(cx, |i, cx| i.set_value("Changed fixture prompt", w, cx));
            cx.notify();
        });
        w.render_frame(cx);
        assert_eq!(w.find("enable-schedule").disabled(), Some(true));
        w.click("enable-schedule", cx);
        assert!(view.read(cx).data.schedules.is_empty());
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        w.click("review-schedule-create", cx);
        w.render_frame(cx);
        let expected = view
            .read(cx)
            .schedule_create_review
            .as_ref()
            .unwrap()
            .candidate()
            .next_at_ms;
        assert_ne!(w.find("enable-schedule").disabled(), Some(true));
        w.click("enable-schedule", cx);
        w.render_frame(cx);
        let v = view.read(cx);
        assert_eq!(v.data.schedules.len(), 1);
        assert_eq!(v.data.schedules[0].target.id, id);
        assert_eq!(v.data.schedules[0].next_at_ms, expected);
        assert_eq!(v.data.schedules[0].prompt, "Changed fixture prompt");
        assert!(v.data.messages(id).is_empty());
        assert!(v.credentials.is_empty());
        assert!(v.busy.is_empty());
        // Timing is a separate reviewed enable operation. Pause first;
        // no editing action may silently activate or move the old slot.
        let sid = v.data.schedules[0].id;
        let timing_button = SharedString::from(format!("timing-local-schedule-{sid}"));
        assert_eq!(w.find(timing_button.clone()).disabled(), Some(true));
        click_schedule_list_control(w, SharedString::from(format!("toggle-schedule-{sid}")), cx);
        w.render_frame(cx);
        let original = view.read(cx).data.schedules[0].clone();
        assert!(original.next_at_ms.is_none());
        let paused_bytes = std::fs::read(&path).unwrap();
        assert_ne!(w.find(timing_button.clone()).disabled(), Some(true));
        click_schedule_list_control(w, timing_button.clone(), cx);
        w.render_frame(cx);
        assert!(w.try_find("review-schedule-create").is_none());
        assert!(w.try_find("confirm-schedule-timing").is_none());
        view.update(cx, |v, cx| {
            v.schedule_delay
                .update(cx, |i, cx| i.set_value("1440", w, cx));
            v.schedule_repeat
                .update(cx, |i, cx| i.set_value("90", w, cx));
            cx.notify();
        });
        w.render_frame(cx);
        w.click("review-schedule-timing", cx);
        w.render_frame(cx);
        assert!(w.try_find("schedule-timing-review").is_some());
        assert_ne!(w.find("confirm-schedule-timing").disabled(), Some(true));
        assert_eq!(view.read(cx).data.schedules[0], original);
        assert_eq!(std::fs::read(&path).unwrap(), paused_bytes);
        view.update(cx, |v, cx| {
            v.schedule_repeat
                .update(cx, |i, cx| i.set_value("91", w, cx));
            cx.notify();
        });
        w.render_frame(cx);
        assert_eq!(w.find("confirm-schedule-timing").disabled(), Some(true));
        w.click("confirm-schedule-timing", cx);
        assert_eq!(std::fs::read(&path).unwrap(), paused_bytes);
        w.click("cancel-schedule-timing", cx);
        w.render_frame(cx);
        assert_eq!(view.read(cx).data.schedules[0], original);
        assert_eq!(std::fs::read(&path).unwrap(), paused_bytes);
        click_schedule_list_control(w, timing_button, cx);
        view.update(cx, |v, cx| {
            v.schedule_delay
                .update(cx, |i, cx| i.set_value("1440", w, cx));
            v.schedule_repeat
                .update(cx, |i, cx| i.set_value("90", w, cx));
            cx.notify();
        });
        w.render_frame(cx);
        w.click("review-schedule-timing", cx);
        w.render_frame(cx);
        let replacement = view
            .read(cx)
            .schedule_timing_review
            .as_ref()
            .unwrap()
            .candidate()
            .clone();
        assert_eq!(replacement.id, sid);
        assert_eq!(replacement.target, original.target);
        assert_eq!(replacement.prompt, original.prompt);
        assert_eq!(replacement.repeat_minutes, Some(90));
        assert!(
            gpui_kit::base::test_support::texts(w)
                .iter()
                .any(|t| t.text().contains("New: Every 90 min"))
        );
        w.click("confirm-schedule-timing", cx);
        w.render_frame(cx);
        assert!(view.read(cx).schedule_timing_edit.is_none());
        assert_eq!(view.read(cx).data.schedules[0], replacement);
        assert_eq!(
            view.read(cx).store.load().unwrap().schedules[0],
            replacement
        );
        assert!(view.read(cx).data.messages(id).is_empty());
        assert!(view.read(cx).busy.is_empty());
        // Source-backed weekdays preset uses the same explicit review. Set
        // its UTC minute at least two hours ahead modulo the day so it
        // cannot become due during this synthetic native fixture.
        let minute = (conclave::now_ms() / 60_000 + 120) % (24 * 60);
        let rule_text = format!("weekdays@{:02}:{:02}Z", minute / 60, minute % 60);
        let rule = conclave::schedule::CalendarRule::parse_utc(&rule_text).unwrap();
        view.update(cx, |v, cx| {
            v.schedule_name
                .update(cx, |i, cx| i.set_value("Weekday fixture", w, cx));
            v.schedule_prompt
                .update(cx, |i, cx| i.set_value("Another local prompt", w, cx));
            v.schedule_repeat
                .update(cx, |i, cx| i.set_value(rule_text, w, cx));
            cx.notify();
        });
        w.render_frame(cx);
        w.click("review-schedule-create", cx);
        w.render_frame(cx);
        let review = view.read(cx).schedule_create_review.as_ref().unwrap();
        let candidate = review.candidate();
        assert_eq!(candidate.calendar, Some(rule));
        let slot = candidate.next_at_ms.unwrap();
        assert!(slot > conclave::now_ms());
        assert_eq!(rule.next_after(slot - 1).unwrap(), slot);
        assert!(candidate.recurrence_label().starts_with("Weekdays Mon–Fri"));
        assert!(
            gpui_kit::base::test_support::texts(w)
                .iter()
                .any(|t| t.text().contains("Weekdays Mon–Fri"))
        );
        assert_ne!(w.find("enable-schedule").disabled(), Some(true));
        w.click("enable-schedule", cx);
        w.render_frame(cx);
        let v = view.read(cx);
        assert_eq!(v.data.schedules.len(), 2);
        assert_eq!(v.data.schedules[1].calendar, Some(rule));
        assert_eq!(v.data.schedules[1].next_at_ms, Some(slot));
        assert!(v.data.messages(id).is_empty());
        assert!(v.credentials.is_empty());
        assert!(v.busy.is_empty());
    })
    .unwrap();
}

#[test]
fn native_schedule_prior_history_timing_review() {
    for (width, height) in [(1440., 900.), (1024., 768.)] {
        std::thread::Builder::new()
            .name(format!("schedule-history-review-{width}"))
            .stack_size(64 * 1024 * 1024)
            .spawn(move || exercise_schedule_prior_history_timing_review(width, height))
            .unwrap()
            .join()
            .unwrap();
    }
}
fn exercise_schedule_prior_history_timing_review(width: f32, height: f32) {
    use conclave::schedule::{ArchivedRecurrence, CalendarRule, Outcome, Schedule};
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let path = store.path().to_path_buf();
    let mut state = Snapshot::default();
    let mut account = Account::new(
        "Fixture Dot",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    account.remote_profile = Some("fixture-profile".into());
    account.remote_room = Some("fixture-room".into());
    let aid = account.id;
    state.add_account(account.clone()).unwrap();
    let old_rule = CalendarRule::parse_utc("daily@09:30Z").unwrap();
    let schedule = Schedule::new_calendar(
        account,
        "Previously run",
        "Fixture prompt",
        conclave::now_ms() - 3 * 86_400_000,
        old_rule,
    )
    .unwrap();
    let slot = schedule.next_at_ms.unwrap();
    let sid = state.add_schedule(schedule).unwrap();
    store.save(&state).unwrap();
    assert!(
        store
            .claim_due(&mut state, sid, slot + 120_000, false, true)
            .unwrap()
            .is_none()
    );
    assert_eq!(state.schedules[0].history[0].outcome, Outcome::Missed);
    let second_slot = state.schedules[0].next_at_ms.unwrap();
    assert!(
        store
            .claim_due(&mut state, sid, second_slot + 120_000, false, true)
            .unwrap()
            .is_none()
    );
    assert_eq!(state.schedules[0].history[1].outcome, Outcome::Missed);
    assert_eq!(
        state.schedules[0].history[1].decision_at_ms,
        Some(second_slot + 120_000)
    );
    // Simulate a migrated pre-observation history row. Persisted None is
    // omitted; its known planned/finish timestamps must not be reused as
    // an invented local decision.
    state.schedules[0].history[0].decision_at_ms = None;
    state.pause_schedule(sid).unwrap();
    store.save(&state).unwrap();
    let original = store.load().unwrap().schedules[0].clone();
    assert_eq!(original.history[0].decision_at_ms, None);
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
                    size: size(px(width), px(height)),
                })),
                focus: false,
                show: false,
                ..Default::default()
            },
            cx,
            move |window, cx| {
                let view = cx.new(move |cx| View::new(store, state, window, cx));
                *capture.borrow_mut() = Some(view.clone());
                view
            },
        )
    });
    cx.run_until_parked();
    let handle = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = cell.borrow_mut().take().unwrap();
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| v.navigate(Selection::Schedules, w, cx));
        w.render_frame(cx);
        let timing_button = SharedString::from(format!("timing-local-schedule-{sid}"));
        assert_ne!(w.find(timing_button.clone()).disabled(), Some(true));
        click_schedule_list_control(w, timing_button, cx);
        w.render_frame(cx);
        // Calendar helper may author only the field for this pinned
        // previously-run account. It cannot enable a schedule.
        w.click("schedule-calendar-open", cx);
        w.render_frame(cx);
        assert!(w.try_find("schedule-calendar-helper").is_some());
        assert_eq!(w.find("review-schedule-timing").disabled(), Some(true));
        w.click("schedule-calendar-cancel", cx);
        w.render_frame(cx);
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        view.update(cx, |v, cx| {
            v.schedule_delay
                .update(cx, |i, cx| i.set_value("1440", w, cx));
            v.schedule_repeat.update(cx, |i, cx| i.set_value("", w, cx));
            cx.notify();
        });
        w.render_frame(cx);
        w.click("review-schedule-timing", cx);
        w.render_frame(cx);
        assert!(w.try_find("confirm-schedule-timing").is_none());
        assert_eq!(view.read(cx).data.schedules[0], original);
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        view.update(cx, |v, cx| {
            v.schedule_repeat
                .update(cx, |i, cx| i.set_value("90", w, cx));
            cx.notify();
        });
        w.render_frame(cx);
        w.click("review-schedule-timing", cx);
        w.render_frame(cx);
        let expected = view
            .read(cx)
            .schedule_timing_review
            .as_ref()
            .unwrap()
            .candidate()
            .clone();
        let old_runs: Vec<_> = original
            .history
            .iter()
            .cloned()
            .map(|mut run| {
                run.archived_rule = Some(ArchivedRecurrence::Calendar(old_rule));
                run
            })
            .collect();
        assert_eq!(expected.history, old_runs);
        assert_eq!(expected.id, sid);
        assert!(expected.next_at_ms.unwrap() > conclave::now_ms());
        assert!(
            gpui_kit::base::test_support::texts(w)
                .iter()
                .any(|t| t.text().contains("historical runs retained"))
        );
        assert_ne!(w.find("confirm-schedule-timing").disabled(), Some(true));
        w.click("confirm-schedule-timing", cx);
        w.render_frame(cx);
        assert_eq!(view.read(cx).data.schedules[0], expected);
        assert_eq!(view.read(cx).store.load().unwrap().schedules[0], expected);
        // BotArk's history disclosure is collapsed by default. Opening
        // and closing it only changes the selected schedule's local view.
        let records = SharedString::from(format!("schedule-history-records-{sid}"));
        let toggle = SharedString::from(format!("schedule-history-toggle-{sid}"));
        assert!(w.try_find(records.clone()).is_none());
        let after_confirm = std::fs::read(&path).unwrap();
        click_schedule_list_control(w, toggle.clone(), cx);
        w.render_frame(cx);
        assert!(w.try_find(records.clone()).is_some());
        assert_eq!(
            view.read(cx)
                .schedule_history_expanded
                .iter()
                .copied()
                .collect::<Vec<_>>(),
            vec![sid]
        );
        let labels = gpui_kit::base::test_support::texts(w);
        let newest = expected.history[1].history_slot_label();
        let older = expected.history[0].history_slot_label();
        let newest_index = labels.iter().position(|t| t.text() == newest).unwrap();
        let older_index = labels.iter().position(|t| t.text() == older).unwrap();
        assert!(newest_index < older_index);
        for run in &expected.history {
            assert!(
                labels
                    .iter()
                    .any(|t| t.text() == run.history_finished_label())
            );
        }
        assert!(
            labels
                .iter()
                .any(|t| t.text().contains("Previous cadence: Daily 09:30 UTC"))
        );
        // Both the newly observed UTC timestamp and honest legacy unknown
        // must be actual visible text in their own history row, even in
        // the compact viewport. Reveal via real vertical list scrolling.
        assert_eq!(
            expected.history[0].history_decision_label(),
            "Local decision time not recorded"
        );
        assert!(
            expected.history[1]
                .history_decision_label()
                .ends_with(" UTC")
        );
        for run in &expected.history {
            let id = SharedString::from(format!("schedule-history-decision-{}", run.id));
            let expected_text = run.history_decision_label();
            let scope: gpui_kit::ElementId = id.clone().into();
            let mut found = false;
            for _ in 0..12 {
                let pane = w.find("schedule-list").bounds();
                let target = w.find(id.clone());
                let center = target.bounds().center();
                if target.visible()
                    && center.y >= pane.origin.y + px(2.)
                    && center.y <= pane.origin.y + pane.size.height - px(2.)
                    && gpui_kit::base::test_support::texts(w).iter().any(|t| {
                        t.visible() && t.path().contains(&scope) && t.text() == expected_text
                    })
                {
                    found = true;
                    break;
                }
                w.scroll(
                    "schedule-list",
                    gpui_kit::ScrollDelta::Pixels(point(px(0.), pane.center().y - center.y)),
                    cx,
                );
                w.render_frame(cx);
            }
            assert!(found, "actual local decision label not reachable: {id}");
        }
        assert_eq!(std::fs::read(&path).unwrap(), after_confirm);
        click_schedule_list_control(w, toggle.clone(), cx);
        w.render_frame(cx);
        assert!(w.try_find(records.clone()).is_none());
        assert!(view.read(cx).schedule_history_expanded.is_empty());
        assert_eq!(std::fs::read(&path).unwrap(), after_confirm);
        click_schedule_list_control(w, toggle, cx);
        w.render_frame(cx);
        view.update(cx, |v, cx| v.navigate(Selection::Workspace, w, cx));
        assert!(view.read(cx).schedule_history_expanded.is_empty());
        view.update(cx, |v, cx| v.navigate(Selection::Schedules, w, cx));
        w.render_frame(cx);
        assert!(w.try_find(records).is_none());
        assert_eq!(std::fs::read(&path).unwrap(), after_confirm);
        assert!(view.read(cx).data.messages(aid).is_empty());
        assert!(view.read(cx).busy.is_empty());
    })
    .unwrap();
}

#[test]
fn native_enabled_schedule_run_exact_painted_scope_no_transport() {
    for (width, height) in [(1440., 900.), (1024., 768.)] {
        std::thread::Builder::new()
            .name(format!("enabled-run-{width}"))
            .stack_size(64 * 1024 * 1024)
            .spawn(move || exercise_enabled_schedule_manual_run(width, height))
            .unwrap()
            .join()
            .unwrap();
    }
}
fn exercise_enabled_schedule_manual_run(width: f32, height: f32) {
    use conclave::{
        Delivery,
        schedule::{Outcome, Schedule},
    };
    use std::sync::atomic::Ordering;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("enabled-run-fixture.json"))
        .lock()
        .unwrap();
    let path = store.path().to_path_buf();
    let mut data = Snapshot::default();
    // Even if the cancellation gate regresses, this fixture has no remote
    // provider endpoint or real credentials. Only literal loopback.
    let account = Account::new(
        "Enabled local fixture",
        Provider::OpenAiCompatible,
        "http://127.0.0.1:1/v1",
        "fixture-model",
    )
    .unwrap();
    let aid = account.id;
    data.add_account(account.clone()).unwrap();
    let job = Schedule::new(
        account.clone(),
        "Enabled interval fixture",
        "Exact original manual prompt",
        conclave::now_ms(),
        1440,
        Some(60),
    )
    .unwrap();
    let sid = job.id;
    data.add_schedule(job.clone()).unwrap();
    store.save(&data).unwrap();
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
    let handle = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = cell.borrow_mut().take().unwrap();
    let button = SharedString::from(format!("run-schedule-{sid}"));
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            v.navigate(Selection::Schedules, w, cx);
            v.schedule_test_hold_worker = true;
            v.credentials
                .set(aid, "synthetic-fixture-token-never-sent".into())
                .unwrap();
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.find(button.clone()).visible());
        assert_ne!(w.find(button.clone()).disabled(), Some(true));

        let original = view.read(cx).schedule_manual_pin(&job).unwrap();
        view.update(cx, |v, cx| {
            v.navigate(Selection::Workspace, w, cx);
            v.execute_schedule_row_action(&original, w, cx);
            v.navigate(Selection::Schedules, w, cx);
            v.execute_schedule_row_action(&original, w, cx);
            assert!(v.schedule_test_worker.is_none());
            assert_eq!(v.data.schedules[0], job);
        });
        assert_eq!(std::fs::read(&path).unwrap(), baseline);

        let credential_pin = view.read(cx).schedule_manual_pin(&job).unwrap();
        view.update(cx, |v, cx| {
            v.credentials
                .set(aid, "synthetic-rotated-fixture".into())
                .unwrap();
            v.reconcile_local_drafts();
            v.credentials
                .set(aid, "synthetic-fixture-token-never-sent".into())
                .unwrap();
            v.reconcile_local_drafts();
            v.execute_schedule_row_action(&credential_pin, w, cx);
            assert!(v.schedule_test_worker.is_none());
            assert_eq!(v.data.schedules[0], job);
        });
        assert_eq!(std::fs::read(&path).unwrap(), baseline);

        let old_prompt = view.read(cx).schedule_manual_pin(&job).unwrap();
        // Same schedule ID and route, but an edited and re-enabled prompt.
        // The replacement row must not inherit an already painted command.
        view.update(cx, |v, cx| {
            let mut next = v.data.clone();
            next.edit_schedule(
                sid,
                "Edited enabled fixture",
                "Exact replacement manual prompt",
            )
            .unwrap();
            next.resume_schedule(sid, conclave::now_ms()).unwrap();
            v.store.save(&next).unwrap();
            v.data = next;
            cx.notify();
        });
        let updated = view.read(cx).data.schedules[0].clone();
        let updated_bytes = std::fs::read(&path).unwrap();
        view.update(cx, |v, cx| {
            v.execute_schedule_row_action(&old_prompt, w, cx);
            assert_eq!(v.data.schedules[0], updated);
            assert!(v.schedule_test_worker.is_none());
            assert!(v.data.messages(aid).is_empty());
        });
        assert_eq!(std::fs::read(&path).unwrap(), updated_bytes);

        w.render_frame(cx);
        let fresh = view.read(cx).schedule_manual_pin(&updated).unwrap();
        click_schedule_list_control(w, button.clone(), cx);
        w.render_frame(cx);
        let v = view.read(cx);
        assert!(v.schedule_test_worker.is_some());
        assert_eq!(v.data.schedules[0].next_at_ms, updated.next_at_ms);
        assert_eq!(v.data.schedules[0].history.len(), 1);
        assert!(v.data.schedules[0].pending());
        assert!(v.data.schedules[0].history[0].manual);
        let run = v.data.schedules[0].history[0].id;
        assert_eq!(v.data.messages(aid).len(), 1);
        assert_eq!(v.data.messages(aid)[0].id, run);
        assert_eq!(v.data.messages(aid)[0].text, updated.prompt);
        assert_eq!(v.data.messages(aid)[0].delivery, Delivery::Sending);
        let durable: Snapshot = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(durable.schedules, v.data.schedules);
        assert_eq!(durable.messages(aid), v.data.messages(aid));
        let claimed_bytes = std::fs::read(&path).unwrap();
        view.update(cx, |v, cx| {
            v.execute_schedule_row_action(&fresh, w, cx);
            v.execute_schedule_row_action(&old_prompt, w, cx);
            assert!(v.schedule_test_worker.is_some());
            assert_eq!(v.data.schedules[0].history.len(), 1);
        });
        assert_eq!(std::fs::read(&path).unwrap(), claimed_bytes);

        // Cancel the held durable worker before transport. The exact
        // original claim becomes Unknown and is never retried.
        view.update(cx, |v, cx| {
            v.busy.get(&aid).unwrap().store(true, Ordering::Release);
            let worker = v.schedule_test_worker.take().unwrap();
            let completion = worker.send();
            assert_eq!(
                v.store
                    .complete_schedule_worker(
                        &mut v.data,
                        &v.credentials,
                        &mut v.busy,
                        completion,
                        conclave::now_ms(),
                    )
                    .unwrap(),
                Outcome::Unknown
            );
            v.schedule_tick(cx);
            let terminal = std::fs::read(&path).unwrap();
            v.execute_schedule_row_action(&fresh, w, cx);
            assert_eq!(std::fs::read(&path).unwrap(), terminal);
            cx.notify();
        });
        let v = view.read(cx);
        assert!(v.busy.is_empty() && v.schedule_test_worker.is_none());
        assert_eq!(v.data.schedules[0].history.len(), 1);
        assert_eq!(v.data.schedules[0].history[0].id, run);
        assert_eq!(v.data.schedules[0].history[0].outcome, Outcome::Unknown);
        assert_eq!(v.data.messages(aid).len(), 1);
        assert_eq!(v.data.messages(aid)[0].delivery, Delivery::Unknown);
        let loaded = v.store.load().unwrap();
        assert_eq!(loaded.schedules, v.data.schedules);
        assert_eq!(loaded.messages(aid), v.data.messages(aid));
    })
    .unwrap();
}

#[test]
fn native_paused_schedule_run_exact_review_no_transport() {
    for (width, height) in [(1440., 900.), (1024., 768.)] {
        std::thread::Builder::new()
            .name(format!("paused-run-{width}"))
            .stack_size(64 * 1024 * 1024)
            .spawn(move || exercise_paused_schedule_run(width, height))
            .unwrap()
            .join()
            .unwrap();
    }
}
fn exercise_paused_schedule_run(width: f32, height: f32) {
    use conclave::{
        Delivery,
        schedule::{CalendarRule, Outcome, Schedule},
    };
    use std::{sync::atomic::Ordering, time::Duration};
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("paused-run-fixture.json"))
        .lock()
        .unwrap();
    let path = store.path().to_path_buf();
    let mut data = Snapshot::default();
    // Even if the cancellation gate regresses, this fixture has no remote
    // provider endpoint or real credentials. Only literal loopback.
    let account = Account::new(
        "Paused local fixture",
        Provider::OpenAiCompatible,
        "http://127.0.0.1:1/v1",
        "fixture-model",
    )
    .unwrap();
    let aid = account.id;
    data.add_account(account.clone()).unwrap();
    let mut job = Schedule::new_calendar(
        account.clone(),
        "Paused daily fixture",
        "Exact scheduled fixture prompt",
        conclave::now_ms(),
        CalendarRule::parse_utc("daily@09:30Z").unwrap(),
    )
    .unwrap();
    job.pause();
    let sid = job.id;
    data.add_schedule(job.clone()).unwrap();
    store.save(&data).unwrap();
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
    let handle = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = cell.borrow_mut().take().unwrap();
    let row = SharedString::from(format!("review-run-paused-{sid}"));
    let first = Rc::new(RefCell::new(None::<conclave::Id>));
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            v.navigate(Selection::Schedules, w, cx);
            v.schedule_test_hold_worker = true;
            v.credentials
                .set(aid, "synthetic-fixture-token-never-sent".into())
                .unwrap();
            cx.notify();
        });
        w.render_frame(cx);
        assert!(
            w.try_find(SharedString::from(format!("run-schedule-{sid}")))
                .is_none()
        );
        click_schedule_list_control(w, row.clone(), cx);
        w.render_frame(cx);
        assert!(w.find("paused-schedule-run-confirm").visible());
        assert_ne!(w.find("paused-schedule-run-confirm").disabled(), Some(true));
        assert!(
            gpui_kit::base::test_support::texts(w)
                .iter()
                .any(|t| t.text() == "Exact scheduled fixture prompt")
        );
        *first.borrow_mut() = Some(
            view.read(cx)
                .paused_schedule_run_dialog
                .as_ref()
                .unwrap()
                .review_id(),
        );
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        w.click("paused-schedule-run-cancel", cx);
    })
    .unwrap();
    cx.advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(view.read(cx).paused_schedule_run_dialog.is_none());
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        click_schedule_list_control(w, row.clone(), cx);
        w.render_frame(cx);
        let current = view
            .read(cx)
            .paused_schedule_run_dialog
            .as_ref()
            .unwrap()
            .review_id();
        let old = first.borrow().unwrap();
        assert_ne!(old, current);
        view.update(cx, |v, cx| {
            // A stale callback may neither close nor confirm the new review.
            v.confirm_paused_schedule_run(old, w, cx);
            v.close_paused_schedule_run(old, w, cx);
            assert_eq!(
                v.paused_schedule_run_dialog.as_ref().unwrap().review_id(),
                current
            );
            // Rotating then restoring the same secret changes its opaque
            // generation. The reviewed exact generation cannot be reused.
            v.credentials.set(aid, "rotated-fixture".into()).unwrap();
            v.reconcile_local_drafts();
            v.credentials
                .set(aid, "synthetic-fixture-token-never-sent".into())
                .unwrap();
            v.reconcile_local_drafts();
            cx.notify();
        });
        w.render_frame(cx);
        assert_eq!(w.find("paused-schedule-run-confirm").disabled(), Some(true));
        w.click("paused-schedule-run-confirm", cx);
        assert!(view.read(cx).schedule_test_worker.is_none());
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        w.click("paused-schedule-run-cancel", cx);
    })
    .unwrap();
    cx.advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        click_schedule_list_control(w, row.clone(), cx);
        w.render_frame(cx);
        view.update(cx, |v, cx| v.navigate(Selection::Workspace, w, cx));
        assert!(view.read(cx).paused_schedule_run_dialog.is_none());
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        view.update(cx, |v, cx| v.navigate(Selection::Schedules, w, cx));
    })
    .unwrap();
    cx.advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        click_schedule_list_control(w, row.clone(), cx);
        w.render_frame(cx);
        assert_ne!(w.find("paused-schedule-run-confirm").disabled(), Some(true));
        w.click("paused-schedule-run-confirm", cx);
        w.render_frame(cx);
        let v = view.read(cx);
        assert!(v.paused_schedule_run_dialog.is_none());
        assert!(v.schedule_test_worker.is_some());
        assert_eq!(v.data.schedules[0].next_at_ms, None);
        assert_eq!(v.data.schedules[0].calendar, job.calendar);
        assert!(v.data.schedules[0].pending());
        assert_eq!(v.data.schedules[0].history.len(), 1);
        assert!(v.data.schedules[0].history[0].manual);
        let run = v.data.schedules[0].history[0].id;
        assert_eq!(v.data.messages(aid)[0].id, run);
        assert_eq!(v.data.messages(aid)[0].delivery, Delivery::Sending);
        let durable: Snapshot = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(durable.schedules, v.data.schedules);
        assert_eq!(durable.messages(aid), v.data.messages(aid));
        assert!(!v.data.schedules[0].due(u64::MAX));
        // Explicitly cancel the admitted worker *before* adapter construction.
        // WorkerRoutePin::adapter rejects the cancelled lease, so .send()
        // produces only a synthetic cancellation; no socket is opened.
        view.update(cx, |v, cx| {
            v.busy.get(&aid).unwrap().store(true, Ordering::Release);
            let worker = v.schedule_test_worker.take().unwrap();
            let completion = worker.send();
            let result = v
                .store
                .complete_schedule_worker(
                    &mut v.data,
                    &v.credentials,
                    &mut v.busy,
                    completion,
                    conclave::now_ms(),
                )
                .unwrap();
            assert_eq!(result, Outcome::Unknown);
            v.schedule_tick(cx);
            cx.notify();
        });
        w.render_frame(cx);
        let v = view.read(cx);
        assert!(v.busy.is_empty() && v.schedule_test_worker.is_none());
        assert_eq!(v.data.schedules[0].next_at_ms, None);
        assert_eq!(v.data.schedules[0].history.len(), 1);
        assert_eq!(v.data.schedules[0].history[0].id, run);
        assert_eq!(v.data.schedules[0].history[0].outcome, Outcome::Unknown);
        assert_eq!(v.data.messages(aid).len(), 1);
        assert_eq!(v.data.messages(aid)[0].delivery, Delivery::Unknown);
        let loaded = v.store.load().unwrap();
        assert_eq!(loaded.schedules, v.data.schedules);
        assert_eq!(loaded.messages(aid), v.data.messages(aid));
        assert!(!loaded.schedules[0].due(u64::MAX));
    })
    .unwrap();
}

#[test]
fn native_schedule_delete_review_exact_local_only() {
    for (width, height) in [(1440., 900.), (1024., 768.)] {
        std::thread::Builder::new()
            .name(format!("schedule-delete-review-{width}"))
            .stack_size(64 * 1024 * 1024)
            .spawn(move || exercise_schedule_delete_review(width, height))
            .unwrap()
            .join()
            .unwrap();
    }
}
fn exercise_schedule_delete_review(width: f32, height: f32) {
    use conclave::{
        Delivery, Message, Role,
        schedule::{Outcome, Schedule},
    };
    use std::time::Duration;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let path = store.path().to_path_buf();
    let mut data = Snapshot::default();
    let mut account = Account::new(
        "Fixture Dot",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    account.remote_profile = Some("schedule-fixture-profile".into());
    account.remote_room = Some("schedule-fixture-room".into());
    let aid = account.id;
    data.add_account(account.clone()).unwrap();
    let now = conclave::now_ms();
    let first = data
        .add_schedule(
            Schedule::new(
                account.clone(),
                "First fixture",
                "Old prompt",
                now - 600_000,
                1,
                Some(5),
            )
            .unwrap(),
        )
        .unwrap();
    let second = data
        .add_schedule(
            Schedule::new(
                account.clone(),
                "Second fixture",
                "Future prompt",
                now,
                1440,
                Some(5),
            )
            .unwrap(),
        )
        .unwrap();
    store.save(&data).unwrap();
    assert!(
        store
            .claim_due(&mut data, first, now - 180_000, false, true)
            .unwrap()
            .is_none()
    );
    assert_eq!(data.schedules[0].history[0].outcome, Outcome::Missed);
    data.pause_schedule(first).unwrap();
    data.append(
        aid,
        Message::new(
            Role::Assistant,
            "Preserved fixture chat".into(),
            Some(aid),
            Delivery::Accepted,
        )
        .unwrap(),
    )
    .unwrap();
    store.save(&data).unwrap();
    let original = data.schedules.clone();
    let retained_chat = data.messages(aid).to_vec();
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
                    size: size(px(width), px(height)),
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
    let button = SharedString::from(format!("delete-local-schedule-{first}"));
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| v.navigate(Selection::Schedules, w, cx));
        w.render_frame(cx);
        assert_ne!(w.find(button.clone()).disabled(), Some(true));
        assert_eq!(
            w.find(SharedString::from(format!(
                "delete-local-schedule-{second}"
            )))
            .disabled(),
            Some(true)
        );
        click_schedule_list_control(w, button.clone(), cx);
        w.render_frame(cx);
        assert!(w.find("schedule-delete-confirm").visible());
        assert!(view.read(cx).schedule_delete_dialog.is_some());
        assert_eq!(view.read(cx).data.schedules, original);
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        w.click("schedule-delete-cancel", cx);
    })
    .unwrap();
    cx.advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(view.read(cx).schedule_delete_dialog.is_none());
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        click_schedule_list_control(w, button.clone(), cx);
        w.render_frame(cx);
        w.press("escape", cx);
    })
    .unwrap();
    cx.advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(view.read(cx).schedule_delete_dialog.is_none());
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        click_schedule_list_control(w, button.clone(), cx);
        w.render_frame(cx);
        // A stale review must not delete a newly modified history.
        view.update(cx, |v, cx| {
            v.data.schedules[0].history[0].outcome = Outcome::Busy;
            cx.notify();
        });
        w.render_frame(cx);
        assert_eq!(w.find("schedule-delete-confirm").disabled(), Some(true));
        w.click("schedule-delete-confirm", cx);
        assert_eq!(view.read(cx).data.schedules.len(), 2);
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        w.click("schedule-delete-cancel", cx);
        view.update(cx, |v, cx| {
            v.data.schedules[0] = original[0].clone();
            cx.notify();
        });
    })
    .unwrap();
    cx.advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        click_schedule_list_control(w, button.clone(), cx);
        w.render_frame(cx);
        view.update(cx, |v, cx| v.navigate(Selection::Workspace, w, cx));
        assert!(view.read(cx).schedule_delete_dialog.is_none());
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        view.update(cx, |v, cx| v.navigate(Selection::Schedules, w, cx));
    })
    .unwrap();
    cx.advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        click_schedule_list_control(w, button, cx);
        w.render_frame(cx);
        assert_ne!(w.find("schedule-delete-confirm").disabled(), Some(true));
        w.click("schedule-delete-confirm", cx);
        w.render_frame(cx);
        let v = view.read(cx);
        assert!(v.schedule_delete_dialog.is_none());
        assert_eq!(v.data.schedules, vec![original[1].clone()]);
        assert_eq!(v.data.messages(aid), retained_chat);
        assert_eq!(v.data.account(aid).unwrap(), &account);
        let loaded = v.store.load().unwrap();
        assert_eq!(loaded.schedules, v.data.schedules);
        assert_eq!(loaded.messages(aid), retained_chat);
        assert!(v.credentials.is_empty());
        assert!(v.busy.is_empty());
    })
    .unwrap();
}

#[test]
fn native_group_recipient_roster_action_and_accessibility() {
    std::thread::Builder::new()
        .name("group-recipient-action-fixture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_recipient_action)
        .unwrap()
        .join()
        .unwrap();
}

fn exercise_recipient_action() {
    use super::GroupRecipients;
    use conclave::{Id, RoomMode};
    use std::collections::BTreeSet;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let mut ids = Vec::new();
    for name in ["Alpha", "Beta", "Gamma"] {
        let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some(format!("fixture-profile-{name}"));
        a.remote_room = Some(format!("fixture-room-{name}"));
        ids.push(a.id);
        data.add_account(a).unwrap();
    }
    let [a, b, c]: [Id; 3] = ids.try_into().unwrap();
    let group = data
        .create_owned_room("Recipient fixture", vec![a, b], RoomMode::Manual)
        .unwrap();
    store.save(&data).unwrap();
    let view_cell = Rc::new(RefCell::new(None::<Entity<View>>));
    let capture = view_cell.clone();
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
    let handle = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = view_cell.borrow_mut().take().unwrap();
    let chip = |id| SharedString::from(format!("group-recipient-{id}"));
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click(SharedString::from(format!("room-{group}")), cx);
        assert!(view.read(cx).selection == Selection::Room(group));
        assert_eq!(w.find(chip(a)).selected(), Some(false));
        assert_eq!(w.find(chip(b)).selected(), Some(false));
        assert_eq!(w.find(chip(b)).label(), Some("Recipient Beta"));
        assert!(w.find(chip(b)).visible());
        // Real pointer action updates the same accessible node's selected state.
        w.click(chip(b), cx);
        assert_eq!(w.find(chip(b)).selected(), Some(true));
        assert_eq!(w.find(chip(a)).selected(), Some(false));
        assert_eq!(
            view.read(cx).group_recipients.as_ref().unwrap().selected,
            BTreeSet::from([b])
        );
        let brief_pin = GroupRecipients::presented(
            &view.read(cx).data,
            group,
            view.read(cx).group_recipients.as_ref(),
        )
        .unwrap();
        let before = std::fs::read(view.read(cx).store.path()).unwrap();
        w.click("group-prepare-brief", cx);
        let text = view.read(cx).composer.read(cx).value().to_string();
        assert_eq!(
            text,
            conclave::group_brief::prepare_group_brief(&view.read(cx).data, group).unwrap()
        );
        assert!(
            text.contains("alias=@Alpha")
                && text.contains("alias=@Beta")
                && !text.contains("alias=@Gamma")
        );
        assert!(!super::group_text_has_explicit_recipient(&text));
        assert_eq!(
            super::composer_group_targets(
                &view.read(cx).data,
                group,
                &text,
                view.read(cx).group_recipients.as_ref()
            )
            .unwrap(),
            vec![b]
        );
        assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), before);
        assert!(view.read(cx).data.rooms[0].queue.is_empty());
        assert_eq!(w.find("group-prepare-brief").disabled(), Some(true));
        view.update(cx, |v, cx| {
            v.prepare_group_brief(&brief_pin, w, cx);
            assert_eq!(v.composer.read(cx).value().as_ref(), text);
            assert_eq!(
                v.group_recipients.as_ref().unwrap().selected,
                BTreeSet::from([b])
            );
            assert_eq!(std::fs::read(v.store.path()).unwrap(), before);
            v.composer
                .update(cx, |i, cx| i.set_value("Local draft remains", w, cx));
        });
        // Actual keyboard Tab traversal from the existing workspace focus
        // scope; the textarea may own Shift-Tab as an editing command.
        let root_focus = view.read(cx).shortcut_focus.clone();
        root_focus.focus(w, cx);
        w.render_frame(cx);
        for _ in 0..64 {
            if w.find(chip(b)).focused() == Some(true) {
                break;
            }
            w.press("tab", cx);
        }
        assert_eq!(
            w.find(chip(b)).focused(),
            Some(true),
            "recipient must be keyboard reachable"
        );
        w.press("enter", cx);
        assert_eq!(w.find(chip(b)).selected(), Some(false));
        w.press("space", cx);
        assert_eq!(w.find(chip(b)).selected(), Some(true));
        assert_eq!(w.find(chip(b)).focused(), Some(true));
        assert_eq!(
            view.read(cx).composer.read(cx).value().as_ref(),
            "Local draft remains"
        );
        let before_add = GroupRecipients::presented(
            &view.read(cx).data,
            group,
            view.read(cx).group_recipients.as_ref(),
        )
        .unwrap();
        view.update(cx, |v, cx| {
            // Simulate a roster mutation between a painted frame and its
            // queued button action. Preserve the old selection for proof.
            v.data.add_owned_member(group, c).unwrap();
            v.store.save(&v.data).unwrap();
            let after_add = std::fs::read(v.store.path()).unwrap();
            v.composer.update(cx, |i, cx| i.set_value("", w, cx));
            v.prepare_group_brief(&before_add, w, cx);
            assert!(v.composer.read(cx).value().is_empty());
            assert_eq!(std::fs::read(v.store.path()).unwrap(), after_add);
            v.composer
                .update(cx, |i, cx| i.set_value("Local draft remains", w, cx));
            v.choose_group_recipient(&before_add, None, true, w, cx);
            assert!(v.status.contains("choices changed"));
            assert_eq!(
                v.group_recipients.as_ref().unwrap().selected,
                BTreeSet::from([b])
            );
            assert_eq!(std::fs::read(v.store.path()).unwrap(), after_add);
            assert_eq!(v.composer.read(cx).value().as_ref(), "Local draft remains");
        });
        w.render_frame(cx);
        assert_eq!(w.find(chip(c)).selected(), Some(false));
        let current_empty = GroupRecipients::presented(
            &view.read(cx).data,
            group,
            view.read(cx).group_recipients.as_ref(),
        )
        .unwrap();
        // Deliberate new All action against the now-painted three-member roster.
        w.click("group-recipient-all", cx);
        for id in [a, b, c] {
            assert_eq!(w.find(chip(id)).selected(), Some(true));
        }
        let before_rejoin = GroupRecipients::presented(
            &view.read(cx).data,
            group,
            view.read(cx).group_recipients.as_ref(),
        )
        .unwrap();
        view.update(cx, |v, cx| {
            let before = std::fs::read(v.store.path()).unwrap();
            // Old same-roster click cannot undo a more recent selection.
            v.choose_group_recipient(&current_empty, Some(b), false, w, cx);
            assert!(v.status.contains("choices changed"));
            assert_eq!(
                v.group_recipients.as_ref().unwrap().selected,
                BTreeSet::from([a, b, c])
            );
            assert_eq!(std::fs::read(v.store.path()).unwrap(), before);
            let epoch = v.data.rooms[0].member_epoch(b).unwrap();
            v.data.remove_owned_member(group, b).unwrap();
            v.data.add_owned_member(group, b).unwrap();
            assert_ne!(v.data.rooms[0].member_epoch(b).unwrap(), epoch);
            v.store.save(&v.data).unwrap();
            let after_rejoin = std::fs::read(v.store.path()).unwrap();
            // Same local UUID, different membership epoch. A stale Toggle
            // or Clear cannot silently select the new member or erase intent.
            for (member, all) in [(Some(b), false), (None, false), (None, true)] {
                v.choose_group_recipient(&before_rejoin, member, all, w, cx);
                assert!(v.status.contains("choices changed"));
                assert_eq!(
                    v.group_recipients.as_ref().unwrap().selected,
                    BTreeSet::from([a, b, c])
                );
                assert_eq!(std::fs::read(v.store.path()).unwrap(), after_rejoin);
            }
            assert_eq!(v.composer.read(cx).value().as_ref(), "Local draft remains");
        });
        w.render_frame(cx);
        assert_eq!(w.find(chip(b)).selected(), Some(false));
        w.click(chip(b), cx);
        assert_eq!(w.find(chip(b)).selected(), Some(true));
        let v = view.read(cx);
        assert_eq!(
            v.group_recipients.as_ref().unwrap().selected,
            BTreeSet::from([b])
        );
        assert!(v.group_recipients.as_ref().unwrap().matches(&v.data, group));
        assert!(v.data.rooms[0].messages.is_empty() && v.data.rooms[0].queue.is_empty());
        assert!(v.credentials.is_empty() && v.busy.is_empty());
        assert_eq!(v.composer.read(cx).value().as_ref(), "Local draft remains");
        // Simulate a previously approved multi-recipient queue. The next
        // control names its actual head, including first-occurrence order.
        view.update(cx, |v, cx| {
            v.data.rooms[0]
                .submit("Synthetic ordered queue".into(), &[b, a, b])
                .unwrap();
            v.store.save(&v.data).unwrap();
            cx.notify();
        });
        w.render_frame(cx);
        assert_eq!(w.find("next-group-target").label(), Some("Send next: Beta"));
        let [first_turn, second_turn]: [conclave::Id; 2] = view.read(cx).data.rooms[0]
            .queue
            .iter()
            .map(|turn| turn.id)
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        let dispatch_row = |turn| SharedString::from(format!("group-dispatch-row-{turn}"));
        let first_row = w.find(dispatch_row(first_turn));
        let second_row = w.find(dispatch_row(second_turn));
        assert!(first_row.bounds().origin.y < second_row.bounds().origin.y);
        assert!(first_row.role().is_none() && first_row.focused().is_none());
        let painted = gpui_kit::base::test_support::texts(w);
        for (row, name) in [(&first_row, "Beta"), (&second_row, "Alpha")] {
            for expected in [name, "Queued", "Synthetic ordered queue"] {
                assert!(
                    painted
                        .iter()
                        .any(|t| t.text() == expected && t.path().starts_with(row.path())),
                    "missing exact checklist row text: {expected}"
                );
            }
            assert!(!painted.iter().any(
                |t| t.text().contains("Sending (claimed)") && t.path().starts_with(row.path())
            ));
        }
        let prior = super::GroupNextTurnPin::capture(
            &view.read(cx).data,
            &view.read(cx).credentials,
            group,
        )
        .unwrap();
        view.update(cx, |v, cx| {
            // The old callback cannot dispatch a different queue head even
            // if it is still the same owning group, and no credentials are used.
            v.data.rooms[0].queue.pop_front();
            v.store.save(&v.data).unwrap();
            let bytes = std::fs::read(v.store.path()).unwrap();
            v.dispatch_painted_group_target(&prior, w, cx);
            assert!(v.status.contains("Nothing sent"));
            assert_eq!(std::fs::read(v.store.path()).unwrap(), bytes);
            assert!(v.busy.is_empty() && v.data.messages(a).is_empty());
            assert_eq!(v.data.rooms[0].queue.front().unwrap().member, a);
        });
        w.render_frame(cx);
        assert_eq!(
            w.find("next-group-target").label(),
            Some("Send next: Alpha")
        );
        // In this synthetic fixture the credential is deliberately missing;
        // a real pointer click must not create a journal or network task.
        let bytes = std::fs::read(view.read(cx).store.path()).unwrap();
        w.click("next-group-target", cx);
        assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), bytes);
        assert!(view.read(cx).busy.is_empty() && view.read(cx).data.rooms[0].active.is_none());
        assert_eq!(view.read(cx).data.rooms[0].queue.front().unwrap().member, a);
        assert!(w.try_find(dispatch_row(first_turn)).is_none());
        // Exercise only the durable local claim, never its transport.
        view.update(cx, |v, cx| {
            let claim = v
                .store
                .claim_dot_room_turn(&mut v.data, group, true)
                .unwrap()
                .unwrap();
            assert_eq!(claim.turn(), second_turn);
            assert!(v.busy.is_empty() && v.credentials.is_empty());
            cx.notify();
        });
        w.render_frame(cx);
        let row = w.find(dispatch_row(second_turn));
        let painted = gpui_kit::base::test_support::texts(w);
        assert!(
            painted
                .iter()
                .any(|t| t.text() == "Sending (claimed)" && t.path().starts_with(row.path()))
        );
        assert!(
            !painted
                .iter()
                .any(|t| ["Done", "Final", "Accepted reply"].contains(&t.text())
                    && t.path().starts_with(row.path()))
        );
    })
    .unwrap();
    cx.run_until_parked();
    let frame = cx
        .capture_screenshot(handle)
        .expect("native recipient interaction frame");
    assert!(frame.pixels().any(|p| p.0 != frame.get_pixel(0, 0).0));
    println!(
        "Group recipient roster witness: pointer+keyboard selected accessibility; stale All/Toggle/Clear reject roster, earlier selected set, and rejoin epoch; no send or draft loss."
    );
}

#[test]
fn native_group_forward_exact_displayed_review() {
    std::thread::Builder::new()
        .name("group-forward-review-fixture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_group_forward_review)
        .unwrap()
        .join()
        .unwrap();
}
fn exercise_group_forward_review() {
    use conclave::{
        Delivery, Id, Message, Role, RoomMode,
        dot_celsius::{CelsiusEvent, CelsiusObservation},
        room_async_projection::RoomProjection,
    };
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let mut ids = Vec::new();
    for name in ["Source", "First recipient", "Second recipient"] {
        let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some(format!("fixture-profile-{}", a.id));
        a.remote_room = Some(format!("fixture-room-{}", a.id));
        ids.push(a.id);
        data.add_account(a).unwrap();
    }
    let [author, first, second]: [Id; 3] = ids.try_into().unwrap();
    let group = data
        .create_owned_room(
            "Forward fixture",
            vec![author, first, second],
            RoomMode::Manual,
        )
        .unwrap();
    let joined = data.rooms[0].member_epoch(author).unwrap().joined_at_ms;
    let a = data.account(author).unwrap().clone();
    let pin = RoomProjection::capture(&data, author, group, joined).unwrap();
    let mut message = Message::new(
        Role::Assistant,
        "@Second_recipient review exact synthetic contribution".into(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    message.remote_id = Some("fixture-forward-source".into());
    message.created_at_ms = joined + 1;
    let observation = CelsiusObservation {
        account: author,
        profile: a.remote_profile.unwrap(),
        room: a.remote_room.unwrap(),
        event: CelsiusEvent::Message {
            message: Box::new(message),
            update: false,
        },
    };
    assert_eq!(
        pin.merge_celsius(&mut data, observation)
            .unwrap()
            .group
            .added,
        1
    );
    let source = data.rooms[0].messages[0].id;
    store.save(&data).unwrap();
    let before = std::fs::read(store.path()).unwrap();
    let view_cell = Rc::new(RefCell::new(None::<Entity<View>>));
    let capture = view_cell.clone();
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
                    size: size(px(1440.), px(1000.)),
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
    let handle = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = view_cell.borrow_mut().take().unwrap();
    let forward = |target| SharedString::from(format!("forward-{source}-{target}"));
    let manual = |v: &View, target| {
        let row = &v.data.rooms[0].messages[0];
        let pin = conclave::artifact_gallery::GroupReplyScope::capture(&v.data, group)
            .unwrap()
            .pin(row)
            .unwrap();
        v.manual_forward_pin(&pin, row, target).unwrap()
    };
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click(SharedString::from(format!("room-{group}")), cx);
        view.update(cx, |v, _| v.set_group_watch(None));
        let stale_empty = manual(view.read(cx), first);
        w.click(forward(first), cx);
        let one = view.read(cx).group_forward.as_ref().unwrap().id();
        assert_eq!(
            view.read(cx)
                .group_forward
                .as_ref()
                .unwrap()
                .draft()
                .target()
                .id,
            first
        );
        assert!(w.find("group-forward-confirm").visible());
        let cue_id = SharedString::from(format!("group-mentioned-handoff-{source}-{second}"));
        assert!(w.find(cue_id.clone()).visible());
        assert!(
            w.try_find(SharedString::from(format!(
                "group-mentioned-handoff-{source}-{first}"
            )))
            .is_none()
        );
        let cue = {
            let v = view.read(cx);
            let row = &v.data.rooms[0].messages[0];
            let pin = conclave::artifact_gallery::GroupReplyScope::capture(&v.data, group)
                .unwrap()
                .pin(row)
                .unwrap();
            let cue = super::group_reply::presented_handoffs(&v.data, &v.credentials, &pin, row)
                .into_iter()
                .next()
                .unwrap();
            v.mentioned_forward_pin(cue, row).unwrap()
        };
        view.update(cx, |v, cx| {
            v.prepare_painted_group_forward(&stale_empty, w, cx);
            assert_eq!(v.group_forward.as_ref().unwrap().id(), one);
            v.credentials.set(second, "fixture-only".into()).unwrap();
            v.prepare_painted_group_forward(&cue, w, cx);
            assert_eq!(v.group_forward.as_ref().unwrap().id(), one);
            assert_eq!(std::fs::read(v.store.path()).unwrap(), before);
            v.credentials.remove(second);
        });
        w.render_frame(cx);
        w.click(cue_id, cx);
        let two = view.read(cx).group_forward.as_ref().unwrap().id();
        assert_ne!(one, two);
        assert_eq!(
            w.find("group-forward-confirm").label(),
            Some("Confirm forward to Second recipient")
        );
        assert_eq!(
            view.read(cx)
                .group_forward
                .as_ref()
                .unwrap()
                .draft()
                .target()
                .id,
            second
        );
        view.update(cx, |v, cx| {
            let watch = v.group_watch;
            // The old cue still resolves the exact same current contribution,
            // but was painted before the newer review. It cannot replace it.
            v.prepare_painted_group_forward(&cue, w, cx);
            assert_eq!(v.group_forward.as_ref().unwrap().id(), two);
            let stale = manual(v, first);
            let original = v.data.clone();
            let account = v.data.account(author).unwrap().clone();
            let projection = RoomProjection::capture(&v.data, author, group, joined).unwrap();
            let mut changed = v.data.messages(author)[0].clone();
            changed.text = "@Second_recipient revised synthetic contribution".into();
            assert_eq!(
                projection
                    .merge_celsius(
                        &mut v.data,
                        CelsiusObservation {
                            account: author,
                            profile: account.remote_profile.unwrap(),
                            room: account.remote_room.unwrap(),
                            event: CelsiusEvent::Message {
                                message: Box::new(changed),
                                update: true
                            },
                        }
                    )
                    .unwrap()
                    .group
                    .updated,
                1
            );
            assert!(v.data.rooms[0].messages[0].text.contains("revised"));
            // Even a *valid* replacement source revision is not the painted
            // action. Leave the existing review intact, not a new forward.
            v.prepare_painted_group_forward(&stale, w, cx);
            assert_eq!(v.group_forward.as_ref().unwrap().id(), two);
            v.data = original.clone();
            let epoch = v.data.rooms[0].member_epoch(first).unwrap();
            v.data.remove_owned_member(group, first).unwrap();
            v.data.add_owned_member(group, first).unwrap();
            assert_ne!(v.data.rooms[0].member_epoch(first).unwrap(), epoch);
            v.prepare_painted_group_forward(&stale, w, cx);
            assert_eq!(v.group_forward.as_ref().unwrap().id(), two);
            v.data = original;
            v.credentials
                .set(author, "synthetic-not-used".into())
                .unwrap();
            assert!(!v.group_forward.as_ref().unwrap().current_scope(v));
            v.prepare_painted_group_forward(&stale, w, cx);
            assert_eq!(v.group_forward.as_ref().unwrap().id(), two);
            v.credentials.remove(author);
            let reviewed = v
                .group_forward
                .as_ref()
                .unwrap()
                .draft()
                .prompt()
                .to_owned();
            // Simulate a queued callback from the first painted review; its
            // old confirmation must not queue the replacement recipient.
            v.confirm_group_forward(group, one, w, cx);
            assert!(v.status.contains("review changed"));
            assert_eq!(v.group_forward.as_ref().unwrap().id(), two);
            assert_eq!(
                v.group_forward.as_ref().unwrap().draft().target().id,
                second
            );
            assert_eq!(v.group_forward.as_ref().unwrap().draft().prompt(), reviewed);
            v.discard_group_forward(group, one, w, cx);
            assert_eq!(v.group_forward.as_ref().unwrap().id(), two);
            assert_eq!(v.group_watch, watch);
            assert!(v.data.rooms[0].queue.is_empty() && v.data.rooms[0].active.is_none());
            assert_eq!(v.data.rooms[0].messages.len(), 1);
            assert_eq!(std::fs::read(v.store.path()).unwrap(), before);
            assert!(v.busy.is_empty() && v.credentials.is_empty());
        });
        w.render_frame(cx);
        assert!(w.find("group-forward-review").visible());
        // Even a second presentation of the identical source/target has a
        // distinct review identity: no old callback may consume it.
        w.click(forward(second), cx);
        let three = view.read(cx).group_forward.as_ref().unwrap().id();
        assert_ne!(two, three);
        view.update(cx, |v, cx| {
            v.confirm_group_forward(group, two, w, cx);
            assert_eq!(v.group_forward.as_ref().unwrap().id(), three);
            assert!(v.data.rooms[0].queue.is_empty() && v.busy.is_empty());
            assert_eq!(std::fs::read(v.store.path()).unwrap(), before);
        });
        w.render_frame(cx);
        // Actual current Discard clears only the review, no send or queue.
        w.click("group-forward-discard", cx);
        view.update(cx, |v, cx| {
            assert!(v.group_forward.is_none());
            // Empty review ABA: an old pre-open action cannot undo discard.
            v.prepare_painted_group_forward(&stale_empty, w, cx);
            assert!(v.group_forward.is_none());
            let old_route = manual(v, first);
            v.navigate(Selection::Workspace, w, cx);
            v.navigate(Selection::Room(group), w, cx);
            v.set_group_watch(None);
            assert!(v.selection == Selection::Room(group));
            v.prepare_painted_group_forward(&old_route, w, cx);
            assert!(v.group_forward.is_none());
        });
        let v = view.read(cx);
        assert!(v.group_forward.is_none());
        assert!(v.data.rooms[0].queue.is_empty() && v.data.rooms[0].active.is_none());
        assert_eq!(std::fs::read(v.store.path()).unwrap(), before);
        assert!(v.busy.is_empty() && v.credentials.is_empty());
    })
    .unwrap();
    cx.run_until_parked();
    let frame = cx
        .capture_screenshot(handle)
        .expect("actual native forward review frame");
    assert!(frame.pixels().any(|p| p.0 != frame.get_pixel(0, 0).0));
    println!(
        "Forward scope witness: actual replacement review and discard clicks, stale confirmation/discard rejected by exact review identity, no queue/worker/provider."
    );
}

#[test]
fn native_roomless_profiles_are_visible_but_not_selectable() {
    std::thread::Builder::new()
        .name("roomless-profile-fixture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_roomless_profiles)
        .unwrap()
        .join()
        .unwrap();
}

fn exercise_roomless_profiles() {
    use conclave::dot::parse_profile_roster;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let account = Account::new(
        "Synthetic owner",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    let id = account.id;
    data.add_account(account.clone()).unwrap();
    store.save(&data).unwrap();
    let baseline = std::fs::read(store.path()).unwrap();
    let roster = parse_profile_roster(&serde_json::json!({"items":[
        {"id":"fixture-ready","display_name":"Ready Dot","messaging_room_id":"fixture-ready-room"},
        {"id":"fixture-roomless","display_name":"Waiting Dot","status":"initializing"},
        {"id":"fixture-unknown","display_name":"Unknown Dot","messagingRoomId":null}
    ]}))
    .unwrap();
    let confirmed = parse_profile_roster(&serde_json::json!({"items":[
        {"id":"fixture-ready","display_name":"Ready Dot","messaging_room_id":"fixture-ready-room"},
        {"id":"fixture-roomless","display_name":"Waiting Dot","messaging_room_id":"fixture-new-room"}
    ]})).unwrap();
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
                    size: size(px(1024.), px(768.)),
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
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            // An unbound account cannot auto-watch an actual Dot room.
            // All roster observations are parsed synthetic local fixtures.
            v.credentials
                .set(id, "synthetic-roomless-fixture-token".into())
                .unwrap();
            v.record_dot_roster(&account, roster.clone());
            cx.notify();
        });
        w.render_frame(cx);
        w.click(SharedString::from(format!("account-{id}")), cx);
        if !view.read(cx).inspector {
            w.click("toggle-inspector", cx);
        }
        crate::open_inspector_section(w, "dot-pane-Dots", cx);
        reveal_other_profile_runtime_control(w, "roomless-dot-fixture-roomless", cx);
        let row = w.find("roomless-dot-fixture-roomless");
        assert!(row.visible());
        assert_eq!(row.label(), Some("Waiting Dot • no room reported"));
        assert_eq!(row.disabled(), Some(true));
        assert_eq!(
            w.find("roomless-dot-fixture-unknown").label(),
            Some("Unknown Dot • no room reported")
        );
        assert_eq!(
            w.find("roomless-dot-fixture-unknown").disabled(),
            Some(true)
        );
        assert!(w.find_all("dot-fixture-roomless").is_empty());
        assert!(
            w.find_all("review-runtime-profile-fixture-roomless")
                .is_empty()
        );
        assert!(
            w.find_all("review-delete-profile-fixture-roomless")
                .is_empty()
        );
        assert_eq!(w.find("dot-create-preview").disabled(), Some(true));
        assert_ne!(w.find("dot-fixture-ready").disabled(), Some(true));
        // Do not click any enabled control that could contact the provider.
        assert_eq!(view.read(cx).observed_roomless_profiles(&account).len(), 2);
        view.update(cx, |v, cx| {
            v.credentials
                .set(id, "synthetic-other-credential".into())
                .unwrap();
            v.credentials
                .set(id, "synthetic-roomless-fixture-token".into())
                .unwrap();
            assert!(v.observed_roomless_profiles(&account).is_empty());
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.find_all("roomless-dot-fixture-roomless").is_empty());
        view.update(cx, |v, cx| {
            v.record_dot_roster(&account, confirmed);
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.find_all("roomless-dot-fixture-roomless").is_empty());
        assert_eq!(w.find("dot-fixture-roomless").label(), Some("Waiting Dot"));
        assert_ne!(w.find("dot-fixture-roomless").disabled(), Some(true));
        let v = view.read(cx);
        assert!(v.data.account(id).unwrap().remote_profile.is_none());
        assert!(v.data.account(id).unwrap().remote_room.is_none());
        assert!(v.busy.is_empty());
        assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
    })
    .unwrap();
}

#[test]
fn native_schedule_tick_uses_fresh_decision_clock_for_each_due_row() {
    std::thread::Builder::new()
        .name("schedule-decision-clock".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_schedule_decision_clock)
        .unwrap()
        .join()
        .unwrap();
}

fn exercise_schedule_decision_clock() {
    use conclave::{
        Delivery,
        schedule::{Outcome, Schedule},
    };
    use std::sync::atomic::Ordering;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let path = store.path().to_owned();
    let mut state = Snapshot::default();
    // Actual local network is never used: literal loopback endpoints and
    // an explicitly held worker. The injected clock is a pure test input.
    let slot = conclave::now_ms() + 24 * 60 * 60 * 1000;
    let mut accounts = Vec::new();
    let mut schedules = Vec::new();
    for i in 0..3 {
        let account = Account::new(
            &format!("Clock fixture {i}"),
            Provider::OpenAiCompatible,
            "http://127.0.0.1:1/v1",
            "fixture-model",
        )
        .unwrap();
        accounts.push(account.id);
        state.add_account(account.clone()).unwrap();
        schedules.push(
            state
                .add_schedule(
                    Schedule::new(
                        account,
                        &format!("Job {i}"),
                        "Exact local prompt",
                        slot - 60_000,
                        1,
                        Some(60),
                    )
                    .unwrap(),
                )
                .unwrap(),
        );
    }
    store.save(&state).unwrap();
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
                let view = cx.new(move |cx| View::new(store, state, w, cx));
                *capture.borrow_mut() = Some(view.clone());
                view
            },
        )
    });
    cx.run_until_parked();
    let handle = cx.update(|cx| cx.windows().last().copied()).unwrap();
    drop(opening);
    let view = cell.borrow_mut().take().unwrap();
    cx.update_window(handle, |_, _, cx| {
        view.update(cx, |v, cx| {
            v.schedule_test_hold_worker = true;
            for &aid in &accounts {
                v.credentials
                    .set(aid, "synthetic-clock-fixture".into())
                    .unwrap();
            }
            let mut times = [slot, slot + 10, slot + 60_001, slot - 1].into_iter();
            v.schedule_tick_with_clock(cx, || times.next().unwrap());
            assert!(times.next().is_none());
            let first = &v.data.schedules[0];
            assert_eq!(first.id, schedules[0]);
            assert_eq!(first.history.len(), 1);
            assert_eq!(first.history[0].outcome, Outcome::Claimed);
            assert_eq!(first.history[0].slot_ms, slot);
            assert_eq!(first.history[0].decision_at_ms, Some(slot + 10));
            assert_eq!(v.data.messages(accounts[0])[0].delivery, Delivery::Sending);
            assert!(v.schedule_test_worker.is_some());
            let delayed = &v.data.schedules[1];
            assert_eq!(delayed.history.len(), 1);
            assert_eq!(delayed.history[0].outcome, Outcome::Missed);
            assert_eq!(delayed.history[0].decision_at_ms, Some(slot + 60_001));
            assert_eq!(delayed.history[0].finished_ms, Some(slot + 60_001));
            assert_eq!(delayed.next_at_ms, Some(slot + 60 * 60 * 1000));
            assert!(v.data.messages(accounts[1]).is_empty());
            let rollback = &v.data.schedules[2];
            assert_eq!(rollback.next_at_ms, Some(slot));
            assert!(rollback.history.is_empty());
            assert!(v.data.messages(accounts[2]).is_empty());
            let durable: Snapshot = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            assert_eq!(durable.schedules, v.data.schedules);
            assert!(v.status.contains("skipped"));

            // Synthetic historical target removal: a due row can safely
            // pause without a history record; status must not tell the
            // user to look for a nonexistent new run.
            v.data.accounts.retain(|a| a.id != accounts[2]);
            v.credentials.remove(accounts[2]);
            let mut times = [slot, slot].into_iter();
            v.schedule_tick_with_clock(cx, || times.next().unwrap());
            assert!(times.next().is_none());
            assert!(v.data.schedules[2].history.is_empty());
            assert_eq!(v.data.schedules[2].next_at_ms, None);
            assert!(v.status.contains("no new run recorded"));
            let durable: Snapshot = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            assert_eq!(durable.schedules, v.data.schedules);

            // Retire the admitted worker before adapter construction.
            v.busy
                .get(&accounts[0])
                .unwrap()
                .store(true, Ordering::Release);
            let worker = v.schedule_test_worker.take().unwrap();
            let completion = worker.send();
            assert_eq!(
                v.store
                    .complete_schedule_worker(
                        &mut v.data,
                        &v.credentials,
                        &mut v.busy,
                        completion,
                        slot + 60_002
                    )
                    .unwrap(),
                Outcome::Unknown
            );
            assert_eq!(
                v.data.schedules[0].history[0].decision_at_ms,
                Some(slot + 10)
            );
            assert_eq!(v.data.messages(accounts[0]).len(), 1);
            assert_eq!(v.data.messages(accounts[0])[0].delivery, Delivery::Unknown);
            assert!(v.schedule_test_worker.is_none() && v.busy.is_empty());
            assert!(v.data.messages(accounts[1]).is_empty());
        });
    })
    .unwrap();
}
