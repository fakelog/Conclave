//! BotArk's Ctrl+I details shortcut. Keyboard-only entry to the existing
//! conversation details handler; never a provider or draft mutation.
use super::*;
use gpui_kit::component::WindowExt as _;

impl View {
    fn keyboard_details_route(&self) -> bool {
        if self.app_settings_open
            || self.adding
            || self.room_creating
            || self.group_management
            || self.workbench_tool.is_some()
            || self.command_palette.is_some()
            || self.saved_document.is_some()
            || self.direct_reader.is_some()
            || self.vault_busy
        {
            return false;
        }
        match self.selection {
            Selection::Account(id) => {
                self.dot_pane != DotPane::Native
                    && self.workbench_page == WorkbenchPage::Chat
                    && self
                        .data
                        .active_account(id, conclave::active_route::RouteUse::Direct)
                        .is_ok()
            }
            Selection::Room(id) => {
                let mut rooms = self.data.rooms.iter().filter(|r| r.id == id);
                let Some(room) = rooms.next() else {
                    return false;
                };
                rooms.next().is_none()
                    && matches!(
                        self.workbench_page,
                        WorkbenchPage::Chat | WorkbenchPage::Context
                    )
                    && room
                        .members
                        .iter()
                        .all(|member| self.data.require_group_owner(id, *member).is_ok())
            }
            _ => false,
        }
    }

    // Keyboard hide is conservative: the existing pointer close explicitly
    // discards a masked install input and invalidates pane-bound reviews.
    // Never do that implicitly through a shortcut while editing.
    fn keyboard_details_draft_pending(&self, cx: &App) -> bool {
        if !self.inspector {
            return false;
        }
        if self.library_url_review_dialog.is_some()
            || self.library_url_worker.is_some()
            || self.library_url_picker.is_some()
            || self.account_file_save_active()
            || self.room_file_save_active()
            || self.history_media_save_active()
            || self.remote_preview_review.is_some()
            || self.remote_preview_worker.is_some()
            || self.room_note_prompt_dialog.is_some()
            || self.room_remove_empty_dialog.is_some()
        {
            return true;
        }
        let Selection::Account(id) = self.selection else {
            return false;
        };
        if !self.secret.read(cx).value().is_empty()
            || self.install_account_dialog.is_some()
            || self.account_notes_dialog.is_some()
            || self.dot_goal_change.is_some()
            || self.dot_page_draft.is_some()
            || self.dot_create_draft.is_some()
            || self.dot_delete_draft.is_some()
            || self.dot_runtime_change.is_some()
            || self.other_profile_runtime_draft.is_some()
            || self.other_profile_runtime_in_flight
            || self.dot_memory_source_review.is_some()
            || self.dot_memory_draft_origin.is_some()
            || self.dot_memory_save_review.is_some()
            || self.verified_memory_pending.is_some()
            || self.verified_memory_review.is_some()
            || self.sealed_memory.has_scope(cx)
        {
            return true;
        }
        match self.dot_pane {
            DotPane::Settings => {
                let raw = self.edit_proxy.read(cx).value();
                !raw.is_empty()
                    && self
                        .data
                        .account(id)
                        .is_ok_and(|a| a.proxy.as_deref() != Some(raw.as_ref()))
            }
            DotPane::Goals => {
                !self.dot_goal_draft.read(cx).value().is_empty()
                    || !self.dot_memory_source_path.read(cx).value().is_empty()
                    || !self.dot_memory_edit_text.read(cx).value().is_empty()
                    || !self.dot_memory_draft_path.read(cx).value().is_empty()
                    || !self.dot_memory_path.read(cx).value().is_empty()
                    || self.busy.contains_key(&id)
            }
            DotPane::Library => {
                !self.dot_page_title.read(cx).value().is_empty() || self.busy.contains_key(&id)
            }
            DotPane::Profiles => {
                !self.dot_create_name.read(cx).value().is_empty()
                    || !self.dot_create_color.read(cx).value().is_empty()
                    || self.busy.contains_key(&id)
            }
            DotPane::Media => {
                self.dot_picker_request.is_some() || self.attachment_draft_pending(cx)
            }
            _ => false,
        }
    }

    pub(super) fn keyboard_toggle_details(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if w.has_active_dialog(cx) || w.has_active_sheet(cx) || !self.keyboard_details_route() {
            return;
        }
        if self.keyboard_details_draft_pending(cx) {
            self.status =
                "Finish or explicitly cancel the current details draft before hiding it.".into();
            cx.notify();
            return;
        }
        self.toggle_conversation_details(w, cx);
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    use std::{cell::RefCell, rc::Rc};
    #[::core::prelude::v1::test]
    fn native_ctrl_i_details_preserves_composer_and_sensitive_review() {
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
        let group = data
            .create_owned_room("Shortcut group", vec![member], RoomMode::Manual)
            .unwrap();
        store.save(&data).unwrap();
        let before = std::fs::read(&path).unwrap();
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
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            let preference = view.read(app).inspector;
            w.press("ctrl-i", app);
            assert_eq!(view.read(app).inspector, preference);
            view.update(app, |v, cx| {
                v.navigate(Selection::Account(direct), w, cx);
                v.inspector = true;
                v.composer.read(cx).focus_handle(cx).focus(w, cx);
                cx.notify();
            });
            w.render_frame(app);
            assert!(w.find("workbench-container").visible());
            w.input("preserve exact local draft", app);
            w.press("ctrl-i", app);
            w.render_frame(app);
            assert!(!view.read(app).inspector);
            assert!(w.try_find("workbench-container").is_none());
            assert!(
                view.read(app)
                    .composer
                    .read(app)
                    .focus_handle(app)
                    .is_focused(w)
            );
            assert_eq!(
                view.read(app).composer.read(app).value().as_ref(),
                "preserve exact local draft"
            );
            w.press("ctrl-i", app);
            w.render_frame(app);
            assert!(view.read(app).inspector);
            assert!(w.find("workbench-container").visible());
            view.update(app, |v, cx| {
                v.secret
                    .update(cx, |i, cx| i.set_value("synthetic masked draft", w, cx));
            });
            w.render_frame(app);
            w.press("ctrl-i", app);
            assert!(view.read(app).inspector);
            assert_eq!(
                view.read(app).secret.read(app).value().as_ref(),
                "synthetic masked draft"
            );
            view.update(app, |v, cx| {
                v.secret.update(cx, |i, cx| i.set_value("", w, cx));
                v.composer.update(cx, |i, cx| i.set_value("", w, cx));
                assert!(v.open_inspector_pane(direct, DotPane::Media, w, cx));
                v.dot_download_path.update(cx, |i, cx| {
                    i.set_value("/synthetic/retained-library-output.txt", w, cx)
                });
                v.composer.read(cx).focus_handle(cx).focus(w, cx);
            });
            w.render_frame(app);
            w.press("ctrl-i", app);
            assert!(!view.read(app).inspector);
            assert_eq!(
                view.read(app).dot_download_path.read(app).value().as_ref(),
                "/synthetic/retained-library-output.txt"
            );
            w.press("ctrl-i", app);
            assert!(view.read(app).inspector);
            view.update(app, |v, cx| v.open_command_palette(w, cx));
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            assert!(view.read(app).command_palette.is_some());
            w.press("ctrl-i", app);
            assert!(view.read(app).inspector);
            assert!(view.read(app).command_palette.is_some());
            w.press("escape", app);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                v.navigate(Selection::Room(group), w, cx);
                v.inspector = true;
                v.composer.read(cx).focus_handle(cx).focus(w, cx);
                cx.notify();
            });
            w.render_frame(app);
            w.input("group local draft", app);
            w.press("ctrl-i", app);
            w.render_frame(app);
            assert!(!view.read(app).inspector);
            assert_eq!(
                view.read(app).composer.read(app).value().as_ref(),
                "group local draft"
            );
            w.press("ctrl-i", app);
            assert!(view.read(app).inspector);
            assert!(view.read(app).credentials.is_empty());
            assert_eq!(std::fs::read(&path).unwrap(), before);
        })
        .unwrap();
        cx.run_until_parked();
    }
}
