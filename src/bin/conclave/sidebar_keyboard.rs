//! Focus-only Up/Down navigation over the exact local sidebar rows.
//! Source: BotArk rowNavigation.ts. No route, draft or persisted state changes.
use super::*;
use conclave::local_sections::LocalSection;
use gpui_kit::component::WindowExt as _;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Row {
    Account(Id),
    Room(Id),
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Region {
    Direct,
    Group,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Position {
    Child(usize),
    Nested,
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct Plan {
    row: Row,
    region: Region,
    position: Position,
}

pub(super) struct Regular<'a> {
    pub section: Option<&'a LocalSection>,
    pub rows: Vec<conclave::DirectDisplayAccount<'a>>,
}
pub(super) struct Roster<'a> {
    pub pinned: Vec<conclave::DirectDisplayAccount<'a>>,
    pub pinned_rooms: Vec<&'a conclave::Room>,
    pub regular: Vec<Regular<'a>>,
    pub rooms: Vec<&'a conclave::Room>,
    pub named: bool,
}
impl<'a> Roster<'a> {
    pub fn capture(data: &'a Snapshot, rail: bool) -> Self {
        let (pinned, accounts): (Vec<_>, Vec<_>) = data
            .direct_display_roster()
            .into_iter()
            .partition(|a| a.pinned());
        let (pinned_rooms, rooms): (Vec<_>, Vec<_>) =
            data.rooms.iter().partition(|r| data.is_room_pinned(r.id));
        let sections = data.local_sections();
        let named = !rail && !sections.sections().is_empty();
        let regular = if !named {
            vec![Regular {
                section: None,
                rows: accounts,
            }]
        } else {
            let mut by_section = BTreeMap::<Option<Id>, Vec<_>>::new();
            for a in accounts {
                let section = sections
                    .assigned_section(a.account().id)
                    .filter(|id| sections.section(*id).is_some());
                by_section.entry(section).or_default().push(a);
            }
            let mut regular = Vec::new();
            if let Some(rows) = by_section.remove(&None) {
                regular.push(Regular {
                    section: None,
                    rows,
                });
            }
            // More than one populated named section would repeat the
            // same complete validation. Keep the exact singleton path for
            // the common small/empty case; malformed bulk state keeps the
            // original unsorted fallback for every section.
            let mut bulk_orders =
                (by_section.len() > 1).then(|| data.local_section_account_orders());
            for section in sections.sections() {
                if let Some(mut rows) = by_section.remove(&Some(section.id())) {
                    let order = match &mut bulk_orders {
                        Some(Ok(orders)) => orders.remove(&section.id()),
                        Some(Err(_)) => None,
                        None => data.local_section_account_order(section.id()).ok(),
                    };
                    if let Some(order) = order {
                        let ranks: BTreeMap<_, _> = order
                            .into_iter()
                            .enumerate()
                            .map(|(i, id)| (id, i))
                            .collect();
                        rows.sort_by_key(|a| {
                            ranks.get(&a.account().id).copied().unwrap_or(usize::MAX)
                        });
                    }
                    regular.push(Regular {
                        section: Some(section),
                        rows,
                    });
                }
            }
            regular
        };
        Self {
            pinned,
            pinned_rooms,
            regular,
            rooms,
            named,
        }
    }
    fn plans(&self, rail: bool) -> Vec<Plan> {
        let mut out = Vec::new();
        let pinned = self
            .pinned
            .iter()
            .map(|a| Row::Account(a.account().id))
            .chain(self.pinned_rooms.iter().map(|r| Row::Room(r.id)));
        for (i, row) in pinned.enumerate() {
            out.push(Plan {
                row,
                region: Region::Direct,
                position: if rail {
                    Position::Child(i)
                } else {
                    Position::Nested
                },
            });
        }
        let mut index = if rail {
            out.len()
        } else {
            usize::from(!out.is_empty())
        };
        for section in &self.regular {
            if section.section.is_some_and(|s| s.collapsed()) {
                continue;
            }
            for a in &section.rows {
                out.push(Plan {
                    row: Row::Account(a.account().id),
                    region: Region::Direct,
                    position: if self.named {
                        Position::Nested
                    } else {
                        Position::Child(index)
                    },
                });
                index += 1;
            }
        }
        for (i, r) in self.rooms.iter().enumerate() {
            out.push(Plan {
                row: Row::Room(r.id),
                region: Region::Group,
                position: Position::Child(i),
            });
        }
        out
    }
}

struct Entry {
    focus: FocusHandle,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}
#[derive(Default)]
struct Cache {
    rail: bool,
    revision: Id,
    plans: Vec<Plan>,
    entries: BTreeMap<Row, Entry>,
}
#[derive(Default)]
pub(super) struct Keyboard {
    cache: RefCell<Cache>,
    direct: ScrollHandle,
    group: ScrollHandle,
    rail_direct: ScrollHandle,
    rail_group: ScrollHandle,
}
impl Keyboard {
    fn scroll(&self, rail: bool, region: Region) -> &ScrollHandle {
        match (rail, region) {
            (false, Region::Direct) => &self.direct,
            (false, Region::Group) => &self.group,
            (true, Region::Direct) => &self.rail_direct,
            (true, Region::Group) => &self.rail_group,
        }
    }
    pub fn direct_scroll(&self, rail: bool) -> &ScrollHandle {
        self.scroll(rail, Region::Direct)
    }
    pub fn group_scroll(&self, rail: bool) -> &ScrollHandle {
        self.scroll(rail, Region::Group)
    }
    pub fn sync(&self, roster: &Roster<'_>, rail: bool, cx: &mut Context<View>) {
        let plans = roster.plans(rail);
        let keys: BTreeSet<_> = plans.iter().map(|p| p.row).collect();
        let mut cache = self.cache.borrow_mut();
        if keys.len() != plans.len() {
            // Ambiguous local row identities never create a keyboard route.
            cache.revision = Id::new_v4();
            cache.plans.clear();
            cache.entries.clear();
            return;
        }
        let changed = cache.plans != plans || cache.rail != rail;
        if changed {
            cache.revision = Id::new_v4();
        }
        cache.entries.retain(|row, _| keys.contains(row));
        for plan in &plans {
            let entry = cache.entries.entry(plan.row).or_insert_with(|| Entry {
                focus: cx.focus_handle(),
                bounds: Rc::new(Cell::new(None)),
            });
            if changed {
                entry.bounds.set(None);
            }
        }
        cache.plans = plans;
        cache.rail = rail;
    }
    pub(super) fn menu_revision(&self) -> Id {
        self.cache.borrow().revision
    }
    pub(super) fn menu_row_current(&self, roster: &Roster<'_>, row: Row, revision: Id) -> bool {
        let cache = self.cache.borrow();
        !cache.rail
            && cache.revision == revision
            && cache.plans == roster.plans(false)
            && cache.plans.iter().filter(|p| p.row == row).count() == 1
    }
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    pub(super) fn row_focus_for_fixture(&self, row: Row) -> Option<FocusHandle> {
        self.cache
            .borrow()
            .entries
            .get(&row)
            .map(|entry| entry.focus.clone())
    }
    pub fn button(&self, row: Row, button: Button, cx: &mut Context<View>) -> Button {
        let cache = self.cache.borrow();
        let Some(entry) = cache.entries.get(&row) else {
            return button;
        };
        let focus = entry.focus.clone();
        button.track_focus(&focus).on_key_down(
            cx.listener(move |this, event, w, cx| this.sidebar_key_move(row, &focus, event, w, cx)),
        )
    }
    /// Stock layout geometry for nested rows (grid and named sections).
    /// Inner Divs do not scroll; normalize ancestor offset, then the outer
    /// ScrollHandle supplies the current scroll offset at the key event.
    pub fn measure(&self, div: Div, keys: Vec<Option<Row>>) -> Div {
        let cache = self.cache.borrow();
        let cells = keys
            .into_iter()
            .map(|key| key.and_then(|r| cache.entries.get(&r).map(|e| e.bounds.clone())))
            .collect::<Vec<_>>();
        div.on_children_prepainted(move |bounds, w, _| {
            for (cell, mut bounds) in cells.iter().zip(bounds) {
                if let Some(cell) = cell {
                    bounds.origin -= w.element_offset();
                    cell.set(Some(bounds));
                }
            }
        })
    }
    fn move_focus(
        &self,
        source: (Row, &FocusHandle),
        down: bool,
        roster: &Roster<'_>,
        rail: bool,
        w: &mut Window,
        cx: &mut App,
    ) -> bool {
        let (current, focus) = source;
        let cache = self.cache.borrow();
        if cache.rail != rail
            || cache.plans != roster.plans(rail)
            || !cache
                .entries
                .get(&current)
                .is_some_and(|entry| entry.focus == *focus && entry.focus.is_focused(w))
        {
            return false;
        }
        let Some(index) = cache.plans.iter().position(|p| p.row == current) else {
            return false;
        };
        let Some(target) = (if down {
            index.checked_add(1)
        } else {
            index.checked_sub(1)
        })
        .and_then(|i| cache.plans.get(i)) else {
            return false;
        };
        let Some(entry) = cache.entries.get(&target.row) else {
            return false;
        };
        let scroll = self.scroll(rail, target.region);
        let viewport = scroll.bounds();
        if viewport.size.height <= px(0.) {
            return false;
        }
        match target.position {
            Position::Child(i) => {
                if !scroll
                    .bounds_for_item(i)
                    .is_some_and(|bounds| bounds.size.height > px(0.))
                {
                    return false;
                }
                scroll.scroll_to_item(i);
            }
            Position::Nested => {
                if let Some(bounds) = entry
                    .bounds
                    .get()
                    .filter(|bounds| bounds.size.height > px(0.))
                {
                    let offset = scroll.offset();
                    let top = bounds.top() + offset.y;
                    let bottom = bounds.bottom() + offset.y;
                    let y = if top < viewport.top() {
                        offset.y + viewport.top() - top
                    } else if bottom > viewport.bottom() {
                        offset.y + viewport.bottom() - bottom
                    } else {
                        offset.y
                    };
                    scroll.set_offset(point(offset.x, y.max(-scroll.max_offset().y).min(px(0.))));
                } else {
                    // Do not focus an unseen row without its current exact
                    // nested layout geometry.
                    return false;
                }
            }
        }
        entry.focus.focus(w, cx);
        true
    }
}
impl View {
    fn sidebar_key_move(
        &mut self,
        row: Row,
        focus: &FocusHandle,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.modifiers.modified()
            || w.default_prevented()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.command_palette.is_some()
        {
            return;
        }
        let down = match event.keystroke.key.as_str() {
            "up" => false,
            "down" => true,
            _ => return,
        };
        let roster = Roster::capture(&self.data, self.sidebar_collapsed);
        if self.sidebar_keyboard.move_focus(
            (row, focus),
            down,
            &roster,
            self.sidebar_collapsed,
            w,
            cx,
        ) {
            w.prevent_default();
            cx.stop_propagation();
        }
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use conclave::local_sections::{SectionChangeReview, SectionChangeSummary};
    use gpui_kit::{
        component::{Theme, ThemeMode},
        test::TestWindowExt,
    };
    #[::core::prelude::v1::test]
    fn native_sidebar_focus_arrows_visible_order_and_drafts() {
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
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut data = Snapshot::default();
        let mut ids = Vec::new();
        for i in 0..30 {
            let a = Account::new(
                &format!("Local fixture {i}"),
                Provider::Dot,
                Provider::Dot.default_url(),
                "",
            )
            .unwrap();
            ids.push(a.id);
            data.add_account(a).unwrap();
        }
        let (a, b, default, pinned, hidden, grouped, pinned_member) =
            (ids[0], ids[1], ids[2], ids[3], ids[4], ids[5], ids[6]);
        let room = data
            .create_owned_room("Group", vec![grouped], RoomMode::Manual)
            .unwrap();
        let pinned_room = data
            .create_owned_room("Pinned group", vec![pinned_member], RoomMode::Manual)
            .unwrap();
        data.set_account_pinned(pinned, true).unwrap();
        data.set_room_pinned(pinned_room, false, true).unwrap();
        store.save(&data).unwrap();
        let create = |data: &mut Snapshot, name: &str| {
            let review = SectionChangeReview::create(data, name).unwrap();
            let SectionChangeSummary::Create { section } = review.summary() else {
                unreachable!()
            };
            let id = section.id();
            store.confirm_section_change(data, review, true).unwrap();
            id
        };
        let work = create(&mut data, "Work");
        let hidden_section = create(&mut data, "Hidden");
        for (id, section) in [
            (a, work),
            (b, work),
            (hidden, hidden_section),
            (grouped, work),
        ] {
            let review = SectionChangeReview::assign(&data, id, Some(section)).unwrap();
            store
                .confirm_section_change(&mut data, review, true)
                .unwrap();
        }
        let review = SectionChangeReview::reorder_account(&data, work, b, Some(a)).unwrap();
        store
            .confirm_section_change(&mut data, review, true)
            .unwrap();
        let revision = data.local_sections().revision();
        store
            .toggle_local_section(&mut data, hidden_section, revision, false)
            .unwrap();
        let saved = std::fs::read(store.path()).unwrap();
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
        let element = |row: Row| {
            SharedString::from(match row {
                Row::Account(id) => format!("account-{id}"),
                Row::Room(id) => format!("room-{id}"),
            })
        };
        let expanded = std::iter::once(Row::Account(pinned))
            .chain(std::iter::once(Row::Room(pinned_room)))
            .chain(std::iter::once(Row::Account(default)))
            .chain(ids[7..].iter().copied().map(Row::Account))
            .chain([Row::Account(b), Row::Account(a), Row::Room(room)])
            .collect::<Vec<_>>();
        let rail = std::iter::once(Row::Account(pinned))
            .chain(std::iter::once(Row::Room(pinned_room)))
            .chain([
                Row::Account(a),
                Row::Account(b),
                Row::Account(default),
                Row::Account(hidden),
            ])
            .chain(ids[7..].iter().copied().map(Row::Account))
            .chain(std::iter::once(Row::Room(room)))
            .collect::<Vec<_>>();
        for (is_rail, order) in [(false, &expanded), (true, &rail)] {
            app.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                if is_rail {
                    w.click("sidebar-collapse", cx);
                    w.render_frame(cx);
                }
                let v = view.read(cx);
                assert_eq!(v.sidebar_collapsed, is_rail);
                assert!(w.try_find(element(Row::Account(grouped))).is_none());
                assert!(w.try_find(element(Row::Account(pinned_member))).is_none());
                if !is_rail {
                    assert!(w.try_find(element(Row::Account(hidden))).is_none());
                }
                let cache = v.sidebar_keyboard.cache.borrow();
                assert_eq!(
                    cache.plans.iter().map(|p| p.row).collect::<Vec<_>>(),
                    *order
                );
                assert_eq!(cache.entries.len(), order.len());
                let first = cache.entries[&order[0]].focus.clone();
                drop(cache);
                first.focus(w, cx);
                w.render_frame(cx);
                assert_eq!(w.find(element(order[0])).focused(), Some(true));
                w.press("up", cx);
                assert_eq!(w.find(element(order[0])).focused(), Some(true));
                w.press("ctrl-down", cx);
                assert_eq!(w.find(element(order[0])).focused(), Some(true));
                // Exercise the actual move seam with missing stock layout
                // geometry, while the exact first button still owns focus.
                view.update(cx, |v, cx| {
                    let focus = v.sidebar_keyboard.cache.borrow().entries[&order[0]]
                        .focus
                        .clone();
                    let roster = Roster::capture(&v.data, is_rail);
                    if is_rail {
                        let old = std::mem::take(&mut v.sidebar_keyboard.rail_direct);
                        assert!(!v.sidebar_keyboard.move_focus(
                            (order[0], &focus),
                            true,
                            &roster,
                            is_rail,
                            w,
                            cx
                        ));
                        v.sidebar_keyboard.rail_direct = old;
                    } else {
                        let bounds = v.sidebar_keyboard.cache.borrow().entries[&order[1]]
                            .bounds
                            .clone();
                        let old = bounds.take();
                        assert!(old.is_some());
                        assert!(!v.sidebar_keyboard.move_focus(
                            (order[0], &focus),
                            true,
                            &roster,
                            is_rail,
                            w,
                            cx
                        ));
                        bounds.set(old);
                    }
                    assert!(focus.is_focused(w));
                });
                for &row in &order[1..] {
                    w.press("down", cx);
                    w.render_frame(cx);
                    let focused = w.find(element(row));
                    assert_eq!(focused.focused(), Some(true), "wrong focused row {row:?}");
                    let viewport = if row == Row::Room(room) {
                        "sidebar-group-list"
                    } else {
                        "sidebar-direct-list"
                    };
                    let viewport = w.find(viewport).bounds();
                    let bounds = focused.bounds();
                    assert!(
                        bounds.top() >= viewport.top() - px(1.)
                            && bounds.bottom() <= viewport.bottom() + px(1.),
                        "offscreen focus {row:?}: {bounds:?} vs {viewport:?}"
                    );
                    assert!(view.read(cx).selection == Selection::Workspace);
                }
                w.press("down", cx);
                assert_eq!(
                    w.find(element(*order.last().unwrap())).focused(),
                    Some(true)
                );
                for &row in order.iter().rev().skip(1) {
                    w.press("up", cx);
                    w.render_frame(cx);
                    assert_eq!(w.find(element(row)).focused(), Some(true));
                }
                // Existing button Enter invokes ordinary navigation only;
                // once a draft exists, another focused row cannot replace it.
                w.press("enter", cx);
                assert!(view.read(cx).selection == Selection::Account(pinned));
                view.update(cx, |v, cx| {
                    v.composer
                        .update(cx, |input, cx| input.set_value("Draft retained", w, cx));
                });
                w.render_frame(cx);
                let handle = view.read(cx).sidebar_keyboard.cache.borrow().entries
                    [&Row::Account(pinned)]
                    .focus
                    .clone();
                handle.focus(w, cx);
                w.press("down", cx);
                w.press("enter", cx);
                assert!(view.read(cx).selection == Selection::Account(pinned));
                assert_eq!(
                    view.read(cx).composer.read(cx).value().as_ref(),
                    "Draft retained"
                );
                view.update(cx, |v, cx| {
                    v.composer.update(cx, |input, cx| {
                        input.set_value("", w, cx);
                        input.focus(w, cx);
                    });
                });
                w.press("down", cx);
                assert!(view.read(cx).selection == Selection::Account(pinned));
                assert_ne!(
                    w.find(element(Row::Room(pinned_room))).focused(),
                    Some(true)
                );
                let handle = view.read(cx).sidebar_keyboard.cache.borrow().entries
                    [&Row::Room(pinned_room)]
                    .focus
                    .clone();
                handle.focus(w, cx);
                w.press("enter", cx);
                assert!(view.read(cx).selection == Selection::Room(pinned_room));
                w.click("workspace", cx);
                assert!(view.read(cx).selection == Selection::Workspace);
                assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), saved);
            })
            .unwrap();
            app.run_until_parked();
        }
    }
}
