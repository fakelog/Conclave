//! Local row-specific context commands. No selection or transport changes.
use super::*;
use conclave::local_sections::{LocalSection, SectionChangeReview};
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenuItem};
use sidebar_keyboard::{Roster, Row};

#[derive(Clone, PartialEq, Eq)]
enum Target {
    Account(Box<Account>, Option<Id>, Option<Id>),
    Room(String, Vec<Id>, BTreeMap<Id, conclave::room::MemberEpoch>),
}

#[derive(Clone, PartialEq, Eq)]
struct Pin {
    row: Row,
    target: Target,
    pinned: bool,
    layout: Id,
    sections: Option<Id>,
    route: Id,
    settings: Id,
    selection: Selection,
}
#[derive(Clone)]
struct Action {
    pin: Pin,
    opening: Id,
    rename: Option<room_rename::SidebarRoomRenamePin>,
    account_title: Option<account_rename::SidebarTitlePin>,
    section_move: Option<SectionMove>,
}

#[derive(Clone)]
struct SectionMove {
    source: Option<Id>,
    destinations: Vec<Option<LocalSection>>,
}

impl View {
    fn sidebar_pin_capture(&self, row: Row) -> Option<Pin> {
        if self.sidebar_collapsed {
            return None;
        }
        let (target, pinned) = match row {
            Row::Account(id) => {
                let account = self.data.account(id).ok()?.clone();
                (
                    Target::Account(
                        Box::new(account),
                        self.data.account_lifecycle_revision(id).ok()?,
                        self.credentials.generation(id),
                    ),
                    self.data.is_account_pinned(id),
                )
            }
            Row::Room(id) => {
                let mut rooms = self.data.rooms.iter().filter(|r| r.id == id);
                let room = rooms.next()?;
                if rooms.next().is_some() {
                    return None;
                }
                (
                    Target::Room(
                        room.name.clone(),
                        room.members.clone(),
                        room.member_epochs.clone(),
                    ),
                    self.data.is_room_pinned(id),
                )
            }
        };
        Some(Pin {
            row,
            target,
            pinned,
            layout: self.sidebar_keyboard.menu_revision(),
            sections: self.data.local_sections().revision(),
            route: self.profile_switch_route_generation,
            settings: self.app_settings_scope_generation,
            selection: self.selection,
        })
    }
    fn sidebar_pin_current(&self, pin: &Pin, w: &mut Window, cx: &mut App) -> bool {
        if !self.keyboard_find_available(w, cx)
            || self.sidebar_pin_capture(pin.row).as_ref() != Some(pin)
        {
            return false;
        }
        let roster = Roster::capture(&self.data, false);
        if !self
            .sidebar_keyboard
            .menu_row_current(&roster, pin.row, pin.layout)
        {
            return false;
        }
        match (&pin.row, &pin.target) {
            (Row::Account(_), Target::Account(account, _, _)) => self
                .data
                .active_account_for(account, conclave::active_route::RouteUse::Direct)
                .is_ok(),
            (Row::Room(id), Target::Room(_, members, epochs)) => {
                members.len() == epochs.len()
                    && members.iter().all(|m| {
                        epochs.contains_key(m) && self.data.require_group_owner(*id, *m).is_ok()
                    })
            }
            _ => false,
        }
    }
    fn sidebar_pin_open(
        &mut self,
        pin: &Pin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Action> {
        if !self.sidebar_pin_current(pin, w, cx) {
            return None;
        }
        let opening = Id::new_v4();
        self.sidebar_pin_menu_open = Some(opening);
        let rename = match pin.row {
            Row::Room(id) => self.sidebar_room_rename_pin(id, opening, cx),
            Row::Account(_) => None,
        };
        let account_title = match pin.row {
            Row::Account(id) => self.sidebar_account_title_pin(id, opening, cx),
            Row::Room(_) => None,
        };
        let section_move = match &pin.target {
            Target::Account(account, _, _) if account.provider == Provider::Dot => {
                let sections = self.data.local_sections();
                let source = sections.assigned_section(account.id);
                let destinations: Vec<_> = std::iter::once(None)
                    .chain(sections.sections().iter().cloned().map(Some))
                    .filter(|destination| destination.as_ref().map(LocalSection::id) != source)
                    .collect();
                (!destinations.is_empty()).then_some(SectionMove {
                    source,
                    destinations,
                })
            }
            _ => None,
        };
        Some(Action {
            pin: pin.clone(),
            opening,
            rename,
            account_title,
            section_move,
        })
    }
    fn sidebar_pin_dismiss(&mut self, opening: Id) {
        if self.sidebar_pin_menu_open == Some(opening) {
            self.sidebar_pin_menu_open = None;
        }
    }
    fn sidebar_pin_apply(&mut self, action: &Action, w: &mut Window, cx: &mut Context<Self>) {
        if self.sidebar_pin_menu_open != Some(action.opening)
            || !self.sidebar_pin_current(&action.pin, w, cx)
        {
            return;
        }
        self.sidebar_pin_menu_open = None;
        let result = match action.pin.row {
            Row::Account(id) => self
                .store
                .save_account_pin(&mut self.data, id, !action.pin.pinned),
            Row::Room(id) => {
                self.store
                    .save_room_pin(&mut self.data, id, action.pin.pinned, !action.pin.pinned)
            }
        };
        self.status = match result {
            Ok(()) if action.pin.pinned => "Unpinned locally.".into(),
            Ok(()) => "Pinned locally.".into(),
            Err(e) => format!("Pin not changed: {e}"),
        };
        cx.notify();
    }
    fn sidebar_rename_apply(&mut self, action: &Action, w: &mut Window, cx: &mut Context<Self>) {
        if self.sidebar_pin_menu_open != Some(action.opening)
            || !self.sidebar_pin_current(&action.pin, w, cx)
        {
            return;
        }
        if let Some(rename) = &action.rename {
            self.open_sidebar_room_rename(rename, w, cx);
        } else if let Some(title) = &action.account_title {
            self.open_sidebar_account_title(title, w, cx);
        }
    }
    fn sidebar_section_move_apply(
        &mut self,
        action: &Action,
        destination: &Option<LocalSection>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Row::Account(id), Some(movement)) = (action.pin.row, action.section_move.as_ref())
        else {
            return;
        };
        if self.sidebar_pin_menu_open != Some(action.opening)
            || !self.sidebar_pin_current(&action.pin, w, cx)
            || w.has_active_prompt()
            || !movement.destinations.contains(destination)
            || self.data.local_sections().assigned_section(id) != movement.source
            || destination.as_ref().is_some_and(|section| {
                self.data.local_sections().section(section.id()) != Some(section)
            })
        {
            return;
        }
        self.sidebar_pin_menu_open = None;
        let result = SectionChangeReview::assign_from_sidebar(
            &self.data,
            id,
            destination.as_ref().map(LocalSection::id),
        )
        .and_then(|review| {
            self.store
                .confirm_section_change(&mut self.data, review, true)
        });
        self.status = match result {
            Ok(()) => "Moved to local sidebar section. No conversation or route changed.".into(),
            Err(error) => format!("Local section not changed: {error}"),
        };
        cx.notify();
    }

    pub(super) fn sidebar_pin_menu(
        &self,
        row: Row,
        pinned: bool,
        button: Button,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(pin) = self.sidebar_pin_capture(row) else {
            return button.into_any_element();
        };
        let key = match row {
            Row::Account(id) => format!("sidebar-menu-account-{id}"),
            Row::Room(id) => format!("sidebar-menu-room-{id}"),
        };
        let owner = cx.weak_entity();
        div()
            .id(SharedString::from(key))
            .min_w_0()
            .when(pinned, |d| d.flex_1())
            .when(!pinned, |d| d.w_full())
            .child(button.w_full())
            .context_menu(move |menu, w, cx| {
                let Some(entity) = owner.upgrade() else {
                    return menu;
                };
                let Some(action) = entity.update(cx, |view, cx| view.sidebar_pin_open(&pin, w, cx))
                else {
                    return menu;
                };
                let opening = action.opening;
                let dismiss_owner = owner.clone();
                cx.subscribe_self(move |_, _: &gpui::DismissEvent, cx| {
                    if let Some(entity) = dismiss_owner.upgrade() {
                        entity.update(cx, |view, _| view.sidebar_pin_dismiss(opening));
                    }
                })
                .detach();
                let action_owner = owner.clone();
                let pin_action = action.clone();
                let mut menu = menu.item(
                    PopupMenuItem::new(if action.pin.pinned { "Unpin" } else { "Pin" }).on_click(
                        move |_, w, cx| {
                            if let Some(entity) = action_owner.upgrade() {
                                entity.update(cx, |view, cx| {
                                    view.sidebar_pin_apply(&pin_action, w, cx)
                                });
                            }
                        },
                    ),
                );
                {
                    let action_owner = owner.clone();
                    let rename_action = action.clone();
                    menu = menu.item(
                        PopupMenuItem::new(
                            if matches!(action.pin.row, Row::Account(_))
                                && action.account_title.is_none()
                            {
                                "Rename (use Settings if unavailable)"
                            } else {
                                "Rename"
                            },
                        )
                        .disabled(action.rename.is_none() && action.account_title.is_none())
                        .on_click(move |_, w, cx| {
                            if let Some(entity) = action_owner.upgrade() {
                                entity.update(cx, |view, cx| {
                                    view.sidebar_rename_apply(&rename_action, w, cx)
                                });
                            }
                        }),
                    );
                }
                if let Some(movement) = &action.section_move {
                    menu = menu.scrollable(true).separator().label("Move to section");
                    for destination in &movement.destinations {
                        let label = destination.as_ref().map_or_else(
                            || "Bots (default)".to_owned(),
                            |section| format!("Section: {}", section.name()),
                        );
                        let destination = destination.clone();
                        let action = action.clone();
                        let action_owner = owner.clone();
                        menu = menu.item(PopupMenuItem::new(label).on_click(move |_, w, cx| {
                            if let Some(entity) = action_owner.upgrade() {
                                entity.update(cx, |view, cx| {
                                    view.sidebar_section_move_apply(&action, &destination, w, cx)
                                });
                            }
                        }));
                    }
                }
                menu
            })
            .occlude(true)
            .into_any_element()
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::test::{TestQueryExt, TestWindowExt};
    use std::{cell::RefCell, rc::Rc};

    #[::core::prelude::v1::test]
    fn sidebar_move_section_nonselected_and_current_exact() {
        for (width, height) in [(1440., 900.), (1024., 768.)] {
            std::thread::Builder::new()
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise_move_section(width, height))
                .unwrap()
                .join()
                .unwrap();
        }
    }

    fn exercise_move_section(width: f32, height: f32) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut ids = Vec::new();
        for index in 0..5 {
            let mut account =
                Account::new("Same name", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            account.remote_profile = Some(format!("fixture-profile-{index}"));
            account.remote_room = Some(format!("fixture-room-{index}"));
            ids.push(account.id);
            data.add_account(account).unwrap();
        }
        let (a, b, c, d, member) = (ids[0], ids[1], ids[2], ids[3], ids[4]);
        let current_account = data.account(a).unwrap().clone();
        let room = data
            .create_owned_room("Group", vec![member], conclave::RoomMode::Manual)
            .unwrap();
        data.set_account_pinned(c, true).unwrap();
        let create = SectionChangeReview::create(&data, "Research section").unwrap();
        let conclave::local_sections::SectionChangeSummary::Create { section } = create.summary()
        else {
            panic!("expected section creation");
        };
        let work = section.id();
        store
            .confirm_section_change(&mut data, create, true)
            .unwrap();
        let mut extra = Vec::new();
        for name in std::iter::once("Bots (default)".to_owned())
            .chain((0..30).map(|i| format!("Extra section {i}")))
        {
            let create = SectionChangeReview::create(&data, &name).unwrap();
            let conclave::local_sections::SectionChangeSummary::Create { section } =
                create.summary()
            else {
                panic!("expected named section");
            };
            extra.push(section.id());
            store
                .confirm_section_change(&mut data, create, true)
                .unwrap();
        }
        let duplicate = extra[0];
        let last = *extra.last().unwrap();
        assert_eq!(
            data.local_sections().sections().len(),
            conclave::local_sections::MAX_LOCAL_SECTIONS
        );
        let assign = SectionChangeReview::assign(&data, d, Some(work)).unwrap();
        store
            .confirm_section_change(&mut data, assign, true)
            .unwrap();
        let revision = data.local_sections().revision();
        store
            .toggle_local_section(&mut data, work, revision, false)
            .unwrap();
        let revision = data.local_sections().revision();
        store
            .toggle_local_section(&mut data, duplicate, revision, false)
            .unwrap();
        let baseline = data.clone();
        let outside_sections = |mut value: serde_json::Value| {
            value.as_object_mut().unwrap().remove("local_sections");
            value
        };
        let stable_bytes = outside_sections(serde_json::to_value(&baseline).unwrap());
        let initial_bytes = std::fs::read(&path).unwrap();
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
        app.run_until_parked();
        let handle = app.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        let element = |id| SharedString::from(format!("account-{id}"));
        let flag = Arc::new(AtomicBool::new(false));
        let route = app
            .update_window(handle, |_, w, cx| {
                w.render_frame(cx);
                w.click(element(a), cx);
                // Selection precedes synthetic credentials; inert fixture lease,
                // no provider/account connection is ever started.
                view.update(cx, |v, cx| {
                    v.credentials
                        .set(a, "synthetic-only-current-lease".into())
                        .unwrap();
                    v.dot_pane = DotPane::Chat;
                    v.workbench_page = WorkbenchPage::Chat;
                    v.dot_live = Some((current_account.clone(), flag.clone()));
                    v.composer.update(cx, |input, cx| {
                        input.set_value("Keep exact active text", w, cx)
                    });
                    cx.notify();
                });
                w.render_frame(cx);
                let v = view.read(cx);
                assert!(v.selection == Selection::Account(a));
                assert!(v.data.local_sections().section(work).unwrap().collapsed());
                assert!(w.find(element(b)).visible());
                assert!(w.try_find(element(d)).is_none());
                assert!(w.try_find(element(member)).is_none());
                (
                    v.profile_switch_route_generation,
                    v.app_settings_scope_generation,
                    v.account_fact_scope_generation,
                    v.schedule_row_action_generation,
                    v.credentials.generation(a),
                )
            })
            .unwrap();
        app.run_until_parked();

        // Exact stale opening and section-label change, with only fixture
        // state changed in a sibling store and no effect on the real test workspace.
        app.update_window(handle, |_, w, app| {
            w.render_frame(app);
            view.update(app, |v, cx| {
                let pin = v.sidebar_pin_capture(Row::Account(b)).unwrap();
                let old = v.sidebar_pin_open(&pin, w, cx).unwrap();
                let current = v.sidebar_pin_open(&pin, w, cx).unwrap();
                let destination = old.section_move.as_ref().unwrap().destinations[0].clone();
                assert_eq!(destination.as_ref().map(LocalSection::id), Some(work));
                v.sidebar_section_move_apply(&old, &destination, w, cx);
                assert_eq!(v.sidebar_pin_menu_open, Some(current.opening));
                let before = v.data.clone();
                let fixture_store = Store::new(dir.path().join("shadow.json")).lock().unwrap();
                let rename =
                    SectionChangeReview::rename(&v.data, work, "Changed destination").unwrap();
                fixture_store
                    .confirm_section_change(&mut v.data, rename, true)
                    .unwrap();
                v.sidebar_section_move_apply(&current, &destination, w, cx);
                assert_eq!(v.data.local_sections().assigned_section(b), None);
                v.data = before;
                v.sidebar_pin_dismiss(current.opening);
                let grouped = v.sidebar_pin_capture(Row::Account(member)).unwrap();
                assert!(v.sidebar_pin_open(&grouped, w, cx).is_none());
                let group = v
                    .sidebar_pin_open(&v.sidebar_pin_capture(Row::Room(room)).unwrap(), w, cx)
                    .unwrap();
                assert!(group.section_move.is_none());
                v.sidebar_pin_dismiss(group.opening);
                cx.notify();
            });
        })
        .unwrap();
        app.run_until_parked();
        assert_eq!(std::fs::read(&path).unwrap(), initial_bytes);

        // Actual stock pointer menu for same-name nonselected and then
        // selected rows. Only the other destination is displayed.
        for (target, to, label, absent_label) in [
            (b, Some(work), "Section: Research section", "Bots (default)"),
            (
                b,
                Some(duplicate),
                "Section: Bots (default)",
                "Section: Research section",
            ),
            (b, None, "Bots (default)", "Section: Bots (default)"),
            (a, Some(work), "Section: Research section", "Bots (default)"),
            (a, None, "Bots (default)", "Section: Research section"),
        ] {
            app.update_window(handle, |_, w, cx| {
                w.render_frame(cx);
                assert!(w.find(element(target)).visible());
                w.right_click(element(target), cx);
                w.render_frame(cx);
            })
            .unwrap();
            app.run_until_parked();
            app.update_window(handle, |_, w, cx| {
                w.render_frame(cx);
                let item = w
                    .find_all_by_label(label)
                    .into_iter()
                    .find(|n| n.role() == Some(gpui_kit::Role::MenuItem))
                    .expect("stock destination menu item");
                assert!(item.visible());
                assert_ne!(item.disabled(), Some(true));
                if to == Some(duplicate) {
                    assert!(
                        w.find_all_by_label("Bots (default)")
                            .iter()
                            .any(|item| item.role() == Some(gpui_kit::Role::MenuItem)
                                && item.visible())
                    );
                }
                assert!(
                    !w.find_all_by_label(absent_label)
                        .iter()
                        .any(|item| item.role() == Some(gpui_kit::Role::MenuItem))
                );
                w.within("popup-menu")
                    .click(item.path().last().unwrap().clone(), cx);
                w.render_frame(cx);
            })
            .unwrap();
            app.run_until_parked();
            app.update_window(handle, |_, w, cx| {
                w.render_frame(cx);
                let v = view.read(cx);
                assert!(v.selection == Selection::Account(a));
                assert_eq!(
                    v.composer.read(cx).value().as_ref(),
                    "Keep exact active text"
                );
                assert_eq!(v.data.local_sections().assigned_section(target), to);
                assert!(!v.data.local_sections().section(work).unwrap().collapsed());
                assert!(w.find(element(target)).visible());
                assert!(w.find(element(d)).visible());
                assert!(v.data.is_account_pinned(c));
                assert!(v.dot_watch.is_none() && v.group_watch.is_none());
                assert!(v.dot_live.as_ref().is_some_and(|(account, lease)| account
                    == &current_account
                    && Arc::ptr_eq(lease, &flag)));
                assert!(!flag.load(Ordering::Acquire));
                assert!(v.sidebar_pin_menu_open.is_none());
                assert_eq!(
                    route,
                    (
                        v.profile_switch_route_generation,
                        v.app_settings_scope_generation,
                        v.account_fact_scope_generation,
                        v.schedule_row_action_generation,
                        v.credentials.generation(a)
                    )
                );
                assert_eq!(
                    outside_sections(serde_json::to_value(&v.data).unwrap()),
                    stable_bytes
                );
                assert_eq!(
                    serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap())
                        .unwrap(),
                    serde_json::to_value(&v.data).unwrap()
                );
            })
            .unwrap();
        }
        // At the full 32-section limit, keyboard Up wraps to the final
        // destination, using the stock scroll-to-item behavior.
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.right_click(element(b), cx);
            w.render_frame(cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.press("up", cx);
            w.render_frame(cx);
            let last_item = w
                .find_all_by_label("Section: Extra section 29")
                .into_iter()
                .find(|n| n.role() == Some(gpui_kit::Role::MenuItem))
                .unwrap();
            assert!(last_item.visible());
            w.press("enter", cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let v = view.read(cx);
            assert_eq!(v.data.local_sections().assigned_section(b), Some(last));
            assert!(v.selection == Selection::Account(a));
            assert_eq!(
                v.composer.read(cx).value().as_ref(),
                "Keep exact active text"
            );
            assert!(!flag.load(Ordering::Acquire));
            assert_eq!(
                outside_sections(serde_json::to_value(&v.data).unwrap()),
                stable_bytes
            );
            assert!(w.find(element(b)).visible());
        })
        .unwrap();
    }

    #[::core::prelude::v1::test]
    fn sidebar_context_pin_nonselected_exact() {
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
        let mut ids = vec![];
        for _ in 0..4 {
            let account =
                Account::new("Same name", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            ids.push(account.id);
            data.add_account(account).unwrap();
        }
        let (a, b, c, member) = (ids[0], ids[1], ids[2], ids[3]);
        let room = data
            .create_owned_room("Same name", vec![member], conclave::RoomMode::Manual)
            .unwrap();
        store.save(&data).unwrap();
        let baseline = data.clone();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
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
                    let view = cx.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(view.clone());
                    view
                },
            )
        });
        app.run_until_parked();
        let handle = app.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        let element = |r: Row| {
            SharedString::from(match r {
                Row::Account(id) => format!("account-{id}"),
                Row::Room(id) => format!("room-{id}"),
            })
        };
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.click(element(Row::Account(a)), cx);
            view.update(cx, |v, cx| {
                v.composer
                    .update(cx, |i, cx| i.set_value("Keep exact draft", w, cx))
            });
            w.render_frame(cx);
            assert!(view.read(cx).selection == Selection::Account(a));
        })
        .unwrap();
        app.run_until_parked();
        let mut expected = baseline;
        for (row, pin, keyboard) in [
            (Row::Account(b), true, false),
            (Row::Room(room), true, true),
            (Row::Account(b), false, true),
            (Row::Room(room), false, false),
        ] {
            app.update_window(handle, |_, w, cx| {
                w.render_frame(cx);
                assert!(w.find(element(row)).visible());
                if keyboard {
                    let focus = view
                        .read(cx)
                        .sidebar_keyboard
                        .row_focus_for_fixture(row)
                        .unwrap();
                    focus.focus(w, cx);
                    w.press("shift-f10", cx);
                } else {
                    w.right_click(element(row), cx);
                }
                w.render_frame(cx);
            })
            .unwrap();
            app.run_until_parked();
            app.update_window(handle, |_, w, cx| {
                w.render_frame(cx);
                let label = if pin { "Pin" } else { "Unpin" };
                let item = w
                    .find_all_by_label(label)
                    .into_iter()
                    .find(|item| item.role() == Some(gpui_kit::Role::MenuItem))
                    .expect("exact stock row menu item");
                assert!(item.visible());
                assert_ne!(item.disabled(), Some(true));
                w.within("popup-menu")
                    .click(item.path().last().unwrap().clone(), cx);
                w.render_frame(cx);
            })
            .unwrap();
            app.run_until_parked();
            match row {
                Row::Account(id) => expected.set_account_pinned(id, pin).unwrap(),
                Row::Room(id) => expected.set_room_pinned(id, !pin, pin).unwrap(),
            }
            app.update_window(handle, |_, _, cx| {
                let v = view.read(cx);
                assert!(v.selection == Selection::Account(a));
                assert_eq!(v.composer.read(cx).value().as_ref(), "Keep exact draft");
                assert!(v.dot_watch.is_none() && v.dot_live.is_none() && v.group_watch.is_none());
                assert_eq!(
                    serde_json::to_value(&v.data).unwrap(),
                    serde_json::to_value(&expected).unwrap()
                );
                assert!(v.sidebar_pin_menu_open.is_none());
            })
            .unwrap();
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap())
                    .unwrap(),
                serde_json::to_value(&expected).unwrap()
            );
        }
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            view.update(cx, |v, cx| {
                let old = v
                    .sidebar_pin_open(&v.sidebar_pin_capture(Row::Account(b)).unwrap(), w, cx)
                    .unwrap();
                let current = v
                    .sidebar_pin_open(&v.sidebar_pin_capture(Row::Account(c)).unwrap(), w, cx)
                    .unwrap();
                v.sidebar_pin_apply(&old, w, cx);
                assert_eq!(v.sidebar_pin_menu_open, Some(current.opening));
                assert!(!v.data.is_account_pinned(b) && !v.data.is_account_pinned(c));
                v.sidebar_pin_dismiss(current.opening);
                v.sidebar_pin_apply(&current, w, cx);
                assert!(!v.data.is_account_pinned(c));
                let ownership = v
                    .sidebar_pin_open(&v.sidebar_pin_capture(Row::Account(b)).unwrap(), w, cx)
                    .unwrap();
                let old_data = v.data.clone();
                v.data.add_owned_member(room, b).unwrap();
                v.sidebar_pin_apply(&ownership, w, cx);
                assert!(!v.data.is_account_pinned(b));
                v.data = old_data;
                v.sidebar_pin_dismiss(ownership.opening);

                let reorder = v
                    .sidebar_pin_open(&v.sidebar_pin_capture(Row::Account(b)).unwrap(), w, cx)
                    .unwrap();
                v.data.accounts.swap(1, 2);
                v.sidebar_pin_apply(&reorder, w, cx);
                assert!(!v.data.is_account_pinned(b));
                v.data.accounts.swap(1, 2);
                v.sidebar_pin_dismiss(reorder.opening);
                let epoch = v
                    .sidebar_pin_open(&v.sidebar_pin_capture(Row::Room(room)).unwrap(), w, cx)
                    .unwrap();
                let previous = v.data.rooms[0].member_epochs[&member];
                v.data.rooms[0].member_epochs.get_mut(&member).unwrap().id = Id::new_v4();
                v.sidebar_pin_apply(&epoch, w, cx);
                assert!(!v.data.is_room_pinned(room));
                v.data.rooms[0].member_epochs.insert(member, previous);
                v.sidebar_pin_dismiss(epoch.opening);
                // Actual local Archive -> Restore on an isolated sibling
                // fixture, not the displayed workspace. Same UUID and Account
                // still cannot revive its formerly painted menu action.
                let lifecycle = v
                    .sidebar_pin_open(&v.sidebar_pin_capture(Row::Account(b)).unwrap(), w, cx)
                    .unwrap();
                let old_data = v.data.clone();
                let fixture_store = Store::new(dir.path().join("lifecycle-fixture.json"))
                    .lock()
                    .unwrap();
                let mut changed = old_data.clone();
                fixture_store.save(&changed).unwrap();
                for target in [
                    conclave::account_lifecycle::LifecycleState::Archived,
                    conclave::account_lifecycle::LifecycleState::Active,
                ] {
                    let review = conclave::account_lifecycle::LifecycleReview::prepare(
                        &changed,
                        &v.credentials,
                        b,
                        target,
                        &BTreeSet::new(),
                    )
                    .unwrap();
                    let approval = review.id();
                    fixture_store
                        .confirm_account_lifecycle(
                            &mut changed,
                            &v.credentials,
                            review,
                            approval,
                            &BTreeSet::new(),
                        )
                        .unwrap();
                    v.data = changed.clone();
                    v.sidebar_pin_apply(&lifecycle, w, cx);
                    assert!(!v.data.is_account_pinned(b));
                }
                v.data = old_data;
                v.sidebar_pin_dismiss(lifecycle.opening);
            });
            w.click("sidebar-collapse", cx);
            w.render_frame(cx);
            w.right_click(element(Row::Account(b)), cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.try_find("popup-menu").is_none());
            assert!(view.read(cx).sidebar_pin_menu_open.is_none());
            assert!(view.read(cx).selection == Selection::Account(a));
        })
        .unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap()).unwrap(),
            serde_json::to_value(&expected).unwrap()
        );
    }
}
