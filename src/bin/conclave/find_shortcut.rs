//! BotArk's Find-in-conversation keyboard entry. Reuse the actual local
//! direct/group search sessions, not the separate global search route.
use super::*;
use gpui_kit::component::WindowExt as _;

impl View {
    pub(super) fn keyboard_find_transcript(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.app_settings_open
            || self.adding
            || self.room_creating
            || self.group_management
            || self.workbench_tool.is_some()
            || self.command_palette.is_some()
            || self.saved_document.is_some()
            || self.direct_reader.is_some()
            || self.vault_busy
        {
            return;
        }
        match self.selection {
            Selection::Account(id) => {
                let Some(account) = self
                    .direct_search_account()
                    .filter(|a| a.id == id)
                    .filter(|a| a.provider != Provider::Dot || self.dot_pane != DotPane::Native)
                else {
                    return;
                };
                if self
                    .data
                    .active_account(id, conclave::active_route::RouteUse::Direct)
                    .is_err()
                {
                    return;
                }
                if self
                    .direct_search
                    .as_ref()
                    .is_some_and(|find| &find.account == account)
                {
                    // Repeated Ctrl+F focuses/selects the existing query,
                    // never toggles it closed or replaces the draft.
                    self.direct_search_query
                        .read(cx)
                        .focus_handle(cx)
                        .focus(w, cx);
                    self.direct_search_query
                        .update(cx, |input, cx| input.select_all(w, cx));
                    cx.notify();
                } else {
                    self.toggle_direct_search(id, w, cx);
                }
            }
            Selection::Room(room) => self.keyboard_open_group_find(room, w, cx),
            _ => {}
        }
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    use std::{cell::RefCell, rc::Rc};

    #[::core::prelude::v1::test]
    fn native_ctrl_f_current_direct_and_long_group_preserves_drafts_and_dialog() {
        for (width, height) in [(1440., 900.), (1024., 768.)] {
            std::thread::Builder::new()
                .name(format!("transcript-find-key-{width}"))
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
        let a = Account::new(
            "Shortcut direct",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let b = Account::new(
            "Shortcut member",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let (direct, member) = (a.id, b.id);
        data.add_account(a).unwrap();
        data.add_account(b).unwrap();
        let mut direct_hits = Vec::new();
        for i in 0..24 {
            let match_row = i == 0 || i == 18;
            let mut row = Message::new(
                Role::Assistant,
                if match_row {
                    format!("Direct needle {i}")
                } else {
                    format!("Direct filler {i}")
                },
                None,
                Delivery::Accepted,
            )
            .unwrap();
            row.created_at_ms = i + 1;
            if match_row {
                direct_hits.push(row.id);
            }
            data.append(direct, row).unwrap();
        }
        let private = data
            .append(
                member,
                Message::new(
                    Role::Assistant,
                    "Private unrelated needle sentinel".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        let group = data
            .create_owned_room("Long shortcut group", vec![member], RoomMode::Manual)
            .unwrap();
        let mut group_hits = Vec::new();
        for i in 0..600 {
            let match_row = i == 1 || i == 420;
            let mut row = Message::new(
                Role::User,
                if match_row {
                    format!("Public needle {i}")
                } else {
                    format!("Public filler {i}")
                },
                None,
                Delivery::Accepted,
            )
            .unwrap();
            row.created_at_ms = i + 1;
            if match_row {
                group_hits.push(row.id);
            }
            data.rooms[0].messages.push(row);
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
        cx.update(|app| {
            gpui_kit::init(app);
            bind_navigation_keys(app);
        });
        let opening = cx.update(move |app| {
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
                app,
                move |w, app| {
                    let v = app.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        cx.run_until_parked();
        let window = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        let node = |id| SharedString::from(format!("chat-message-{id}"));
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            w.press("ctrl-f", app);
            assert!(view.read(app).direct_search.is_none() && view.read(app).group_find.is_none());
            view.update(app, |v, cx| {
                v.navigate(Selection::Account(direct), w, cx);
                v.composer.read(cx).focus_handle(cx).focus(w, cx);
                cx.notify();
            });
            w.render_frame(app);
            w.input("preserve direct composer draft", app);
            assert!(
                view.read(app)
                    .composer
                    .read(app)
                    .focus_handle(app)
                    .is_focused(w)
            );
            // Real Ctrl+F from the stock GPUI Textarea's Input context.
            w.press("ctrl-f", app);
            w.render_frame(app);
            assert!(w.find("direct-transcript-search").visible());
            assert!(
                view.read(app)
                    .direct_search_query
                    .read(app)
                    .focus_handle(app)
                    .is_focused(w)
            );
            assert_eq!(
                view.read(app).composer.read(app).value().as_ref(),
                "preserve direct composer draft"
            );
            w.input("needle", app);
            w.render_frame(app);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            assert_eq!(
                view.read(app).direct_search.as_ref().unwrap().selected,
                Some(direct_hits[0])
            );
            w.click("direct-search-next", app);
            w.render_frame(app);
            assert_eq!(
                view.read(app).direct_search.as_ref().unwrap().selected,
                Some(direct_hits[1])
            );
            // Same key from the search Input refocuses/selects the query,
            // leaves current match, and does not toggle it closed.
            w.press("ctrl-f", app);
            w.render_frame(app);
            let v = view.read(app);
            assert_eq!(v.direct_search_query.read(app).value().as_ref(), "needle");
            assert_eq!(v.direct_search_query.read(app).selected_range(), 0..6);
            assert_eq!(
                v.direct_search.as_ref().unwrap().selected,
                Some(direct_hits[1])
            );
            assert!(
                v.direct_search_query
                    .read(app)
                    .focus_handle(app)
                    .is_focused(w)
            );
            assert_eq!(
                v.composer.read(app).value().as_ref(),
                "preserve direct composer draft"
            );
            w.click("direct-search-toggle", app);
            w.render_frame(app);
            assert!(view.read(app).direct_search.is_none());
            // Explicitly clear only our synthetic local draft. Stock
            // inspector Input is outside the transcript key context.
            view.update(app, |v, cx| {
                v.composer.update(cx, |i, cx| i.set_value("", w, cx));
                v.dot_pane = DotPane::Settings;
                v.inspector = true;
                v.secret
                    .update(cx, |i, cx| i.set_value("synthetic inspector input", w, cx));
                cx.notify();
            });
            w.render_frame(app);
            view.update(app, |v, cx| v.secret.read(cx).focus_handle(cx).focus(w, cx));
            assert!(
                view.read(app)
                    .secret
                    .read(app)
                    .focus_handle(app)
                    .is_focused(w)
            );
            w.press("ctrl-f", app);
            w.render_frame(app);
            assert!(view.read(app).direct_search.is_none());
            assert_eq!(
                view.read(app).secret.read(app).value().as_ref(),
                "synthetic inspector input"
            );
            view.update(app, |v, cx| {
                v.secret.update(cx, |i, cx| i.set_value("", w, cx));
                v.composer.read(cx).focus_handle(cx).focus(w, cx);
                cx.notify();
            });
            w.press("ctrl-k", app);
            w.render_frame(app);
            assert!(view.read(app).command_palette.is_some());
            assert!(w.has_active_dialog(app));
            w.press("ctrl-f", app);
            assert!(view.read(app).command_palette.is_some());
            assert!(
                view.read(app).direct_search.is_none()
                    && view.read(app).selection == Selection::Account(direct)
            );
            w.press("escape", app);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                v.navigate(Selection::Room(group), w, cx);
                assert!(v.group_watch.is_some() && v.credentials.is_empty());
                v.set_group_watch(None);
                v.composer.read(cx).focus_handle(cx).focus(w, cx);
                cx.notify();
            });
            w.render_frame(app);
            assert!(view.read(app).virtual_group.is_some());
            w.input("preserve group composer draft", app);
            w.press("ctrl-f", app);
            w.render_frame(app);
            assert!(w.find("group-transcript-search").visible());
            assert!(
                view.read(app)
                    .group_find_query
                    .read(app)
                    .focus_handle(app)
                    .is_focused(w)
            );
            assert!(view.read(app).direct_search.is_none());
            w.input("needle", app);
            w.render_frame(app);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            assert_eq!(
                view.read(app).group_find_selected(group),
                Some(group_hits[0])
            );
            let labels = gpui_kit::base::test_support::texts(w);
            assert!(labels.iter().any(|t| t.visible() && t.text() == "1 / 2"));
            w.click("group-search-next", app);
            w.render_frame(app);
            assert_eq!(
                view.read(app).group_find_selected(group),
                Some(group_hits[1])
            );
            assert!(w.find(node(group_hits[1])).visible());
            assert!(w.try_find(node(private)).is_none());
            w.press("ctrl-f", app);
            w.render_frame(app);
            let v = view.read(app);
            assert_eq!(v.group_find_query.read(app).value().as_ref(), "needle");
            assert_eq!(v.group_find_query.read(app).selected_range(), 0..6);
            assert!(v.group_find_query.read(app).focus_handle(app).is_focused(w));
            assert_eq!(v.group_find_selected(group), Some(group_hits[1]));
            assert_eq!(
                v.composer.read(app).value().as_ref(),
                "preserve group composer draft"
            );
            assert!(v.data.require_direct_owner(member).is_err());
            assert!(
                v.credentials.is_empty()
                    && v.busy.is_empty()
                    && v.group_observation_leases.is_empty()
            );
            assert_eq!(std::fs::read(&path).unwrap(), baseline);
        })
        .unwrap();
    }
}
