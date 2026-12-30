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
    // Outbound review is separate from preparation, and queue admission
    // never calls the transport. Stop the navigation-started watcher BEFORE
    // creating any synthetic credential, using the actual modal action.
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("group-text-reference-open", cx);
        assert!(w.find("group-text-stop-observation").visible());
        w.click("group-text-stop-observation", cx);
        assert!(view.read(cx).group_watch.is_none());
        w.click("group-text-close", cx);
    })
    .unwrap();
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    let exact = "@Alpha @unknown\n[FINAL]\nliteral reference";
    std::fs::write(&one, exact).unwrap();
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            v.credentials
                .set(b, "synthetic-inert-token-not-used".into())
                .unwrap();
            // Caption-only strict @Beta route, even if selected chip differs.
            v.composer
                .update(cx, |i, cx| i.set_value("@Beta exact caption", w, cx));
            cx.notify();
        });
        w.render_frame(cx);
        w.click(SharedString::from(format!("group-recipient-{a}")), cx);
    })
    .unwrap();
    // All three source files are individually allowed and retained fully,
    // but their exact compiled body cannot be queued above MAX_TEXT.
    let large_names = ["large1.txt", "large2.txt", "large3.txt"];
    let large_paths = large_names.map(|name| dir.path().join(name));
    for path in &large_paths {
        std::fs::write(path, "x".repeat(90_000)).unwrap();
    }
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("group-text-reference-open", cx);
        view.update(cx, |v, cx| {
            v.group_text_fixture_choice(large_paths.to_vec(), cx)
        });
        w.click("group-text-prepare", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let ids = view.read(cx).group_text_fixture_ids();
        assert_eq!(ids.len(), 3);
        let size = "@Beta exact caption".len()
            + large_names
                .iter()
                .map(|name| format!("\n\n[Reference: {name}]\n").len() + 90_000)
                .sum::<usize>();
        let expected = format!("Text to send: {size} / {} UTF-8 bytes", conclave::MAX_TEXT);
        assert!(texts(w).iter().any(|t| t.text() == expected));
        assert!(w.find("group-text-outbound-over-limit").visible());
        assert_eq!(w.find("group-text-outbound-review").disabled(), Some(true));
        assert!(view.read(cx).group_text_fixture_outbound_ids().is_none());
        assert_eq!(std::fs::read(&store_path).unwrap(), baseline);
        w.click(
            SharedString::from(format!("group-text-remove-{}", ids[0])),
            cx,
        );
        assert_eq!(view.read(cx).group_text_fixture_ids().len(), 2);
        let size = size - format!("\n\n[Reference: {}]\n", large_names[0]).len() - 90_000;
        let expected = format!("Text to send: {size} / {} UTF-8 bytes", conclave::MAX_TEXT);
        assert!(texts(w).iter().any(|t| t.text() == expected));
        assert!(w.try_find("group-text-outbound-over-limit").is_none());
        assert_ne!(w.find("group-text-outbound-review").disabled(), Some(true));
        assert_eq!(std::fs::read(&store_path).unwrap(), baseline);
        // Core independently checks actual 180k review body. No need to
        // paint it in the native fixture; the smaller review below proves
        // actual pointer commit and stale actions.
        w.click("group-text-close", cx);
    })
    .unwrap();
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("group-text-reference-open", cx);
        view.update(cx, |v, cx| {
            v.group_text_fixture_choice(vec![one.clone(), two.clone()], cx)
        });
        assert!(view.read(cx).group_text_fixture_ids().is_empty());
        assert_eq!(std::fs::read(&store_path).unwrap(), baseline);
        w.click("group-text-prepare", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let old = cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(view.read(cx).group_text_fixture_ids().len(), 2);
        w.click("group-text-outbound-review", cx);
        assert!(w.find("group-text-outbound-body").visible());
        let expected = format!("@Beta exact caption\n\n[Reference: notes.txt]\n{exact}\n\n[Reference: data.json]\n{{\"fixture\":true}}");
        assert!(texts(w).iter().any(|t| t.text() == expected));
        assert!(texts(w).iter().any(|t| t.text() == "Recipient: Beta (Dot)"));
        assert!(texts(w).iter().any(|t| t.text() == "Profile: fixture-profile-Beta · Room: fixture-room-Beta"));
        let bytes = format!("{} UTF-8 bytes", expected.len());
        assert!(texts(w).iter().any(|t| t.text() == bytes));
        // A stale underlying observation action must not create a new watch.
        view.update(cx, |v, cx| v.toggle_group_watch(group, cx));
        assert!(view.read(cx).group_watch.is_none());
        assert_eq!(std::fs::read(&store_path).unwrap(), baseline);
        assert!(view.read(cx).group_watch.is_none());
        assert!(view.read(cx).busy.is_empty());
        let old = view.read(cx).group_text_fixture_outbound_ids().unwrap();
        w.click("group-text-outbound-back", cx);
        let ids = view.read(cx).group_text_fixture_ids();
        w.click(SharedString::from(format!("group-text-remove-{}", ids[1])), cx);
        // A different retained set gets a new review; old painted Queue
        // cannot consume it.
        w.click("group-text-outbound-review", cx);
        assert!(view.read(cx).group_text_fixture_outbound_ids().is_some());
        view.update(cx, |v, cx| v.group_text_fixture_confirm(old.0, old.1, w, cx));
        assert_eq!(std::fs::read(&store_path).unwrap(), baseline);
        assert_eq!(view.read(cx).composer.read(cx).value().as_ref(), "@Beta exact caption");
        // Changing the raw caption invalidates the exact displayed review.
        let stale = view.read(cx).group_text_fixture_outbound_ids().unwrap();
        view.update(cx, |v, cx| {
            v.composer.update(cx, |i, cx| i.set_value("@Alpha changed caption", w, cx));
            v.group_text_fixture_confirm(stale.0, stale.1, w, cx);
        });
        w.render_frame(cx);
        assert!(view.read(cx).group_text_dialog.is_none());
        assert_eq!(std::fs::read(&store_path).unwrap(), baseline);
        stale
    }).unwrap();
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            v.composer
                .update(cx, |i, cx| i.set_value("@Beta exact caption", w, cx));
            cx.notify();
        });
        w.render_frame(cx);
        w.click("group-text-reference-open", cx);
        view.update(cx, |v, cx| {
            v.group_text_fixture_choice(vec![one.clone()], cx)
        });
        w.click("group-text-prepare", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("group-text-outbound-review", cx);
        let expected = format!("@Beta exact caption\n\n[Reference: notes.txt]\n{exact}");
        assert!(texts(w).iter().any(|t| t.text() == expected));
        // Replaced file cannot change the immutable reviewed prompt.
        std::fs::write(&one, "REPLACEMENT_AFTER_REVIEW").unwrap();
        view.update(cx, |v, cx| {
            v.group_text_fixture_confirm(old.0, old.1, w, cx)
        });
        assert_eq!(std::fs::read(&store_path).unwrap(), baseline);
        w.click("group-text-queue-confirm", cx);
        let v = view.read(cx);
        assert!(v.group_text_dialog.is_none());
        assert!(v.group_watch.is_none());
        assert!(v.busy.is_empty());
        assert!(v.composer.read(cx).value().is_empty());
        let r = v.data.rooms.iter().find(|r| r.id == group).unwrap();
        assert_eq!(r.queue.len(), 1);
        assert!(r.active.is_none());
        assert_eq!(r.queue[0].member, b);
        assert_eq!(r.queue[0].prompt, expected);
        assert_eq!(r.messages.last().unwrap().text, expected);
        assert_ne!(std::fs::read(&store_path).unwrap(), baseline);
    })
    .unwrap();
    // No Send next or observation action in this fixture.
    cx.run_until_parked();
}

#[test]
fn native_group_text_references_ordered_explicit_multi_review_and_local_queue() {
    for (width, height) in [(1440., 900.), (1024., 768.)] {
        for explicit_aliases in [false, true] {
            std::thread::Builder::new()
                .name("group-text-multi-fixture".into())
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise_multi(width, height, explicit_aliases))
                .unwrap()
                .join()
                .unwrap();
        }
    }
}

fn exercise_multi(width: f32, height: f32, explicit_aliases: bool) {
    use gpui_kit::{ParentElement as _, component::WindowExt as _};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let store = Store::new(path.clone()).lock().unwrap();
    let mut data = Snapshot::default();
    let many = width < 1200. && !explicit_aliases;
    let mut all_names = vec!["Alpha", "Beta", "Gamma"];
    if many {
        all_names.extend(["Delta", "Echo", "Foxtrot", "Golf", "Hotel", "India"]);
    }
    let mut ids = Vec::new();
    for &name in &all_names {
        let mut account =
            Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        account.remote_profile = Some(format!("fixture-profile-{name}"));
        account.remote_room = Some(format!("fixture-room-{name}"));
        let id = account.id;
        ids.push(id);
        data.add_account(account).unwrap();
        data.append(
            id,
            conclave::Message::new(
                conclave::Role::User,
                format!("PRIVATE-{name}-never-in-reference"),
                None,
                conclave::Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
    }
    let (a, b, c) = (ids[0], ids[1], ids[2]);
    let group = data
        .create_owned_room("Multi reference fixture", ids.clone(), RoomMode::Manual)
        .unwrap();
    store.save(&data).unwrap();
    let baseline = std::fs::read(&path).unwrap();
    let private_before = ids
        .iter()
        .map(|&id| serde_json::to_vec(data.messages(id)).unwrap())
        .collect::<Vec<_>>();
    let file = dir.path().join("references.txt");
    let literal = "Exact local reference; @Gamma remains literal";
    std::fs::write(&file, literal).unwrap();
    let caption = if explicit_aliases {
        "@Beta @Alpha exact caption"
    } else {
        ""
    };
    let mut targets = if explicit_aliases {
        vec![b, a]
    } else {
        vec![a, b]
    };
    let mut names = if explicit_aliases {
        vec!["Beta", "Alpha"]
    } else {
        vec!["Alpha", "Beta"]
    };
    if many {
        targets.extend_from_slice(&ids[3..]);
        names.extend_from_slice(&all_names[3..]);
    }
    let expected = format!(
        "{}\n\n[Reference: references.txt]\n{literal}",
        if explicit_aliases {
            caption
        } else {
            conclave::group_text_reference::REFERENCE_ONLY_CAPTION
        }
    );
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
                    origin: point(px(0.), px(0.)),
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
    let handle = app.update(|cx| cx.windows().last().copied()).unwrap();
    drop(opening);
    let view = slot.borrow_mut().take().unwrap();
    app.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click(SharedString::from(format!("room-{group}")), cx);
        view.update(cx, |v, cx| {
            v.set_group_watch(None); // before synthetic credentials
            v.inspector = false;
            v.credentials.set(a, "synthetic-a-not-used".into()).unwrap();
            v.credentials.set(b, "synthetic-b-not-used".into()).unwrap();
            for id in &ids[3..] {
                v.credentials
                    .set(*id, "synthetic-extra-not-used".into())
                    .unwrap();
            }
            // Gamma has no credential; never selected by the literal reference.
            v.composer
                .update(cx, |input, cx| input.set_value(caption, w, cx));
            cx.notify();
        });
        w.render_frame(cx);
        if explicit_aliases {
            // Caption @aliases intentionally override the unrelated chip.
            w.click(SharedString::from(format!("group-recipient-{c}")), cx);
        } else if many {
            // The existing explicit All action, then remove Gamma before
            // opening the dialog, gives eight checked recipients in roster order.
            w.click("group-recipient-all", cx);
            w.render_frame(cx);
            w.click(SharedString::from(format!("group-recipient-{c}")), cx);
        } else {
            // Clicking B then A still follows existing checked roster order.
            w.click(SharedString::from(format!("group-recipient-{b}")), cx);
            w.click(SharedString::from(format!("group-recipient-{a}")), cx);
        }
        w.render_frame(cx);
        assert_eq!(
            view.read(cx).group_recipients.as_ref().unwrap().selected,
            if explicit_aliases {
                std::collections::BTreeSet::from([c])
            } else {
                targets.iter().copied().collect()
            }
        );
        w.click("group-text-reference-open", cx);
        view.update(cx, |v, cx| {
            v.group_text_fixture_choice(vec![file.clone()], cx)
        });
        w.render_frame(cx);
        w.click("group-text-prepare", cx);
    })
    .unwrap();
    app.run_until_parked();
    let old = app
        .update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(view.read(cx).group_text_fixture_ids().len(), 1);
            w.click("group-text-outbound-review", cx);
            w.render_frame(cx);
            assert!(w.find("group-text-outbound-body").visible());
            let queue_label = format!("Queue text for {} recipients", targets.len());
            assert_eq!(
                w.find("group-text-queue-confirm").label(),
                Some(queue_label.as_str())
            );
            let rendered = texts(w);
            assert!(rendered.iter().any(|t| t.text() == expected));
            let heading = format!("Recipients ({}) in dispatch order", targets.len());
            assert!(rendered.iter().any(|t| t.text() == heading));
            for (i, name) in names.iter().take(2).enumerate() {
                let label = format!("{}. {} (Dot)", i + 1, name);
                let route = format!("Profile: fixture-profile-{name} · Room: fixture-room-{name}");
                assert!(rendered.iter().any(|t| t.text() == label));
                assert!(rendered.iter().any(|t| t.text() == route));
            }
            let first = w.find(SharedString::from(format!(
                "group-text-reviewed-target-{}",
                targets[0]
            )));
            let second = w.find(SharedString::from(format!(
                "group-text-reviewed-target-{}",
                targets[1]
            )));
            assert!(first.visible() && second.visible());
            assert!(first.bounds().bottom() <= second.bounds().top());
            if many {
                let last_id = SharedString::from(format!(
                    "group-text-reviewed-target-{}",
                    targets.last().unwrap()
                ));
                let list = w.find("group-text-reviewed-targets").bounds();
                assert!(w.find(last_id.clone()).bounds().bottom() > list.bottom());
                w.scroll(
                    "group-text-reviewed-targets",
                    gpui_kit::ScrollDelta::Pixels(point(px(0.), px(-640.))),
                    cx,
                );
                w.render_frame(cx);
                let list = w.find("group-text-reviewed-targets").bounds();
                let last = w.find(last_id);
                assert!(
                    last.visible()
                        && last.bounds().top() >= list.top()
                        && last.bounds().bottom() <= list.bottom(),
                    "last reviewed route must be scrollable into view"
                );
                let name = names.last().unwrap();
                let label = format!("{}. {} (Dot)", targets.len(), name);
                let route = format!("Profile: fixture-profile-{name} · Room: fixture-room-{name}");
                let rendered = texts(w);
                assert!(rendered.iter().any(|t| t.text() == label && t.visible()));
                assert!(rendered.iter().any(|t| t.text() == route && t.visible()));
                assert!(w.find("group-text-queue-confirm").visible());
            }
            assert!(
                w.try_find(SharedString::from(format!(
                    "group-text-reviewed-target-{c}"
                )))
                .is_none()
            );
            assert_eq!(std::fs::read(&path).unwrap(), baseline);
            view.read(cx).group_text_fixture_outbound_ids().unwrap()
        })
        .unwrap();
    // A covered review cannot accept a held old painted confirmation.
    app.update_window(handle, |_, w, cx| {
        let cover = w.open_dialog(cx, |d, _, _| {
            d.title("Synthetic cover").child(gpui_kit::div())
        });
        w.render_frame(cx);
        view.update(cx, |v, cx| {
            v.group_text_fixture_confirm(old.0, old.1, w, cx)
        });
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        assert!(view.read(cx).group_text_fixture_outbound_ids() == Some(old));
        w.close_dialog_by_id(cover, cx);
        w.render_frame(cx);
    })
    .unwrap();
    app.advance_clock(std::time::Duration::from_secs(1));
    app.run_until_parked();
    // A real in-window GPUI prompt has its own focus and active marker.
    // TestPlatform's default platform prompt is not an in-window marker,
    // so install a synthetic renderable prompt for this guarded witness.
    struct PromptProbe(gpui_kit::FocusHandle);
    impl gpui_kit::Focusable for PromptProbe {
        fn focus_handle(&self, _: &gpui_kit::App) -> gpui_kit::FocusHandle {
            self.0.clone()
        }
    }
    impl gpui_kit::EventEmitter<gpui_kit::PromptResponse> for PromptProbe {}
    impl gpui_kit::Render for PromptProbe {
        fn render(
            &mut self,
            _: &mut gpui_kit::Window,
            _: &mut gpui_kit::Context<Self>,
        ) -> impl gpui_kit::IntoElement {
            gpui_kit::div().child("Synthetic prompt")
        }
    }
    let prompt_slot = Rc::new(RefCell::new(None::<Entity<PromptProbe>>));
    let capture_prompt = prompt_slot.clone();
    app.update(|cx| {
        cx.set_prompt_builder(move |_, _, _, _, handle, w, cx| {
            let probe = cx.new(|cx| PromptProbe(cx.focus_handle()));
            *capture_prompt.borrow_mut() = Some(probe.clone());
            handle.with_view(probe, w, cx)
        })
    });
    app.update_window(handle, |_, w, cx| {
        let _pending = w.prompt(
            gpui_kit::PromptLevel::Warning,
            "Synthetic prompt",
            None,
            &["OK"],
            cx,
        );
        assert!(w.has_active_prompt());
        w.render_frame(cx);
        view.update(cx, |v, cx| {
            v.group_text_fixture_confirm(old.0, old.1, w, cx)
        });
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        assert!(view.read(cx).group_text_fixture_outbound_ids() == Some(old));
        let probe = prompt_slot.borrow_mut().take().unwrap();
        probe.update(cx, |_, cx| cx.emit(gpui_kit::PromptResponse(0)));
    })
    .unwrap();
    app.run_until_parked();
    app.update(|cx| cx.reset_prompt_builder());
    app.update_window(handle, |_, w, _| assert!(!w.has_active_prompt()))
        .unwrap();
    // Generation replacement on the non-head selected recipient invalidates
    // the entire review, not a partial queue of the still-current first.
    app.update_window(handle, |_, w, cx| {
        view.update(cx, |v, cx| {
            v.credentials
                .set(targets[1], "replacement-synthetic-not-used".into())
                .unwrap();
            v.group_text_fixture_confirm(old.0, old.1, w, cx);
        });
        w.render_frame(cx);
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        assert!(view.read(cx).group_text_dialog.is_none());
    })
    .unwrap();
    app.advance_clock(std::time::Duration::from_secs(1));
    app.run_until_parked();
    app.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("group-text-reference-open", cx);
        view.update(cx, |v, cx| {
            v.group_text_fixture_choice(vec![file.clone()], cx)
        });
        w.render_frame(cx);
        w.click("group-text-prepare", cx);
    })
    .unwrap();
    app.run_until_parked();
    app.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("group-text-outbound-review", cx);
        w.render_frame(cx);
        assert!(texts(w).iter().any(|t| t.text() == expected));
        assert!(view.read(cx).group_text_fixture_outbound_ids() != Some(old));
        // Held first review never consumes the replacement.
        view.update(cx, |v, cx| {
            v.group_text_fixture_confirm(old.0, old.1, w, cx)
        });
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        w.click("group-text-queue-confirm", cx);
        w.render_frame(cx);
        let v = view.read(cx);
        assert!(v.group_text_dialog.is_none());
        assert!(v.group_watch.is_none() && v.group_observation_leases.is_empty());
        assert!(v.busy.is_empty());
        assert!(v.composer.read(cx).value().is_empty());
        let r = v.data.rooms.iter().find(|r| r.id == group).unwrap();
        assert_eq!(r.queue.len(), targets.len());
        assert!(r.active.is_none());
        assert_eq!(r.messages.len(), 1);
        assert_eq!(r.messages[0].text, expected);
        assert!(r.member_deliveries.is_empty());
        for (turn, target) in r.queue.iter().zip(targets.iter().copied()) {
            assert_eq!(turn.member, target);
            assert_eq!(turn.prompt, expected);
            assert_eq!(turn.depth, 0);
            assert!(turn.invoked_by.is_none());
        }
        assert_eq!(
            ids.iter()
                .map(|&id| serde_json::to_vec(v.data.messages(id)).unwrap())
                .collect::<Vec<_>>(),
            private_before
        );
        assert_ne!(std::fs::read(&path).unwrap(), baseline);
        // Raw persisted queue and public row exactly match local admission.
        // Store::load is recovery, not the raw state: it deliberately clears
        // pending turns and pauses the room after restart, never auto-sends.
        let saved: Snapshot = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        saved.validate().unwrap();
        let saved_room = saved.rooms.iter().find(|r| r.id == group).unwrap();
        assert_eq!(
            saved_room
                .queue
                .iter()
                .map(|t| t.member)
                .collect::<Vec<_>>(),
            targets
        );
        assert_eq!(saved_room.messages.len(), 1);
        assert_eq!(saved_room.messages[0].text, expected);
        let recovered = v.store.load().unwrap();
        let recovered_room = recovered.rooms.iter().find(|r| r.id == group).unwrap();
        assert!(recovered_room.queue.is_empty() && recovered_room.active.is_none());
        assert_eq!(
            recovered_room.paused,
            Some(conclave::PauseReason::DeliveryUnknown)
        );
        assert_eq!(recovered_room.messages.len(), 1);
        assert_eq!(recovered_room.messages[0].text, expected);
    })
    .unwrap();
    // Never click Send next or start group observation.
    app.run_until_parked();
}

#[test]
fn group_reference_disclosure_native_eager_and_virtual_find_copy() {
    for (width, height) in [(1440., 900.), (1024., 768.)] {
        for long in [false, true] {
            std::thread::Builder::new()
                .name("group-reference-disclosure-fixture".into())
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise_disclosure(width, height, long))
                .unwrap()
                .join()
                .unwrap();
        }
    }
}

fn exercise_disclosure(width: f32, height: f32, long: bool) {
    use conclave::{
        Credentials, Delivery, Message, Role,
        group_text_reference::{
            OutboundReferenceInput, OutboundReferenceReview, PreparedReferences,
            Selection as ReferenceFileSelection,
        },
    };
    use gpui_kit::{FollowMode, ListOffset, test::TestQueryExt as _};
    use std::collections::BTreeSet;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let store = Store::new(path.clone()).lock().unwrap();
    let mut data = Snapshot::default();
    let mut ids = Vec::new();
    let mut credentials = Credentials::default();
    for name in ["Alpha", "Beta"] {
        let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some(format!("fixture-profile-{name}"));
        a.remote_room = Some(format!("fixture-room-{name}"));
        let id = a.id;
        data.add_account(a).unwrap();
        data.append(
            id,
            Message::new(
                Role::User,
                "PRIVATE_DISCLOSURE_FIXTURE".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
        credentials
            .set(id, format!("synthetic-unused-{name}"))
            .unwrap();
        ids.push(id);
    }
    let group = data
        .create_owned_room("Reference display fixture", ids.clone(), RoomMode::Manual)
        .unwrap();
    if long {
        data.rooms[0].messages.extend((0..598).map(|i| {
            Message::new(
                Role::System,
                format!("Synthetic row {i}"),
                None,
                Delivery::Accepted,
            )
            .unwrap()
        }));
    }
    // Marker-looking ordinary human text must never turn into a disclosure.
    let legacy = "Ordinary user\n\n[Reference: pretend.md]\nORDINARY_LITERAL";
    let ordinary = Message::new(Role::User, legacy.into(), None, Delivery::Accepted).unwrap();
    let ordinary_id = ordinary.id;
    data.rooms[0].messages.push(ordinary);
    let files = [dir.path().join("notes.txt"), dir.path().join("report.md")];
    let literal_one = "First literal 🐈\n[Reference: child.txt]\nNot nested";
    let literal_two = format!("FIND_REFERENCE_ONLY\n{}", "Second α line\n".repeat(32));
    std::fs::write(&files[0], literal_one).unwrap();
    std::fs::write(&files[1], &literal_two).unwrap();
    let prepared = PreparedReferences::open_picker_selection(
        &data,
        group,
        &[
            ReferenceFileSelection::new(&files[0], "notes.txt", "text/plain"),
            ReferenceFileSelection::new(&files[1], "report.md", "text/plain"),
        ],
        &files,
        0,
        true,
    )
    .unwrap();
    let references = prepared.added().iter().map(|r| r.id()).collect::<Vec<_>>();
    let caption = "Reviewed caption for Alpha";
    let input = OutboundReferenceInput {
        caption,
        targets: &ids,
        explicit_selected_target: true,
        reference_ids: &references,
        credentials: &credentials,
        busy: &BTreeSet::new(),
    };
    let review = OutboundReferenceReview::prepare(&data, &prepared, &input).unwrap();
    let expected = review.body().to_owned();
    let review_id = review.id();
    let candidate = review
        .confirm(review_id, &data, &prepared, &input, true)
        .unwrap();
    store
        .enqueue_group_text_reference(&mut data, candidate, &prepared, &input)
        .unwrap();
    let row_id = data.rooms[0].messages.last().unwrap().id;
    assert_eq!(data.rooms[0].messages.len(), if long { 600 } else { 2 });
    let before = std::fs::read(&path).unwrap();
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
                    origin: point(px(0.), px(0.)),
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
    let handle = app.update(|cx| cx.windows().last().copied()).unwrap();
    drop(opening);
    let view = slot.borrow_mut().take().unwrap();
    app.update(|cx| {
        gpui_kit::component::Theme::change(
            if long {
                gpui_kit::component::ThemeMode::Dark
            } else {
                gpui_kit::component::ThemeMode::Light
            },
            None,
            cx,
        )
    });
    let toggle = |n| SharedString::from(format!("group-reference-toggle-{row_id}-{n}"));
    let body = |n| SharedString::from(format!("group-reference-body-{row_id}-{n}"));
    let scroll = |n| SharedString::from(format!("group-reference-scroll-{row_id}-{n}"));
    let old_control = app
        .update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.click(SharedString::from(format!("room-{group}")), cx);
            view.update(cx, |v, cx| {
                v.set_group_watch(None);
                v.inspector = false;
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(view.read(cx).virtual_group.is_some(), long);
            if let Some(timeline) = &view.read(cx).virtual_group {
                assert!(timeline.painted_keys().len() < 600);
            }
            assert!(texts(w).iter().any(|t| t.visible() && t.text() == caption));
            assert!(texts(w).iter().any(|t| t.visible() && t.text() == legacy));
            assert!(
                w.try_find(SharedString::from(format!(
                    "group-reference-toggle-{ordinary_id}-0"
                )))
                .is_none()
            );
            assert!(w.find(toggle(0)).visible() && w.find(toggle(1)).visible());
            assert!(w.try_find(body(0)).is_none() && w.try_find(body(1)).is_none());
            assert!(!texts(w).iter().any(|t| t.text() == expected));
            // The disclosure is right-aligned below the caption in native layout.
            let caption_box = w
                .find(SharedString::from(format!("chat-message-{row_id}")))
                .bounds();
            assert!(caption_box.bottom() <= w.find(toggle(0)).bounds().top());
            if let Some(timeline) = &view.read(cx).virtual_group {
                timeline.state().set_follow_mode(FollowMode::Normal);
                let current = timeline.state().logical_scroll_top();
                timeline.state().scroll_to(ListOffset {
                    item_ix: current.item_ix,
                    offset_in_item: current.offset_in_item,
                });
            }
            let anchor = view
                .read(cx)
                .virtual_group
                .as_ref()
                .map(|t| t.state().logical_scroll_top());
            let old_control = view
                .read(cx)
                .reference_fixture_control(group, row_id, 0)
                .unwrap();
            w.click(toggle(0), cx);
            w.render_frame(cx);
            assert!(w.find(body(0)).visible());
            assert!(texts(w).iter().any(|t| t.text() == literal_one));
            assert!(w.try_find(body(1)).is_none());
            if let Some(before) = anchor {
                let after = view
                    .read(cx)
                    .virtual_group
                    .as_ref()
                    .unwrap()
                    .state()
                    .logical_scroll_top();
                assert_eq!(before.item_ix, after.item_ix);
                assert_eq!(before.offset_in_item, after.offset_in_item);
            }
            // Find reveals only the exact tagged matching text. Manual first
            // expansion must survive Find and its closing independently.
            w.click("group-search-toggle", cx);
            w.render_frame(cx);
            w.input("FIND_REFERENCE_ONLY", cx);
            w.render_frame(cx);
            old_control
        })
        .unwrap();
    app.run_until_parked();
    app.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(view.read(cx).group_find_selected(group), Some(row_id));
        assert!(w.find(body(1)).visible());
        assert!(w.find(body(0)).visible());
        assert_eq!(w.find(toggle(1)).disabled(), Some(true));
        let scroll_bounds = w.find(scroll(1)).bounds();
        assert!(scroll_bounds.size.height <= w.rem_size() * 12. + px(2.));
        let body_bounds = w.find(body(1)).bounds();
        assert!(body_bounds.size.height > scroll_bounds.size.height);
        let v = view.read(cx);
        let viewport = v.virtual_group.as_ref().map_or_else(
            || v.group_find_scroll.bounds(),
            |timeline| timeline.state().viewport_bounds(),
        );
        assert!(scroll_bounds.top() >= viewport.top() - px(1.));
        assert!(
            scroll_bounds.top() + (w.rem_size()*2.).min(scroll_bounds.size.height)
                <= viewport.bottom() + px(1.),
            "explicit Find failed to reveal the first lines of the matching reference: {scroll_bounds:?}, viewport {viewport:?}",
        );
        assert!(!v.reference_fixture_reveal_pending());
    })
    .unwrap();
    app.run_until_parked();
    let image = app
        .capture_screenshot(handle)
        .expect("real WGPU expanded disclosure frame");
    assert!(image.pixels().any(|p| p.0 != image.get_pixel(0, 0).0));
    if let Some(output) = std::env::var_os("CONCLAVE_GROUP_REFERENCE_SMOKE_SCREENSHOTS") {
        let path = std::path::PathBuf::from(output).join(format!(
            "{width:.0}-{}-find.png",
            if long { "virtual" } else { "eager" }
        ));
        image.save(path).unwrap();
    }
    app.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let scroll_bounds = w.find(scroll(1)).bounds();
        let body_bounds = w.find(body(1)).bounds();
        let offset = body_bounds.top() - scroll_bounds.top();
        w.scroll(
            scroll(1),
            gpui_kit::ScrollDelta::Pixels(point(px(0.), px(-120.))),
            cx,
        );
        w.render_frame(cx);
        assert!(w.find(body(1)).bounds().top() - w.find(scroll(1)).bounds().top() < offset);
        w.scroll(
            scroll(1),
            gpui_kit::ScrollDelta::Pixels(point(px(0.), px(240.))),
            cx,
        );
        w.render_frame(cx);
        // Genuine ordinary wheel movement after the explicit Find reveal
        // must not be undone by a repeated measurement or a repaint.
        if width < 1200. {
            use gpui_kit::{InputEvent as _, MouseMoveEvent, ScrollEvent};
            let v = view.read(cx);
            let before_virtual = v
                .virtual_group
                .as_ref()
                .map(|t| t.state().logical_scroll_top());
            let before_eager = v.group_find_scroll.offset();
            let viewport = v.virtual_group.as_ref().map_or_else(
                || v.group_find_scroll.bounds(),
                |t| t.state().viewport_bounds(),
            );
            // The left padding is within the outer list, outside the
            // right-aligned nested reference scroll area.
            let position = point(viewport.left() + px(8.), viewport.center().y);
            w.dispatch_event(
                MouseMoveEvent {
                    position,
                    pressed_button: None,
                    modifiers: w.modifiers(),
                }
                .to_platform_input(),
                cx,
            );
            w.render_frame(cx);
            w.dispatch_event(
                ScrollEvent {
                    position,
                    delta: gpui_kit::ScrollDelta::Pixels(point(px(0.), px(180.))),
                    modifiers: w.modifiers(),
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
            w.render_frame(cx);
            let v = view.read(cx);
            assert!(
                before_virtual
                    != v.virtual_group
                        .as_ref()
                        .map(|t| t.state().logical_scroll_top())
                    || before_eager != v.group_find_scroll.offset(),
                "test must witness actual outer wheel movement"
            );
        }
    })
    .unwrap();
    app.run_until_parked();
    app.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let v = view.read(cx);
        let before_virtual = v
            .virtual_group
            .as_ref()
            .map(|t| t.state().logical_scroll_top());
        let before_eager = v.group_find_scroll.offset();
        view.update(cx, |_, cx| cx.notify());
        w.render_frame(cx);
        let v = view.read(cx);
        assert_eq!(
            before_virtual,
            v.virtual_group
                .as_ref()
                .map(|t| t.state().logical_scroll_top())
        );
        assert_eq!(before_eager, v.group_find_scroll.offset());
        assert!(!v.reference_fixture_reveal_pending());
    })
    .unwrap();
    // A passive result change may preserve the ordinary row Find reveal,
    // but must never create another specific reference-body scroll intent.
    app.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("group-search-close", cx);
        view.update(cx, |v, cx| {
            let ordinary = v
                .data
                .rooms
                .iter_mut()
                .find(|r| r.id == group)
                .unwrap()
                .messages
                .iter_mut()
                .find(|m| m.id == ordinary_id)
                .unwrap();
            ordinary.text = format!("{legacy} FIND_REFERENCE_ONLY");
            cx.notify();
        });
        w.render_frame(cx);
        w.click("group-search-toggle", cx);
        w.render_frame(cx);
        w.input("FIND_REFERENCE_ONLY", cx);
        w.render_frame(cx);
    })
    .unwrap();
    app.run_until_parked();
    app.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(view.read(cx).group_find_selected(group), Some(ordinary_id));
        assert!(!view.read(cx).reference_fixture_reveal_present());
        view.update(cx, |v, cx| {
            let ordinary = v
                .data
                .rooms
                .iter_mut()
                .find(|r| r.id == group)
                .unwrap()
                .messages
                .iter_mut()
                .find(|m| m.id == ordinary_id)
                .unwrap();
            ordinary.text = legacy.into();
            cx.notify();
        });
        w.render_frame(cx);
        assert_eq!(view.read(cx).group_find_selected(group), Some(row_id));
        assert!(
            !view.read(cx).reference_fixture_reveal_present(),
            "passive selected replacement must not issue a targeted scroll"
        );
        w.click("group-search-next", cx);
        w.render_frame(cx);
    })
    .unwrap();
    app.run_until_parked();
    app.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(view.read(cx).reference_fixture_reveal_present());
        assert!(!view.read(cx).reference_fixture_reveal_pending());
        // Same selected UUID still matches the query, but its changed
        // canonical body invalidates the pending reference pin. Restoring
        // the exact prior bytes cannot resurrect the old scroll intent.
        view.update(cx, |v, cx| {
            assert!(v.reference_fixture_rearm());
            let row = v
                .data
                .rooms
                .iter_mut()
                .find(|r| r.id == group)
                .unwrap()
                .messages
                .last_mut()
                .unwrap();
            row.text.push_str(" changed but same search hit");
            cx.notify();
        });
        w.render_frame(cx);
        assert_eq!(view.read(cx).group_find_selected(group), Some(row_id));
        assert!(!view.read(cx).reference_fixture_reveal_present());
        view.update(cx, |v, cx| {
            v.data
                .rooms
                .iter_mut()
                .find(|r| r.id == group)
                .unwrap()
                .messages
                .last_mut()
                .unwrap()
                .text = expected.clone();
            cx.notify();
        });
        w.render_frame(cx);
        assert_eq!(view.read(cx).group_find_selected(group), Some(row_id));
        assert!(!view.read(cx).reference_fixture_reveal_present());
        w.click("group-search-next", cx);
        w.render_frame(cx);
    })
    .unwrap();
    app.run_until_parked();
    app.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(view.read(cx).reference_fixture_reveal_present());
        assert!(!view.read(cx).reference_fixture_reveal_pending());
        assert!(view.update(cx, |v, cx| v.reference_fixture_invalid_probe(w, cx)));
        w.render_frame(cx);
        assert!(!view.read(cx).reference_fixture_reveal_pending());
    })
    .unwrap();
    let current = app
        .update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.click("group-search-close", cx);
            w.render_frame(cx);
            if w.try_find("group-jump-latest").is_some_and(|b| b.visible()) {
                w.click("group-jump-latest", cx);
                w.render_frame(cx);
            }
            assert!(w.find(body(0)).visible());
            assert!(w.try_find(body(1)).is_none());
            w.click(toggle(0), cx);
            w.render_frame(cx);
            assert!(w.try_find(body(0)).is_none());
            assert!(w.try_find(body(1)).is_none());
            // Held closed callback must not reopen after open/close ABA.
            view.update(cx, |v, cx| v.reference_fixture_toggle(&old_control, w, cx));
            w.render_frame(cx);
            assert!(w.try_find(body(0)).is_none());
            let current = view
                .read(cx)
                .reference_fixture_control(group, row_id, 0)
                .unwrap();
            // A covered current callback and a same-UUID body replacement fail
            // closed. The altered row is literal, not reparsed as a reference.
            use gpui_kit::{ParentElement as _, component::WindowExt as _};
            let cover = w.open_dialog(cx, |d, _, _| {
                d.title("Synthetic cover").child(gpui_kit::div())
            });
            w.render_frame(cx);
            view.update(cx, |v, cx| v.reference_fixture_toggle(&current, w, cx));
            w.close_dialog_by_id(cover, cx);
            w.render_frame(cx);
            assert!(w.try_find(body(0)).is_none());
            current
        })
        .unwrap();
    app.advance_clock(std::time::Duration::from_secs(1));
    app.run_until_parked();
    app.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        view.update(cx, |v, cx| {
            let row = v
                .data
                .rooms
                .iter_mut()
                .find(|r| r.id == group)
                .unwrap()
                .messages
                .last_mut()
                .unwrap();
            row.text = "Changed exact body [Reference: notes.txt]".into();
            v.reference_fixture_toggle(&current, w, cx);
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.try_find(toggle(0)).is_none());
        assert!(
            texts(w)
                .iter()
                .any(|t| t.text() == "Changed exact body [Reference: notes.txt]")
        );
        view.update(cx, |v, cx| {
            v.data
                .rooms
                .iter_mut()
                .find(|r| r.id == group)
                .unwrap()
                .messages
                .last_mut()
                .unwrap()
                .text = expected.clone();
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.find(toggle(0)).visible());
        assert!(w.try_find(body(0)).is_none());
        view.update(cx, |v, cx| {
            v.invalidate_profile_switch_route();
            v.reference_fixture_toggle(&current, w, cx);
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.try_find(body(0)).is_none());
        assert_eq!(std::fs::read(&path).unwrap(), before);
        let v = view.read(cx);
        let r = v.data.rooms.iter().find(|r| r.id == group).unwrap();
        assert_eq!(r.messages.last().unwrap().text, expected);
        assert_eq!(r.queue.len(), 2);
        assert!(r.queue.iter().all(|t| t.prompt == expected));
        assert!(v.group_watch.is_none() && v.busy.is_empty());
        assert!(v.group_observation_leases.is_empty());
        // Stock public transcript Copy action operates on the canonical
        // unopened body, not the visually separated caption or private DM.
        w.click("workbench-export", cx);
        w.render_frame(cx);
        let copy = w.find_by_label("Copy as Markdown");
        w.within("popup-menu")
            .click(copy.path().last().unwrap().clone(), cx);
        w.render_frame(cx);
        let copied = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap();
        assert!(copied.contains(&expected));
        assert!(copied.contains(legacy));
        assert!(!copied.contains("PRIVATE_DISCLOSURE_FIXTURE"));
        assert_eq!(std::fs::read(&path).unwrap(), before);
    })
    .unwrap();
    app.run_until_parked();
    let image = app
        .capture_screenshot(handle)
        .expect("real WGPU disclosure frame");
    assert!(image.pixels().any(|p| p.0 != image.get_pixel(0, 0).0));
    if let Some(output) = std::env::var_os("CONCLAVE_GROUP_REFERENCE_SMOKE_SCREENSHOTS") {
        let path = std::path::PathBuf::from(output).join(format!(
            "{width:.0}-{}-collapsed.png",
            if long { "virtual" } else { "eager" }
        ));
        image.save(path).unwrap();
    }
}
