//! BotArk's app-level New bot key. Reuse the existing dialog and draft gate.
use super::*;
use gpui_kit::component::WindowExt as _;

impl View {
    pub(super) fn keyboard_open_new_bot(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.adding
            || self.room_creating
            || self.command_palette.is_some()
            || self.workbench_tool.is_some()
            || self.saved_document.is_some()
            || self.direct_reader.is_some()
            || self.vault_busy
            || self.dot_picker_request.is_some()
            || self.workspace_context_chooser.is_some()
            || self.memory_snapshot_choice_pending()
            || self.local_memory_editor.pending()
            || self.sealed_memory.lifecycle_work_pending(cx)
            || self.verified_memory_pending.is_some()
            || self.verified_memory_review.is_some()
            || self.dot_memory_source_review.is_some()
            || self.dot_memory_draft_origin.is_some()
            || self.dot_memory_save_review.is_some()
            || !self.dot_memory_source_path.read(cx).value().is_empty()
            || !self.dot_memory_edit_text.read(cx).value().is_empty()
            || !self.dot_memory_draft_path.read(cx).value().is_empty()
            || matches!(self.selection, Selection::Account(id) | Selection::Room(id) if self.busy.contains_key(&id))
            || self.composer.read(cx).is_composing()
            || self.direct_search_query.read(cx).is_composing()
            || self.group_find_query.read(cx).is_composing()
        {
            return;
        }
        // The pointer handler already refuses to discard a composer draft,
        // a pending reply/attachment, or another protected Add origin.
        self.open_add_dialog(w, cx);
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::{EntityInputHandler as _, test::TestWindowExt as _};
    use std::{cell::RefCell, rc::Rc};

    #[::core::prelude::v1::test]
    fn native_ctrl_n_new_bot_same_dialog_preserves_drafts_and_ime() {
        for (width, height) in [(1440., 900.), (1024., 768.)] {
            std::thread::Builder::new()
                .name(format!("new-bot-shortcut-{width}"))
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
        let direct_account = Account::new(
            "Shortcut direct",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let member_account = Account::new(
            "Shortcut member",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let (direct, member) = (direct_account.id, member_account.id);
        data.add_account(direct_account).unwrap();
        data.add_account(member_account).unwrap();
        let group = data
            .create_owned_room("Shortcut group", vec![member], RoomMode::Manual)
            .unwrap();
        store.save(&data).unwrap();
        let baseline = std::fs::read(&path).unwrap();
        let cell = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = cell.clone();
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
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            view.update(app, |v, cx| v.shortcut_focus.focus(w, cx));
            w.press("ctrl-n", app);
            w.render_frame(app);
            let first = view.read(app).add_dialog.expect("keyboard opens New bot");
            assert!(view.read(app).adding && w.has_active_dialog(app));
            assert!(w.find("add-account-name").visible());
            assert_eq!(view.read(app).new_provider, Provider::Dot);
            w.click("add-account-name", app);
            w.input("Unsubmitted name", app);
            w.press("ctrl-n", app);
            w.render_frame(app);
            assert_eq!(view.read(app).add_dialog, Some(first));
            assert_eq!(
                view.read(app).name.read(app).value().as_ref(),
                "Unsubmitted name"
            );
            w.click("cancel-add", app);
            w.render_frame(app);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            w.click("add", app);
            w.render_frame(app);
            let v = view.read(app);
            assert!(v.add_dialog.is_some() && v.adding && v.name.read(app).value().is_empty());
            assert_eq!(v.new_provider, Provider::Dot);
            assert!(w.find("add-account-name").visible());
            w.click("cancel-add", app);
            w.render_frame(app);
            view.update(app, |v, cx| {
                v.navigate(Selection::Account(direct), w, cx);
                v.composer.read(cx).focus_handle(cx).focus(w, cx);
                cx.notify();
            });
            w.render_frame(app);
            // The ordinary stock Textarea context supports the key even
            // when it owns focus, if there is no uncommitted local draft.
            w.press("ctrl-n", app);
            w.render_frame(app);
            assert!(view.read(app).add_dialog.is_some());
            w.click("cancel-add", app);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                v.composer.read(cx).focus_handle(cx).focus(w, cx)
            });
            w.render_frame(app);
            w.input("preserve direct draft", app);
            w.press("ctrl-n", app);
            w.render_frame(app);
            assert!(view.read(app).add_dialog.is_none());
            assert_eq!(
                view.read(app).composer.read(app).value().as_ref(),
                "preserve direct draft"
            );
            let first_status = view.read(app).status.clone();
            w.click("add", app);
            assert!(view.read(app).add_dialog.is_none());
            assert_eq!(view.read(app).status, first_status);
            assert_eq!(
                view.read(app).composer.read(app).value().as_ref(),
                "preserve direct draft"
            );
            view.update(app, |v, cx| {
                v.composer.update(cx, |i, cx| {
                    i.set_value("", w, cx);
                    i.replace_and_mark_text_in_range(None, "あ", Some(0..1), w, cx);
                    assert!(i.is_composing());
                });
                v.composer.read(cx).focus_handle(cx).focus(w, cx);
                cx.notify();
            });
            w.render_frame(app);
            w.press("ctrl-n", app);
            assert!(view.read(app).add_dialog.is_none());
            assert!(view.read(app).composer.read(app).is_composing());
            assert_eq!(view.read(app).composer.read(app).value().as_ref(), "あ");
            view.update(app, |v, cx| {
                v.composer.update(cx, |i, cx| {
                    i.unmark_text(w, cx);
                    i.set_value("", w, cx);
                });
                v.dot_pane = DotPane::Goals;
                v.inspector = true;
                v.dot_memory_source_path
                    .update(cx, |i, cx| i.set_value("/synthetic/not-opened.md", w, cx));
                v.shortcut_focus.focus(w, cx);
                cx.notify();
            });
            w.render_frame(app);
            w.press("ctrl-n", app);
            assert!(view.read(app).add_dialog.is_none());
            assert_eq!(
                view.read(app)
                    .dot_memory_source_path
                    .read(app)
                    .value()
                    .as_ref(),
                "/synthetic/not-opened.md"
            );
            let lease = Arc::new(AtomicBool::new(false));
            view.update(app, |v, cx| {
                v.dot_memory_source_path
                    .update(cx, |i, cx| i.set_value("", w, cx));
                v.busy.insert(direct, lease.clone());
                cx.notify();
            });
            w.render_frame(app);
            w.press("ctrl-n", app);
            assert!(view.read(app).add_dialog.is_none());
            assert!(
                view.read(app)
                    .busy
                    .get(&direct)
                    .is_some_and(|current| Arc::ptr_eq(current, &lease))
            );
            view.update(app, |v, cx| {
                v.busy.remove(&direct);
                v.open_command_palette(w, cx);
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            assert!(view.read(app).command_palette.is_some());
            w.press("ctrl-n", app);
            assert!(
                view.read(app).command_palette.is_some() && view.read(app).add_dialog.is_none()
            );
            w.press("escape", app);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                v.navigate(Selection::Room(group), w, cx);
                v.set_group_watch(None);
                v.composer.read(cx).focus_handle(cx).focus(w, cx);
                cx.notify();
            });
            w.render_frame(app);
            w.input("preserve group draft", app);
            w.press("ctrl-n", app);
            assert!(view.read(app).add_dialog.is_none());
            assert_eq!(
                view.read(app).composer.read(app).value().as_ref(),
                "preserve group draft"
            );
            view.update(app, |v, cx| {
                v.composer.update(cx, |i, cx| i.set_value("", w, cx));
                v.navigate(Selection::Workspace, w, cx);
            });
            w.render_frame(app);
            w.click("new-room", app);
            w.render_frame(app);
            assert!(view.read(app).room_creating);
            view.update(app, |v, cx| v.shortcut_focus.focus(w, cx));
            w.press("ctrl-n", app);
            assert!(view.read(app).room_creating && view.read(app).add_dialog.is_none());
            let v = view.read(app);
            assert!(v.credentials.is_empty() && v.busy.is_empty());
            assert_eq!(std::fs::read(&path).unwrap(), baseline);
        })
        .unwrap();
        cx.run_until_parked();
    }
}
