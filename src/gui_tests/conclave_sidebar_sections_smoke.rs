//! Actual local sidebar section projection; no provider connection.
use super::{Selection, View};
use conclave::{
    Account, Id, Provider, RoomMode, Snapshot, Store,
    local_sections::{SectionChangeReview, SectionChangeSummary},
};
use gpui_kit::{
    AppContext as _, Bounds, Entity, SharedString, WindowBounds, WindowOptions,
    component::{Theme, ThemeMode},
    px, size,
    test::{TestQueryExt, TestWindowExt},
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[test]
fn native_sidebar_sections_preserve_routes_pins_and_compact_rail() {
    for (width, height) in [(1440., 900.), (1024., 768.)] {
        std::thread::Builder::new()
            .name(format!("local-section-sidebar-{width}"))
            .stack_size(64 * 1024 * 1024)
            .spawn(move || exercise(width, height))
            .unwrap()
            .join()
            .unwrap();
    }
}
fn create_section(v: &mut View, name: &str) -> Id {
    let review = SectionChangeReview::create(&v.data, name).unwrap();
    let id = match review.summary() {
        SectionChangeSummary::Create { section } => section.id(),
        _ => panic!("expected create section review"),
    };
    v.store
        .confirm_section_change(&mut v.data, review, true)
        .unwrap();
    id
}
fn assign(v: &mut View, account: Id, section: Id) {
    let review = SectionChangeReview::assign(&v.data, account, Some(section)).unwrap();
    v.store
        .confirm_section_change(&mut v.data, review, true)
        .unwrap();
}
fn remove(v: &mut View, section: Id) {
    let review = SectionChangeReview::remove(&v.data, section).unwrap();
    v.store
        .confirm_section_change(&mut v.data, review, true)
        .unwrap();
}
fn exercise(width: f32, height: f32) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let mut ids = vec![];
    for name in [
        "Work account",
        "Default account",
        "Pinned account",
        "Grouped account",
    ] {
        let account = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        ids.push(account.id);
        data.add_account(account).unwrap();
    }
    let [a, b, c, d]: [Id; 4] = ids.try_into().unwrap();
    let group = data
        .create_owned_room("Pinned collaboration", vec![d], RoomMode::Manual)
        .unwrap();
    data.set_account_pinned(c, true).unwrap();
    data.set_room_pinned(group, false, true).unwrap();
    store.save(&data).unwrap();
    let accounts = data.accounts.clone();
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
            move |w, cx| {
                let v = cx.new(move |cx| View::new(store, data, w, cx));
                *capture.borrow_mut() = Some(v.clone());
                v
            },
        )
    });
    cx.run_until_parked();
    let window = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = cell.borrow_mut().take().unwrap();
    let account = |id| SharedString::from(format!("account-{id}"));
    let room = SharedString::from(format!("room-{group}"));
    let section_el = |id| SharedString::from(format!("sidebar-section-{id}"));
    let (work, hidden, bounds) = cx
        .update_window(window, |_, w, app| {
            w.render_frame(app);
            assert!(w.try_find("sidebar-section-default").is_none());
            assert!(w.within("sidebar-direct-list").find(account(a)).visible());
            assert!(w.within("sidebar-direct-list").find(account(b)).visible());
            assert!(w.within("sidebar-pinned-grid").find(account(c)).visible());
            assert!(w.within("sidebar-pinned-grid").find(room.clone()).visible());
            assert!(w.try_find(account(d)).is_none());
            let bounds = w.find(account(a)).bounds().size;
            assert_eq!(bounds.height, px(54.));
            let (work, hidden) = view.update(app, |v, cx| {
                let work = create_section(v, "Work");
                let hidden = create_section(v, "Personal");
                assign(v, a, work);
                assign(v, d, work);
                assign(v, c, hidden);
                cx.notify();
                (work, hidden)
            });
            (work, hidden, bounds)
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, w, app| {
        w.render_frame(app);
        let group_el = w.find(section_el(work));
        assert_eq!(group_el.role(), Some(gpui_kit::Role::Group));
        assert_eq!(group_el.label(), Some("Local section: Work"));
        let work_row = w.within(section_el(work)).find(account(a));
        assert!(work_row.visible());
        assert_eq!(work_row.bounds().size, bounds);
        assert_eq!(work_row.label(), Some("Work account"));
        assert!(w.within(section_el(work)).try_find(account(d)).is_none());
        assert!(
            w.within("sidebar-section-default")
                .find(account(b))
                .visible()
        );
        assert!(w.try_find(section_el(hidden)).is_none());
        assert!(w.within("sidebar-pinned-grid").find(account(c)).visible());
        assert!(w.within("sidebar-pinned-grid").find(room.clone()).visible());
        assert!(w.try_find(account(d)).is_none());
        w.within(section_el(work)).click(account(a), app);
        assert!(view.read(app).selection == Selection::Account(a));
        assert_eq!(w.find(account(a)).selected(), Some(true));
        let toggle = SharedString::from(format!("sidebar-section-toggle-{work}"));
        let prior_revision = view.read(app).data.local_sections().revision();
        assert_eq!(w.find(toggle.clone()).role(), Some(gpui_kit::Role::Button));
        assert_eq!(w.find(toggle.clone()).expanded(), Some(true));
        w.click(toggle.clone(), app);
        assert_eq!(w.find(toggle.clone()).expanded(), Some(false));
        // Only one unpinned direct account is hidden, not the grouped member.
        assert_eq!(w.find(toggle.clone()).label(), Some("Work, 1 hidden"));
        assert!(w.try_find(account(a)).is_none());
        assert!(w.try_find(account(d)).is_none());
        assert!(w.within("sidebar-pinned-grid").find(account(c)).visible());
        assert!(w.within("sidebar-pinned-grid").find(room.clone()).visible());
        assert!(view.read(app).selection == Selection::Account(a));
        view.update(app, |v, cx| {
            let saved = v.store.load().unwrap().local_sections().clone();
            assert!(saved.section(work).unwrap().collapsed());
            // Old rendered callback cannot resurrect its old revision.
            v.toggle_sidebar_section(work, prior_revision, false, cx);
            assert_eq!(v.data.local_sections(), &saved);
            assert_eq!(v.store.load().unwrap().local_sections(), &saved);
            v.data = v.store.load().unwrap();
            cx.notify();
        });
        w.render_frame(app);
        assert_eq!(w.find(toggle.clone()).expanded(), Some(false));
        for _ in 0..64 {
            if w.find(toggle.clone()).focused() == Some(true) {
                break;
            }
            w.press("tab", app);
        }
        assert_eq!(w.find(toggle.clone()).focused(), Some(true));
        w.press("enter", app);
        assert_eq!(w.find(toggle.clone()).expanded(), Some(true));
        assert!(w.within(section_el(work)).find(account(a)).visible());
        assert_eq!(w.find(toggle.clone()).focused(), Some(true));
        w.press("space", app);
        assert_eq!(w.find(toggle.clone()).expanded(), Some(false));
        assert!(view.read(app).selection == Selection::Account(a));
        w.click("sidebar-collapse", app);
        assert!(w.try_find(section_el(work)).is_none());
        assert!(w.try_find("sidebar-section-default").is_none());
        for id in [a, b, c] {
            assert!(w.within("sidebar-direct-list").find(account(id)).visible());
        }
        assert!(w.within("sidebar-direct-list").find(room.clone()).visible());
        assert!(w.try_find(account(d)).is_none());
        w.click("sidebar-expand", app);
        assert_eq!(w.find(toggle.clone()).expanded(), Some(false));
        assert!(w.try_find(account(a)).is_none());
        w.click("command-palette", app);
        w.render_frame(app);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, w, app| w.input("Work account", app))
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, w, app| {
        let command = view.read(app).command_palette.as_ref().unwrap().1.clone();
        assert_eq!(command.read(app).matched_count(), 1);
        w.press("enter", app);
    })
    .unwrap();
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(window, |_, w, app| {
        assert!(view.read(app).selection == Selection::Account(a));
        assert!(view.read(app).command_palette.is_none());
        w.render_frame(app);
        let toggle = SharedString::from(format!("sidebar-section-toggle-{work}"));
        assert_eq!(w.find(toggle.clone()).expanded(), Some(false));
        w.click(toggle.clone(), app);
        assert_eq!(w.find(toggle).expanded(), Some(true));
        assert!(w.within(section_el(work)).find(account(a)).visible());
        w.click("workspace", app);
        // Joining a collaboration removes the direct route from its local
        // display section without altering the stored display preference.
        view.update(app, |v, cx| {
            v.data.add_owned_member(group, a).unwrap();
            v.store.save(&v.data).unwrap();
            cx.notify();
        });
        w.render_frame(app);
        assert!(w.try_find(account(a)).is_none() && w.try_find(account(d)).is_none());
        assert!(w.try_find(section_el(work)).is_none());
        assert_eq!(
            view.read(app).data.local_sections().assigned_section(a),
            Some(work)
        );
        assert_eq!(
            view.read(app).data.local_sections().assigned_section(d),
            Some(work)
        );
        view.update(app, |v, cx| {
            v.data.remove_owned_member(group, a).unwrap();
            v.store.save(&v.data).unwrap();
            cx.notify();
        });
        w.render_frame(app);
        assert!(w.within(section_el(work)).find(account(a)).visible());
        assert!(w.try_find(account(d)).is_none());
        // Now join the independently pinned room with the account that
        // has BOTH a direct pin and a named local section. Its DM must
        // disappear everywhere, not merely from the named section.
        view.update(app, |v, cx| {
            v.data.add_owned_member(group, c).unwrap();
            v.store.save(&v.data).unwrap();
            cx.notify();
        });
        w.render_frame(app);
        assert!(w.try_find(account(c)).is_none());
        assert!(w.try_find(section_el(hidden)).is_none());
        assert!(w.within("sidebar-pinned-grid").find(room.clone()).visible());
        assert_eq!(
            view.read(app).data.local_sections().assigned_section(c),
            Some(hidden)
        );
        w.click("sidebar-collapse", app);
        assert!(w.try_find(account(c)).is_none());
        assert!(w.within("sidebar-direct-list").find(room.clone()).visible());
        w.click("command-palette", app);
        w.render_frame(app);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, w, app| {
        assert!(w.find("command").visible());
        w.input("Pinned account", app);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, w, app| {
        let v = view.read(app);
        let command = v.command_palette.as_ref().unwrap().1.clone();
        // Public current member names now find their owning room, never the
        // separately pinned but unavailable DM. Prove the exact route.
        let entries = v.palette_entries();
        assert!(
            !entries
                .iter()
                .any(|entry| entry.target == Selection::Account(c))
        );
        assert_eq!(command.read(app).matched_count(), 1);
        let selected = command.read(app).selected_index().unwrap();
        assert_eq!((selected.section, selected.column), (0, 0));
        assert!(entries[selected.row].target == Selection::Room(group));
        assert_eq!(entries[selected.row].label, "Room: Pinned collaboration");
        w.press("enter", app);
    })
    .unwrap();
    // GPUI Command defers confirmation; the closing Dialog also stays
    // mounted during its exit motion. Observe navigation after both.
    cx.run_until_parked();
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(window, |_, w, app| {
        assert!(view.read(app).selection == Selection::Room(group));
        assert!(view.read(app).command_palette.is_none());
        assert!(view.read(app).credentials.is_empty());
        view.update(app, |v, cx| {
            v.data.remove_owned_member(group, c).unwrap();
            v.store.save(&v.data).unwrap();
            // Actual persisted workspace roundtrip, not reconstructed pins.
            v.data = v.store.load().unwrap();
            cx.notify();
        });
        w.render_frame(app);
        let author = format!("conclave.sidebar.account.{c}");
        assert_eq!(
            w.elements()
                .iter()
                .filter(|e| e.author_id() == Some(author.as_str()))
                .count(),
            1
        );
        assert!(w.within("sidebar-direct-list").find(account(c)).visible());
        assert!(w.within("sidebar-direct-list").find(room.clone()).visible());
        assert!(view.read(app).data.is_account_pinned(c));
        assert_eq!(
            view.read(app).data.local_sections().assigned_section(c),
            Some(hidden)
        );
        w.click("sidebar-expand", app);
        assert!(w.within("sidebar-pinned-grid").find(account(c)).visible());
        assert!(w.try_find(section_el(hidden)).is_none());
        assert_eq!(
            w.elements()
                .iter()
                .filter(|e| e.author_id() == Some(author.as_str()))
                .count(),
            1
        );
        w.click("command-palette", app);
        w.render_frame(app);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, w, app| w.input("Pinned account", app))
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, w, app| {
        let command = view.read(app).command_palette.as_ref().unwrap().1.clone();
        assert_eq!(command.read(app).matched_count(), 1);
        w.press("enter", app);
    })
    .unwrap();
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(window, |_, w, app| {
        assert!(view.read(app).selection == Selection::Account(c));
        assert!(view.read(app).command_palette.is_none());
        // Actual unpin of the direct account returns it to exactly the
        // remembered named section, while the group pin is unchanged.
        w.render_frame(app);
        w.click("pin-account", app);
        view.update(app, |v, cx| {
            v.data = v.store.load().unwrap();
            cx.notify();
        });
        w.render_frame(app);
        let author = format!("conclave.sidebar.account.{c}");
        assert_eq!(
            w.elements()
                .iter()
                .filter(|e| e.author_id() == Some(author.as_str()))
                .count(),
            1
        );
        assert!(!view.read(app).data.is_account_pinned(c));
        assert!(w.within(section_el(hidden)).find(account(c)).visible());
        assert_eq!(w.find(account(c)).bounds().size, bounds);
        assert!(
            w.within("sidebar-pinned-grid")
                .try_find(account(c))
                .is_none()
        );
        assert!(w.within("sidebar-pinned-grid").find(room.clone()).visible());
        view.update(app, |v, cx| {
            remove(v, work);
            cx.notify();
        });
        w.render_frame(app);
        assert!(w.try_find(section_el(work)).is_none());
        assert!(
            w.within("sidebar-section-default")
                .find(account(a))
                .visible()
        );
        assert!(
            w.within("sidebar-section-default")
                .find(account(b))
                .visible()
        );
        assert!(w.try_find(account(d)).is_none());
        view.update(app, |v, cx| {
            remove(v, hidden);
            cx.notify();
        });
        w.render_frame(app);
        assert!(w.try_find("sidebar-section-default").is_none());
        assert!(w.try_find(section_el(hidden)).is_none());
        for id in [a, b, c] {
            assert!(w.within("sidebar-direct-list").find(account(id)).visible());
        }
        assert!(w.try_find(account(d)).is_none());
        let v = view.read(app);
        assert_eq!(v.data.accounts, accounts);
        assert!(v.data.is_room_pinned(group));
        assert!(v.data.local_sections().sections().is_empty());
        assert!(
            v.store
                .load()
                .unwrap()
                .local_sections()
                .sections()
                .is_empty()
        );
        assert!(v.credentials.is_empty() && v.busy.is_empty());
    })
    .unwrap();
    cx.run_until_parked();
}
