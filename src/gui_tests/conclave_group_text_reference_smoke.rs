//! Native group local file-reference preparation. Synthetic chooser results
//! only, actual pinned temporary files; no composer injection or provider.
use super::{Selection, View, WorkbenchPage};
use conclave::{Account, Id, Provider, RoomMode, Snapshot, Store};
use gpui_kit::{
    AppContext as _, Bounds, Entity, SharedString, WindowBounds, WindowOptions,
    base::test_support::texts, point, px, size, test::TestWindowExt,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[test]
fn group_text_reference_native_explicit_prepare_remove_and_stale_scope() {
    std::thread::Builder::new()
        .name("group-text-reference-fixture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise)
        .unwrap()
        .join()
        .unwrap();
}
fn exercise() {
    let dir = tempfile::tempdir().unwrap();
    let store_path = dir.path().join("workspace.json");
    let store = Store::new(store_path.clone()).lock().unwrap();
    let mut data = Snapshot::default();
    let mut ids = Vec::new();
    for name in ["Alpha", "Beta"] {
        let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some(format!("fixture-profile-{name}"));
        a.remote_room = Some(format!("fixture-room-{name}"));
        ids.push(a.id);
        data.add_account(a).unwrap();
    }
    let [a, b]: [Id; 2] = ids.try_into().unwrap();
    let group = data
        .create_owned_room("Text fixture", vec![a, b], RoomMode::Manual)
        .unwrap();
    store.save(&data).unwrap();
    let baseline = std::fs::read(&store_path).unwrap();
    let one = dir.path().join("notes.txt");
    let two = dir.path().join("data.json");
    let empty = dir.path().join("empty.txt");
    std::fs::write(&one, "BEFORE_CHOOSER").unwrap();
    std::fs::write(&two, "{\"fixture\":true}").unwrap();
    std::fs::write(&empty, " \n").unwrap();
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
                    origin: point(px(0.), px(0.)),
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
    let view = slot.borrow_mut().take().unwrap();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click(SharedString::from(format!("room-{group}")), cx);
        assert!(view.read(cx).selection == Selection::Room(group));
        w.click(SharedString::from(format!("group-recipient-{b}")), cx);
        assert_eq!(
            view.read(cx).group_recipients.as_ref().unwrap().selected,
            std::collections::BTreeSet::from([b])
        );
        view.update(cx, |v, cx| {
            v.composer
                .update(cx, |i, cx| i.set_value("Existing local draft", w, cx))
        });
        w.click("group-text-reference-open", cx);
        assert!(w.find("group-text-dialog").visible());
        assert_eq!(w.find("group-text-prepare").disabled(), Some(true));
        view.update(cx, |v, cx| {
            v.group_text_fixture_choice(vec![one.clone(), two.clone(), empty.clone()], cx)
        });
        w.render_frame(cx);
        assert!(view.read(cx).group_text_fixture_ids().is_empty());
        assert!(w.find("group-text-status").visible());
        assert!(
            texts(w).iter().any(|t| t.text()
                == "Review exact selected paths, names and MIME hints, then Prepare locally. Size checked only on Prepare.")
        );
        // Exact rendered review, before any filesystem read.
        for (path, name, mime) in [
            (&one, "notes.txt", "text/plain"),
            (&two, "data.json", "application/json"),
            (&empty, "empty.txt", "text/plain"),
        ] {
            let path = path.display().to_string();
            let mime = format!("Declared MIME hint: {mime} · size checked on Prepare");
            let rendered = texts(w);
            assert!(rendered.iter().any(|t| t.text() == name));
            assert!(rendered.iter().any(|t| t.text() == path));
            assert!(rendered.iter().any(|t| t.text() == mime));
        }
        assert!(w.find("group-text-scroll").visible());
        assert_ne!(w.find("group-text-prepare").disabled(), Some(true));
        assert!(!texts(w).iter().any(|t| t.text().contains("BEFORE_CHOOSER")));
        // A chooser does not read bytes; explicit Prepare sees this revision.
        std::fs::write(&one, "EXACT @Alpha literal after chooser").unwrap();
        w.click("group-text-prepare", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let ids = view.read(cx).group_text_fixture_ids();
        assert_eq!(ids.len(), 2);
        assert!(
            texts(w)
                .iter()
                .any(|t| t.text() == "2 prepared, 1 skipped. Local only; nothing inserted or sent.")
        );
        assert!(texts(w).iter().any(|t| t.text() == "empty.txt: Empty text"));
        std::fs::write(&one, "DISK_REPLACEMENT_NEVER_DISPLAY").unwrap();
        let first = SharedString::from(format!("group-text-preview-{}", ids[0]));
        w.click(first, cx);
        assert!(w.find("group-text-literal-body").visible());
        assert!(
            texts(w)
                .iter()
                .any(|t| t.text() == "EXACT @Alpha literal after chooser")
        );
        assert!(
            !texts(w)
                .iter()
                .any(|t| t.text().contains("DISK_REPLACEMENT_NEVER_DISPLAY"))
        );
        assert_eq!(
            view.read(cx).composer.read(cx).value().as_ref(),
            "Existing local draft"
        );
        assert_eq!(
            view.read(cx).group_recipients.as_ref().unwrap().selected,
            std::collections::BTreeSet::from([b])
        );
        w.click(
            SharedString::from(format!("group-text-remove-{}", ids[0])),
            cx,
        );
        assert_eq!(view.read(cx).group_text_fixture_ids(), vec![ids[1]]);
        assert!(w.try_find("group-text-literal-body").is_none());
        w.click("group-text-close", cx);
        assert!(view.read(cx).group_text_dialog.is_none());
        assert_eq!(std::fs::read(&store_path).unwrap(), baseline);
    })
    .unwrap();
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("group-text-reference-open", cx);
        view.update(cx, |v, cx| {
            v.group_text_fixture_choice(vec![one.clone()], cx)
        });
        // Changed draft invalidates the exact review before any prepare.
        view.update(cx, |v, cx| {
            v.composer
                .update(cx, |i, cx| i.set_value("Different draft", w, cx))
        });
        w.render_frame(cx);
        assert!(view.read(cx).group_text_dialog.is_none());
        assert!(w.try_find("group-text-dialog").is_none());
        assert_eq!(
            view.read(cx).composer.read(cx).value().as_ref(),
            "Different draft"
        );
        assert!(
            view.read(cx)
                .data
                .rooms
                .iter()
                .find(|r| r.id == group)
                .unwrap()
                .queue
                .is_empty()
        );
        assert_eq!(std::fs::read(&store_path).unwrap(), baseline);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            v.composer
                .update(cx, |input, cx| input.set_value("", w, cx));
            cx.notify();
        });
        w.render_frame(cx);
        w.click("group-text-reference-open", cx);
        view.update(cx, |v, cx| {
            v.group_text_fixture_choice(vec![one.clone()], cx);
            assert!(v.group_text_dialog.is_some());
            // These are callbacks painted before the modal. They must not
            // stack another surface or change ownership while it is active.
            v.open_workbench_tool(WorkbenchPage::Prompts, w, cx);
            assert!(v.workbench_tool.is_none() && v.group_text_dialog.is_some());
            v.open_app_settings(w, cx);
            assert!(!v.app_settings_open && v.group_text_dialog.is_some());
            v.change_group_member(group, b, false, cx);
            assert!(v.data.require_group_owner(group, b).is_ok());
            assert!(v.group_text_dialog.is_some());
            // No frame between A→B→A: discard the exact chooser state
            // synchronously, rather than letting its old pin become valid.
            v.navigate(Selection::Workspace, w, cx);
            assert!(v.selection == Selection::Workspace);
            assert!(v.group_text_dialog.is_none());
            v.navigate(Selection::Room(group), w, cx);
            assert!(v.selection == Selection::Room(group));
            assert!(v.group_text_dialog.is_none());
        });
        w.render_frame(cx);
        assert!(w.try_find("group-text-dialog").is_none());
        assert_eq!(std::fs::read(&store_path).unwrap(), baseline);
    })
    .unwrap();
    cx.run_until_parked();
}
